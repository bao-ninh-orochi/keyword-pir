//! `YpirSp` as an `IndexPir`: round trips over every `kappa` and several widths, the sizes against the real wire
//! payloads and buffers, the plan, the bound, the stateless key model, and the unhappy paths (objects of another
//! instance, malformed shapes, bad answers). The conformance laws are `tests/ypir_conformance.rs`; the sanity checks of
//! the query are `tests/ypir_smoke.rs`. Most tests run on a ring of degree 128 (`with_ring_degree`, a few milliseconds
//! per setup); two run on the reference ring.
use keyword_pir_core::rand_core::SeedableRng;
use keyword_pir_core::{
    BuildCtx, CellArray, DbShape, Error, ErrorKind, IndexPir, Limits, PirSetup, PlainSpace, Seed,
    Wire,
};
use keyword_pir_spiral::{YpirSp, YpirSpAnswer, YpirSpPublic, YpirSpQuery};
use keyword_pir_testkit::data::random_cells;
use rand_chacha::ChaCha20Rng;

fn rng(s: u64) -> ChaCha20Rng {
    ChaCha20Rng::seed_from_u64(s)
}

fn small(kappa: u32) -> YpirSp {
    YpirSp::with_ring_degree(kappa, 128).unwrap()
}

fn setup(pir: &YpirSp, cells: u64, width: u32, seed: u64) -> (PirSetup<YpirSp>, CellArray) {
    let db = random_cells(pir.plain_space(), width, cells, &mut rng(99)).unwrap();
    let s = pir
        .setup(
            db.clone(),
            &mut BuildCtx::new(Seed::from_u64(seed)),
            &mut rng(seed),
        )
        .unwrap();
    (s, db)
}

fn kind<T>(r: Result<T, Error>) -> ErrorKind {
    match r {
        Ok(_) => panic!("expected an error"),
        Err(e) => e.kind(),
    }
}

fn query_answer_recover(
    pir: &YpirSp,
    s: &PirSetup<YpirSp>,
    index: u64,
    seed: u64,
) -> Result<Vec<u16>, Error> {
    let (q, st) = pir.query(&s.public, &mut (), index, &mut rng(seed))?;
    let a = pir.answer(&s.public, &s.server, &q)?;
    pir.recover(&s.public, &mut (), st, &a)
}

#[test]
fn every_kappa_and_several_widths_round_trip() {
    // cells straddle digits (kappa 9, 11, 13, 16 against 14-bit digits), widths 1, 3, 7 and 50 (a cell of up to 800 bits)
    for kappa in 1..=16u32 {
        let pir = small(kappa);
        for width in [1u32, 3, 7, 50] {
            let n = 150u64;
            let (s, db) = setup(&pir, n, width, u64::from(kappa) * 100 + u64::from(width));
            let plan = pir.plan_for(&s.public).unwrap();
            assert!(plan.arrangement.cells() >= n);
            for (j, i) in [0, 1, n / 2, n - 2, n - 1].into_iter().enumerate() {
                let got = query_answer_recover(&pir, &s, i, j as u64 + 1).unwrap();
                assert_eq!(
                    Some(got.as_slice()),
                    db.cell(i),
                    "kappa {kappa} width {width} index {i}"
                );
            }
        }
    }
}

#[test]
fn every_cell_of_a_small_database_round_trips() {
    // rows of several cells, a last row that is partly empty, two instances (a cell of 2000 bits needs c = 2)
    let pir = small(10);
    for (n, width) in [(23u64, 5u32), (40, 200)] {
        let (s, db) = setup(&pir, n, width, 7);
        let plan = pir.plan_for(&s.public).unwrap();
        if width == 200 {
            assert!(
                plan.sizes.answer > 6 * 128,
                "two instances: {}",
                plan.sizes.answer
            );
        }
        for i in 0..n {
            let got = query_answer_recover(&pir, &s, i, i + 1).unwrap();
            assert_eq!(
                Some(got.as_slice()),
                db.cell(i),
                "n {n} width {width} index {i}"
            );
        }
    }
}

#[test]
fn the_reference_ring_round_trips() {
    // d = 2048, kappa 9: one setup costs about a second (the silent preprocessing of one instance)
    let pir = YpirSp::new(9).unwrap();
    assert_eq!(pir.ring_degree(), 2048);
    let (s, db) = setup(&pir, 5000, 3, 21);
    let plan = pir.plan_for(&s.public).unwrap();
    // 27-bit cells, 14 * 2048 / 27 = 1061 per row: 5 rows, padded to one block of 2048
    assert_eq!(plan.arrangement.lanes, 1061);
    assert_eq!(plan.sizes.query, 7 * (2048 + 11 * 3 * 2048));
    assert_eq!(plan.sizes.answer, 12_288);
    for i in [0u64, 1060, 1061, 4999] {
        let got = query_answer_recover(&pir, &s, i, i + 5).unwrap();
        assert_eq!(Some(got.as_slice()), db.cell(i), "index {i}");
    }
}

#[test]
fn sizes_equal_the_real_payloads_and_buffers() {
    for (pir, cells, width) in [
        (small(8), 5u64, 3u32),
        (small(9), 700, 3),
        (small(16), 90, 40),
        (small(3), 1000, 9),
    ] {
        let (s, _) = setup(&pir, cells, width, 3);
        let plan = pir.plan_for(&s.public).unwrap();
        let sz = plan.sizes;
        let (q, st) = pir.query(&s.public, &mut (), 0, &mut rng(4)).unwrap();
        let a = pir.answer(&s.public, &s.server, &q).unwrap();
        assert_eq!(sz.query, q.payload_len() as u64, "query");
        assert_eq!(q.encoded_len() as u64, sz.query + 8);
        assert_eq!(q.to_bytes().len(), q.encoded_len());
        assert_eq!(sz.answer, a.payload_len() as u64, "answer");
        assert_eq!(a.encoded_len() as u64, sz.answer + 4);
        assert_eq!(sz.public, s.public.payload_len() as u64, "public");
        assert_eq!(
            sz.server_resident,
            s.server.resident_bytes(),
            "server_resident"
        );
        assert_eq!((sz.hint, sz.partial, sz.upload), (0, 0, 0));
        assert_eq!(
            sz.client_resident, 0,
            "ClientPriv is empty; the secret is query state"
        );
        // the plan is analytic: the same plan from the shape alone
        let planned = pir
            .plan(&DbShape {
                cells,
                width,
                space: pir.plain_space(),
            })
            .unwrap();
        assert_eq!(planned, plan);
        drop(st);
    }
}

#[test]
fn the_reference_ring_plan_is_the_design_figure() {
    // T2 4.4, 10^6 cells of 256 bytes at kappa 8: c = 4 (or the cheaper c the layout picks), keys 473,088 bytes
    let pir = YpirSp::new(8).unwrap();
    let plan = pir
        .plan(&DbShape {
            cells: 1_000_000,
            width: 256,
            space: pir.plain_space(),
        })
        .unwrap();
    let c = plan.sizes.answer / 12_288;
    assert!((4..=8).contains(&c), "c = {c}");
    assert_eq!(plan.sizes.answer, 12_288 * c);
    let keys = 11 * 3 * 2048 * 7;
    assert_eq!(keys, 473_088);
    let rows_padded = (plan.sizes.query - keys) / 7;
    assert_eq!(rows_padded % 2048, 0);
    assert!(rows_padded >= u64::from(plan.arrangement.rows));
    assert_eq!(plan.sizes.public, 84);
    assert_eq!(plan.sizes.upload, 0);
    // the digit matrix and the tables of the server
    assert!(plan.sizes.server_resident > 100_614_144 * c);
}

#[test]
fn the_bound_is_labelled_and_far_below_the_gate() {
    let pir = YpirSp::new(8).unwrap();
    for (cells, width) in [(1u64, 3u32), (1_000_000, 256), (1 << 20, 1024)] {
        let plan = pir
            .plan(&DbShape {
                cells,
                width,
                space: pir.plain_space(),
            })
            .unwrap();
        assert_eq!(plan.bounds.paper.label, "ypir-sp");
        let d = plan.bounds.paper.delta.log2();
        // log2 delta = -56.3 per coefficient (the code's digit, sigma^2 doubled, d = 2048), plus the digits of one cell
        assert!(d < -40.0 && d > -56.3, "{d}");
        assert_eq!(plan.bounds.paper.delta, plan.bounds.paper.delta_lin);
        assert!(plan.bounds.alt.is_none());
    }
    // wider cells read more digits: the bound grows with the width
    let narrow = pir
        .plan(&DbShape {
            cells: 100,
            width: 4,
            space: pir.plain_space(),
        })
        .unwrap()
        .bounds
        .paper
        .delta;
    let wide = pir
        .plan(&DbShape {
            cells: 100,
            width: 400,
            space: pir.plain_space(),
        })
        .unwrap()
        .bounds
        .paper
        .delta;
    assert!(wide.log2() > narrow.log2());
    // the tiny ring's bound is far lower still
    let t = small(9)
        .plan(&DbShape {
            cells: 10,
            width: 3,
            space: PlainSpace::pow2(9).unwrap(),
        })
        .unwrap();
    assert!(t.bounds.paper.delta.log2() < -1000.0);
}

#[test]
fn the_metadata_is_stateless_and_hintless() {
    let info = small(9).info();
    assert_eq!(info.id, "ypir");
    assert_eq!(info.citation, "menon2024ypir");
    assert!(info.caps.contains(keyword_pir_core::Caps::HINTLESS));
    assert!(!info.caps.contains(keyword_pir_core::Caps::CLIENT_KEYS));
    assert!(!info.caps.contains(keyword_pir_core::Caps::ADDITIVE));
    assert!(!info.caps.contains(keyword_pir_core::Caps::LINEAR_ANSWER));
    // the tiny ring is a test instance: no claim; the reference ring claims the yardstick (P16)
    assert!(info.security.is_none());
    let claim = YpirSp::new(9)
        .unwrap()
        .info()
        .security
        .expect("the reference ring claims 128 bits");
    assert_eq!(claim.bits, 128.0);
    assert!(claim.assumption.contains("Gaussian secret") && claim.assumption.contains("131.5"));
    // `Public` and `DB~` are pure functions of (db, seed): the client rng does not enter setup
    let pir = small(9);
    let db = random_cells(pir.plain_space(), 3, 50, &mut rng(1)).unwrap();
    let a = pir
        .setup(
            db.clone(),
            &mut BuildCtx::new(Seed::from_u64(1)),
            &mut rng(1),
        )
        .unwrap();
    let b = pir
        .setup(db, &mut BuildCtx::new(Seed::from_u64(1)), &mut rng(2))
        .unwrap();
    assert_eq!(a.public.to_bytes(), b.public.to_bytes());
    let (q, _) = pir.query(&a.public, &mut (), 3, &mut rng(5)).unwrap();
    assert_eq!(
        pir.answer(&a.public, &a.server, &q).unwrap(),
        pir.answer(&b.public, &b.server, &q).unwrap()
    );
}

#[test]
fn every_query_has_its_own_secret_and_keys() {
    // P9: two queries for one index under two rngs share no key word and almost no b word; one rng gives one query
    let pir = small(9);
    let (s, _) = setup(&pir, 60, 3, 5);
    let q = |seed: u64| {
        pir.query(&s.public, &mut (), 7, &mut rng(seed))
            .unwrap()
            .0
            .to_bytes()
    };
    let (a, b, a2) = (q(1), q(2), q(1));
    assert_eq!(a, a2);
    assert_ne!(a, b);
    let words = |v: &[u8]| {
        v[8..]
            .chunks_exact(7)
            .map(<[u8]>::to_vec)
            .collect::<Vec<_>>()
    };
    let (wa, wb) = (words(&a), words(&b));
    let same = wa.iter().zip(&wb).filter(|(x, y)| x == y).count();
    assert!(same < 4, "{same} of {} words repeat", wa.len());
}

#[test]
fn the_seeds_come_from_the_build_seed() {
    let pir = small(9);
    let (a, _) = setup(&pir, 20, 3, 1);
    let (b, _) = setup(&pir, 20, 3, 1);
    let (c, _) = setup(&pir, 20, 3, 2);
    assert_eq!(a.public, b.public);
    assert_ne!(a.public, c.public);
    let bytes = a.public.to_bytes();
    // neither public seed is one of the reference's fixed seeds
    assert_ne!(&bytes[20..52], &[0u8; 32]);
    assert_ne!(&bytes[52..84], &{
        let mut s = [0u8; 32];
        s[0] = 2;
        s
    });
    assert_ne!(bytes[20..52], bytes[52..84]);
}

// ---- unhappy paths ---------------------------------------------------------------------------------------------

#[test]
fn indices_out_of_range_are_errors() {
    let pir = small(9);
    let (s, _) = setup(&pir, 200, 3, 1);
    let cells = pir.plan_for(&s.public).unwrap().arrangement.cells();
    for bad in [cells, cells + 1, u64::MAX] {
        assert_eq!(
            kind(pir.query(&s.public, &mut (), bad, &mut rng(2))),
            ErrorKind::IndexOutOfRange
        );
    }
    assert!(
        pir.query(&s.public, &mut (), cells - 1, &mut rng(2))
            .is_ok()
    );
}

#[test]
fn bad_shapes_are_typed_errors() {
    let pir = small(9);
    let space = pir.plain_space();
    let setup_of = |cells: u64, width: u32, space: PlainSpace| {
        let db = CellArray::zeros(space, width, cells).unwrap();
        pir.setup(db, &mut BuildCtx::new(Seed::from_u64(1)), &mut rng(1))
    };
    assert_eq!(kind(setup_of(0, 3, space)), ErrorKind::InvalidParams);
    assert_eq!(
        kind(setup_of(4, 3, PlainSpace::pow2(8).unwrap())),
        ErrorKind::Mismatch
    );
    // a cell wider than the widest row of the ring (14 * 128 * 4096 bits)
    assert_eq!(
        kind(pir.plan(&DbShape {
            cells: 1,
            width: u32::MAX,
            space
        })),
        ErrorKind::ShapeMismatch
    );
    // too many cells for the allocation ceiling
    let limited = small(9).with_limits(Limits {
        max_buffer_words: 1000,
    });
    assert_eq!(
        kind(limited.plan(&DbShape {
            cells: 100,
            width: 3,
            space
        })),
        ErrorKind::TooLarge
    );
    assert!(
        pir.plan(&DbShape {
            cells: u64::MAX,
            width: 3,
            space
        })
        .is_err()
    );
    assert!(YpirSp::new(0).is_err() && YpirSp::new(17).is_err());
    assert!(YpirSp::with_ring_degree(9, 100).is_err());
    assert!(YpirSp::with_ring_degree(9, 8192).is_err());
}

#[test]
fn objects_of_another_instance_are_refused() {
    let pir = small(9);
    let other_kappa = small(8);
    let other_ring = YpirSp::with_ring_degree(9, 256).unwrap();
    let (s, _) = setup(&pir, 60, 3, 1);
    // a Public of another kappa or ring degree
    for other in [&other_kappa, &other_ring] {
        assert_eq!(kind(other.plan_for(&s.public)), ErrorKind::Mismatch);
        assert_eq!(
            kind(other.query(&s.public, &mut (), 0, &mut rng(1))),
            ErrorKind::Mismatch
        );
    }
    // a query and a database of another shape
    let (big, _) = setup(&pir, 200_000, 3, 1);
    assert!(
        pir.plan_for(&big.public).unwrap().sizes.query
            > pir.plan_for(&s.public).unwrap().sizes.query
    );
    let (q_big, st) = pir
        .query(&big.public, &mut (), 150_000, &mut rng(2))
        .unwrap();
    assert_eq!(
        kind(pir.answer(&s.public, &s.server, &q_big)),
        ErrorKind::ShapeMismatch
    );
    assert_eq!(
        kind(pir.answer(&big.public, &s.server, &q_big)),
        ErrorKind::Mismatch
    );
    // a state of a larger database against the smaller public
    let a = pir.answer(&big.public, &big.server, &q_big).unwrap();
    assert_eq!(
        kind(pir.recover(&s.public, &mut (), st, &a)),
        ErrorKind::IndexOutOfRange
    );
}

#[test]
fn bad_answers_are_errors() {
    let pir = small(9);
    let (s, _) = setup(&pir, 60, 3, 1);
    let (q, _) = pir.query(&s.public, &mut (), 3, &mut rng(1)).unwrap();
    let a = pir.answer(&s.public, &s.server, &q).unwrap();
    let bytes = a.to_bytes();
    let fresh = || pir.query(&s.public, &mut (), 3, &mut rng(1)).unwrap().1;
    // a wrong length
    for cut in [0usize, 48, a.payload_len() - 48] {
        let short = YpirSpAnswer::from_bytes(&{
            let mut b = (cut as u32).to_le_bytes().to_vec();
            b.extend(&bytes[4..4 + cut]);
            b
        })
        .unwrap();
        assert_eq!(
            kind(pir.recover(&s.public, &mut (), fresh(), &short)),
            ErrorKind::ShapeMismatch
        );
    }
    // a first-row field not below q'_2: all ones
    let junk = YpirSpAnswer::from_bytes(&{
        let mut b = (a.payload_len() as u32).to_le_bytes().to_vec();
        b.extend(vec![0xffu8; a.payload_len()]);
        b
    })
    .unwrap();
    assert_eq!(
        kind(pir.recover(&s.public, &mut (), fresh(), &junk)),
        ErrorKind::ValueOutOfRange
    );
    // an answer of another query decodes to some cell, never panics
    let (q2, _) = pir.query(&s.public, &mut (), 9, &mut rng(9)).unwrap();
    let a2 = pir.answer(&s.public, &s.server, &q2).unwrap();
    assert!(pir.recover(&s.public, &mut (), fresh(), &a2).is_ok());
}

#[test]
fn malformed_queries_are_errors() {
    let pir = small(9);
    let (s, _) = setup(&pir, 60, 3, 1);
    let (q, _) = pir.query(&s.public, &mut (), 3, &mut rng(1)).unwrap();
    let bytes = q.to_bytes();
    // the key block missing, or a row missing: decoded fine (the counts are the query's own), refused by the instance
    let mut no_keys = bytes.clone();
    let nb = u32::from_le_bytes(no_keys[..4].try_into().unwrap()) as usize;
    no_keys.truncate(8 + 7 * nb);
    no_keys[4..8].copy_from_slice(&0u32.to_le_bytes());
    let nk = YpirSpQuery::from_bytes(&no_keys).unwrap();
    assert_eq!(
        kind(pir.answer(&s.public, &s.server, &nk)),
        ErrorKind::ShapeMismatch
    );
    let mut fewer = bytes.clone();
    fewer[..4].copy_from_slice(&((nb - 1) as u32).to_le_bytes());
    fewer.drain(8 + 7 * (nb - 1)..8 + 7 * nb);
    let fq = YpirSpQuery::from_bytes(&fewer).unwrap();
    assert_eq!(
        kind(pir.answer(&s.public, &s.server, &fq)),
        ErrorKind::ShapeMismatch
    );
    // a Public with a bad seed or width still decodes (they are free), a bad kappa or ring does not
    let pp = s.public.to_bytes();
    let mut bad = pp.clone();
    bad[..4].copy_from_slice(&99u32.to_le_bytes());
    assert!(YpirSpPublic::from_bytes(&bad).is_err());
}

#[test]
fn debug_prints_no_key_material() {
    let pir = small(9);
    let (s, _) = setup(&pir, 20, 3, 1);
    let (q, st) = pir.query(&s.public, &mut (), 2, &mut rng(1)).unwrap();
    assert_eq!(format!("{st:?}"), "YpirSpState(..)");
    assert!(!format!("{q:?}").contains("["));
    assert!(!format!("{:?}", s.server).contains("keys"));
    assert_eq!(format!("{s:?}"), "PirSetup { .. }");
}

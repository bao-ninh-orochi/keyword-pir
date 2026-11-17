//! DoublePIR (`keyword_pir_lwe::DoublePir`): round trips on databases of several shapes and record
//! widths, the sizes of the plan against the wire and against the formulas of the README, the plans at
//! paper scale, and the unhappy paths (truncated and garbled bytes, indices out of range, a `Public`
//! of another instance). The reference tests of `pir_test.go` (`TestDoublePir`, `TestDoublePirLongRow`,
//! `TestDoublePirBigDB`) run `N` from `2^20` to `2^28`; here the databases are small and `n = 64`, the
//! algorithm is the same. The batch tests are not ported (single query only).
use keyword_pir_core::*;
use keyword_pir_lwe::{DoublePir, DoublePublic, FrodoPir, LwePublic};
use keyword_pir_testkit::data::{const_cells, random_cells, rng};

fn space(kappa: u32) -> PlainSpace {
    PlainSpace::pow2(kappa).unwrap()
}

fn pir(kappa: u32) -> DoublePir {
    DoublePir::new(space(kappa)).unwrap().with_lwe_dim(64)
}

fn setup_of(p: &DoublePir, db: CellArray, seed: u64) -> PirSetup<DoublePir> {
    let mut ctx = BuildCtx::new(Seed::from_u64(seed));
    p.setup(db, &mut ctx, &mut rng(seed)).expect("setup")
}

fn check(p: &DoublePir, s: &mut PirSetup<DoublePir>, src: &CellArray, index: u64, tag: u64) {
    let (q, st) = p
        .query(&s.public, &mut s.client, index, &mut rng(tag))
        .expect("query");
    let a = p.answer(&s.public, &s.server, &q).expect("answer");
    let got = p
        .recover(&s.public, &mut s.client, st, &a)
        .expect("recover");
    let zeros = vec![0u16; src.width() as usize];
    let want = src.cell(index).unwrap_or(&zeros);
    assert_eq!(got, want, "index {index}");
}

/// Random databases, `Ne = w > 1` records (the `LongRow` case), edge indices: the first and last cell,
/// the first and last cell of the first row block, and the zero padding after the last cell.
#[test]
fn round_trip_on_random_databases() {
    // (kappa, w, N). N = 5000 > m = 4096 gives two row blocks.
    for (kappa, w, n_cells) in [
        (8u32, 1u32, 50u64),
        (8, 3, 200),
        (9, 5, 1000),
        (5, 2, 300),
        (1, 4, 64),
        (10, 2, 100),
        (7, 6, 5000),
    ] {
        let p = pir(kappa);
        let src = random_cells(space(kappa), w, n_cells, &mut rng(u64::from(kappa))).unwrap();
        let mut s = setup_of(&p, src.clone(), 1);
        let plan = p.plan_for(&s.public).unwrap();
        let cells = plan.arrangement.cells();
        assert!(cells >= n_cells);
        let lanes = u64::from(plan.arrangement.lanes);
        let mut idx = vec![0, 1, n_cells - 1, n_cells / 2, lanes - 1, lanes, cells - 1];
        idx.extend([n_cells, n_cells + 1]);
        idx.retain(|&i| i < cells);
        for (t, &i) in idx.iter().enumerate() {
            check(&p, &mut s, &src, i, 100 + t as u64);
        }
    }
}

#[test]
fn constant_databases() {
    for kappa in [1u32, 8, 10] {
        let p = pir(kappa);
        for v in [0u16, space(kappa).mask()] {
            let src = const_cells(space(kappa), 3, 40, v).unwrap();
            let mut s = setup_of(&p, src.clone(), 2);
            for i in [0u64, 17, 39] {
                check(&p, &mut s, &src, i, 7);
            }
        }
    }
}

/// The same seed gives the same instance; another seed gives other matrices and another hint.
#[test]
fn setup_depends_on_the_seed_only() {
    let p = pir(8);
    let src = random_cells(space(8), 2, 30, &mut rng(3)).unwrap();
    let a = setup_of(&p, src.clone(), 5);
    let b = setup_of(&p, src.clone(), 5);
    let c = setup_of(&p, src, 6);
    assert_eq!(a.public.to_bytes(), b.public.to_bytes());
    assert_ne!(a.public.to_bytes(), c.public.to_bytes());
}

/// The sizes of the plan are the formulas of the README, and the wire agrees with them.
#[test]
fn sizes_follow_the_formulas_and_the_wire() {
    let (n, kappa, w) = (64u64, 9u32, 3u64);
    let p = pir(kappa);
    let src = random_cells(space(kappa), w as u32, 20, &mut rng(4)).unwrap();
    let mut s = setup_of(&p, src, 3);
    let plan = p.plan_for(&s.public).unwrap();
    let (l, m, rb) = (
        u64::from(s.public.db_height()),
        u64::from(s.public.lanes()),
        u64::from(s.public.rows()),
    );
    assert_eq!(l, rb * w);
    let delta = 32u64.div_ceil(u64::from(kappa));
    assert_eq!(plan.sizes.query, 4 * (m + rb));
    assert_eq!(plan.sizes.answer, 4 * delta * w * (2 * n + 1));
    assert_eq!(plan.sizes.hint, 4 * w * n * delta * n);
    assert_eq!(plan.sizes.public, 84 + plan.sizes.hint);
    assert_eq!(
        plan.sizes.client_resident,
        4 * (m + rb) * n + plan.sizes.hint
    );
    assert_eq!(
        plan.sizes.server_resident,
        4 * (l * m.div_ceil(3) + w * n * delta * rb.div_ceil(3) + 3 * n * rb.div_ceil(3))
    );
    let (q, st) = p.query(&s.public, &mut s.client, 3, &mut rng(1)).unwrap();
    let a = p.answer(&s.public, &s.server, &q).unwrap();
    assert_eq!(q.payload_len() as u64, plan.sizes.query);
    assert_eq!(a.payload_len() as u64, plan.sizes.answer);
    assert_eq!(s.public.payload_len() as u64, plan.sizes.public);
    assert_eq!(q.encoded_len(), q.payload_len() + 8);
    assert_eq!(a.encoded_len(), a.payload_len() + 12);
    assert_eq!(s.public.encoded_len(), s.public.payload_len() + 4);
    p.recover(&s.public, &mut s.client, st, &a).unwrap();
}

/// The plans at paper scale (`N = 10^6` cells, `kappa = 9`, `n = 1088`, D145): the reference's
/// dimensions (`m >= 64 n = 69,632`), the sizes, the number of LWE samples of each level and the failure
/// bound. Derived by hand from the closed forms (`hint = 4 w n^2 delta`, `query = 4 (m + l/w)`,
/// `answer = 4 delta w (2n + 1)`, `delta = 4`) and the tail of `bounds.rs`; the same formulas at
/// `n = 1024` give the previous values (3,942,645,760 and -63.26 at `w = 235`).
#[test]
fn paper_scale_plans() {
    let p = DoublePir::new(space(9)).unwrap();
    assert_eq!(p.lwe_dim(), DoublePir::DEFAULT_LWE_DIM);
    let at = |w: u32| {
        p.plan(&DbShape {
            cells: 1_000_000,
            width: w,
            space: space(9),
        })
        .unwrap()
    };
    let a = at(235);
    // m = 64 n = 69632 (the square shape has m < 69632); l = ceil(2.35e8 / 69632) = 3375, rounded up to a
    // multiple of 235: 3525 = 15 * 235 rows. A1 has 69632 rows (level 1 exposes m samples), A2 has l/w = 15.
    assert_eq!(
        a.arrangement,
        MatrixShape {
            rows: 15,
            lanes: 69_632,
            width: 235,
            space: space(9)
        }
    );
    assert_eq!(a.sizes.query, 278_588);
    assert_eq!(a.sizes.answer, 8_185_520);
    assert_eq!(a.sizes.hint, 4_450_877_440);
    assert_eq!(a.sizes.public, 4_450_877_524);
    assert_eq!(a.sizes.client_resident, 4_753_981_184);
    assert_eq!(a.sizes.server_resident, 347_794_780);
    assert_eq!(a.work.macs, 276_148_500);
    assert!(
        (a.bounds.paper.delta.log2() + 59.02).abs() < 0.01,
        "{:?}",
        a.bounds.paper
    );
    // At w = 918 and n = 1088 the hint is 918 * 1088 * 4 * 1088 = 4,346,707,968 words (17.4 GB), above the
    // `u32` word count of the wire (4,294,967,295): the plan is refused, where it fitted at n = 1024
    // (3,850,371,072 words, 15.4 GB). Records of w = 918 elements are out of DoublePIR's range at the
    // default n.
    let err = p
        .plan(&DbShape {
            cells: 1_000_000,
            width: 918,
            space: space(9),
        })
        .unwrap_err();
    assert_eq!(err.kind(), ErrorKind::TooLarge, "{err}");
    assert!(
        p.clone()
            .with_lwe_dim(1024)
            .plan(&DbShape {
                cells: 1_000_000,
                width: 918,
                space: space(9),
            })
            .is_ok(),
        "the same record width fits at the paper's n = 1024"
    );
    // Setup at w = 918 is refused by the same limit, before allocating.
    let tiny_src = random_cells(space(9), 918, 3, &mut rng(1)).unwrap();
    let mut ctx = BuildCtx::new(Seed::from_u64(1));
    let err = p
        .setup(tiny_src, &mut ctx, &mut rng(2))
        .map(|_| ())
        .unwrap_err();
    assert_eq!(err.kind(), ErrorKind::TooLarge, "{err}");
}

/// D145: the 128-bit claim belongs to the recorded parameters only, the default `n = 1088`
/// (`docs/security/results.md`: 129.44 bits); any other `n` (including the paper's 1024, which the
/// estimator puts at 121.53) has no claim.
#[test]
fn security_claim_only_at_the_default_n() {
    assert_eq!(DoublePir::DEFAULT_LWE_DIM, 1088);
    let p = DoublePir::new(space(9)).unwrap();
    let claim = p.info().security.expect("the default n carries a claim");
    assert_eq!(claim.bits, 128.0);
    assert!(claim.assumption.contains("7d59f86"), "{}", claim.assumption);
    assert!(claim.assumption.contains("1088"), "{}", claim.assumption);
    for n in [64u32, 1024, 1087, 1089, 1152] {
        assert!(
            p.clone().with_lwe_dim(n).info().security.is_none(),
            "n = {n}"
        );
    }
    assert!(p.with_lwe_dim(1088).info().security.is_some());
}

#[test]
fn configuration_is_validated() {
    assert_eq!(
        DoublePir::new(space(11)).unwrap_err().kind(),
        ErrorKind::InvalidParams
    );
    assert!(DoublePir::new(space(10)).is_ok());
    let shape = DbShape {
        cells: 10,
        width: 2,
        space: space(8),
    };
    for n in [0u32, 8193] {
        let bad = pir(8).with_lwe_dim(n);
        assert!(bad.validate().is_err());
        assert!(bad.plan(&shape).is_err());
        let mut ctx = BuildCtx::new(Seed::from_u64(1));
        let db = random_cells(space(8), 2, 10, &mut rng(1)).unwrap();
        assert!(bad.setup(db, &mut ctx, &mut rng(1)).is_err());
    }
    // Another plaintext space.
    let other = DbShape {
        space: space(7),
        ..shape
    };
    assert_eq!(pir(8).plan(&other).unwrap_err().kind(), ErrorKind::Mismatch);
}

fn instance() -> (DoublePir, PirSetup<DoublePir>, CellArray) {
    let p = pir(8);
    let src = random_cells(space(8), 3, 20, &mut rng(9)).unwrap();
    let s = setup_of(&p, src.clone(), 4);
    (p, s, src)
}

/// A prefix of a valid encoding is an error, never a panic, at every length.
#[test]
fn truncated_bytes_are_errors() {
    let (p, mut s, _) = instance();
    let (q, _) = p.query(&s.public, &mut s.client, 2, &mut rng(1)).unwrap();
    let a = p.answer(&s.public, &s.server, &q).unwrap();
    let (qb, ab, pb) = (q.to_bytes(), a.to_bytes(), s.public.to_bytes());
    for cut in (0..qb.len()).step_by(7).chain([qb.len() - 1]) {
        assert!(
            DoubleQueryOf::from_bytes(&qb[..cut]).is_err(),
            "query prefix {cut}"
        );
    }
    for cut in (0..ab.len()).step_by(5).chain([ab.len() - 1]) {
        assert!(
            <DoubleAnswerOf as Wire>::from_bytes(&ab[..cut]).is_err(),
            "answer prefix {cut}"
        );
    }
    for cut in (0..pb.len())
        .step_by(97)
        .chain(0..200)
        .chain([pb.len() - 1])
    {
        assert!(
            DoublePublic::from_bytes(&pb[..cut]).is_err(),
            "public prefix {cut}"
        );
    }
    // Trailing bytes are an error too.
    let mut longer = pb.clone();
    longer.push(0);
    assert_eq!(
        DoublePublic::from_bytes(&longer).unwrap_err().kind(),
        ErrorKind::Wire
    );
    // And the whole round trips.
    assert_eq!(DoublePublic::from_bytes(&pb).unwrap(), s.public);
}

type DoubleQueryOf = <DoublePir as IndexPir>::Query;
type DoubleAnswerOf = <DoublePir as IndexPir>::Answer;

/// Header fields are range checked at decode; a hint count that does not match the header is refused
/// before anything is allocated.
#[test]
fn garbled_public_headers_are_refused() {
    let (_, s, _) = instance();
    let good = s.public.to_bytes();
    let put = |at: usize, v: &[u8]| {
        let mut b = good.clone();
        b[at..at + v.len()].copy_from_slice(v);
        b
    };
    let cases = [
        ("flavor", put(0, &[1])),
        ("flavor 0", put(0, &[0])),
        ("kappa 0", put(1, &[0])),
        ("kappa 11", put(1, &[11])),
        ("pad", put(2, &[1])),
        ("n = 0", put(4, &0u32.to_le_bytes())),
        ("n huge", put(4, &u32::MAX.to_le_bytes())),
        ("l = 0", put(8, &0u32.to_le_bytes())),
        ("m = 0", put(12, &0u32.to_le_bytes())),
        ("w = 0", put(16, &0u32.to_le_bytes())),
        ("w does not divide l", put(16, &2u32.to_le_bytes())),
        ("hint count", put(84, &u32::MAX.to_le_bytes())),
        (
            "hint count + 1",
            put(84, &(s.public.hint().len() as u32 + 1).to_le_bytes()),
        ),
    ];
    for (what, bytes) in cases {
        assert_eq!(
            DoublePublic::from_bytes(&bytes).unwrap_err().kind(),
            ErrorKind::Wire,
            "{what}"
        );
    }
    // The Public of another PIR family is not a DoublePublic, and the reverse.
    let frodo = FrodoPir::tiny();
    let fsrc = random_cells(space(8), 1, 8, &mut rng(1)).unwrap();
    let mut ctx = BuildCtx::new(Seed::from_u64(1));
    let fs = frodo.setup(fsrc, &mut ctx, &mut rng(1)).unwrap();
    assert!(DoublePublic::from_bytes(&fs.public.to_bytes()).is_err());
    assert!(LwePublic::from_bytes(&good).is_err());
}

#[test]
fn index_out_of_range_and_mismatched_instances() {
    let (p, mut s, src) = instance();
    let cells = p.plan_for(&s.public).unwrap().arrangement.cells();
    for bad in [cells, cells + 1, u64::MAX] {
        let e = p
            .query(&s.public, &mut s.client, bad, &mut rng(1))
            .unwrap_err();
        assert_eq!(e.kind(), ErrorKind::IndexOutOfRange);
    }
    // A control that works.
    check(&p, &mut s, &src, cells - 1, 5);

    // Another LWE dimension or plaintext space than the client's: Mismatch on every entry.
    let good = s.public.to_bytes();
    let n_at = 4;
    let mut other_n = good.clone();
    other_n[n_at..n_at + 4].copy_from_slice(&1u32.to_le_bytes());
    // n = 1 changes the hint count: rebuild a consistent encoding by hand is not possible, so the decoder refuses.
    assert!(DoublePublic::from_bytes(&other_n).is_err());
    let p9 = pir(9);
    assert_eq!(
        p9.plan_for(&s.public).unwrap_err().kind(),
        ErrorKind::Mismatch
    );
    assert_eq!(
        p9.client_init(&s.public).unwrap_err().kind(),
        ErrorKind::Mismatch
    );
    let p_n = pir(8).with_lwe_dim(65);
    assert_eq!(
        p_n.plan_for(&s.public).unwrap_err().kind(),
        ErrorKind::Mismatch
    );
    assert_eq!(
        p_n.query(&s.public, &mut s.client, 0, &mut rng(1))
            .unwrap_err()
            .kind(),
        ErrorKind::Mismatch
    );

    // A state or a client of another instance.
    let src2 = random_cells(space(8), 3, 20, &mut rng(10)).unwrap();
    let mut s2 = setup_of(&p, src2, 77);
    let (_, st2) = p.query(&s2.public, &mut s2.client, 1, &mut rng(2)).unwrap();
    let (q1, _) = p.query(&s.public, &mut s.client, 1, &mut rng(2)).unwrap();
    let a1 = p.answer(&s.public, &s.server, &q1).unwrap();
    assert_eq!(
        p.recover(&s.public, &mut s.client, st2, &a1)
            .unwrap_err()
            .kind(),
        ErrorKind::Mismatch
    );
    assert_eq!(
        p.query(&s.public, &mut s2.client, 1, &mut rng(3))
            .unwrap_err()
            .kind(),
        ErrorKind::Mismatch
    );
    // A server database of another instance (same shape, other matrices) with a query of this one.
    let other_shape_src = random_cells(space(8), 2, 20, &mut rng(11)).unwrap();
    let s3 = setup_of(&p, other_shape_src, 4);
    assert_eq!(
        p.answer(&s.public, &s3.server, &q1).unwrap_err().kind(),
        ErrorKind::Mismatch
    );
    // A query or an answer of the wrong length.
    let q_bytes = q1.to_bytes();
    let short = DoubleQueryOf::from_bytes(&{
        let mut b = Vec::new();
        b.extend_from_slice(&1u32.to_le_bytes());
        b.extend_from_slice(&5u32.to_le_bytes());
        b.extend_from_slice(&1u32.to_le_bytes());
        b.extend_from_slice(&5u32.to_le_bytes());
        b
    })
    .unwrap();
    assert_eq!(
        p.answer(&s.public, &s.server, &short).unwrap_err().kind(),
        ErrorKind::ShapeMismatch
    );
    let (_, st3) = p.query(&s.public, &mut s.client, 1, &mut rng(4)).unwrap();
    let empty = DoubleAnswerOf::from_bytes(&[0u8; 12]).unwrap();
    assert_eq!(
        p.recover(&s.public, &mut s.client, st3, &empty)
            .unwrap_err()
            .kind(),
        ErrorKind::ShapeMismatch
    );
    assert!(!q_bytes.is_empty());
}

/// Setup and the client refuse buffers above the limits before allocating.
#[test]
fn limits_are_checked_before_allocating() {
    let p = pir(8);
    let src = random_cells(space(8), 3, 20, &mut rng(1)).unwrap();
    let mut ctx = BuildCtx::new(Seed::from_u64(1)).with_limits(Limits {
        max_buffer_words: 1000,
    });
    let e = p
        .setup(src.clone(), &mut ctx, &mut rng(1))
        .map(|_| ())
        .unwrap_err();
    assert_eq!(e.kind(), ErrorKind::TooLarge);
    let s = setup_of(&p, src, 1);
    let mut c = p
        .client_init_with_limits(
            &s.public,
            Limits {
                max_buffer_words: 1000,
            },
        )
        .unwrap();
    let e = p
        .query(&s.public, &mut c, 0, &mut rng(1))
        .map(|_| ())
        .unwrap_err();
    assert_eq!(e.kind(), ErrorKind::TooLarge);
    // A client built from the Public alone recovers.
    let mut c = p.client_init(&s.public).unwrap();
    let (q, st) = p.query(&s.public, &mut c, 4, &mut rng(2)).unwrap();
    let a = p.answer(&s.public, &s.server, &q).unwrap();
    p.recover(&s.public, &mut c, st, &a).unwrap();
}

/// Fresh randomness per query: two queries for one index differ in every vector, and the same rng
/// gives the same query (the secret and the error come from the `rng` argument only).
#[test]
fn queries_are_fresh_and_reproducible() {
    let (p, mut s, _) = instance();
    let (a, _) = p.query(&s.public, &mut s.client, 3, &mut rng(1)).unwrap();
    let (b, _) = p.query(&s.public, &mut s.client, 3, &mut rng(2)).unwrap();
    let (a2, _) = p.query(&s.public, &mut s.client, 3, &mut rng(1)).unwrap();
    assert_eq!(a, a2);
    assert_ne!(a, b);
    let same1 = a
        .first()
        .iter()
        .zip(b.first())
        .filter(|(x, y)| x == y)
        .count();
    assert!(same1 < 4, "{same1} of {} words repeat", a.first().len());
}

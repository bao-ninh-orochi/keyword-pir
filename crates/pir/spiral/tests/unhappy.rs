//! Unhappy paths of `SpiralPir`: malformed or out-of-range wire bytes, indices out of range, objects of another
//! configuration, another client's keys, bad shapes. Each is an error or a wrong cell, never a panic.
use keyword_pir_core::rand_core::SeedableRng;
use keyword_pir_core::{
    BuildCtx, CellArray, DbShape, Error, ErrorKind, IndexPir, PirSetup, PlainSpace, Seed, Wire,
};
use keyword_pir_spiral::layout;
use keyword_pir_spiral::{SpiralAnswer, SpiralConfig, SpiralPir, SpiralPublic, SpiralQuery};
use keyword_pir_testkit::data::random_cells;
use rand_chacha::ChaCha20Rng;

fn rng(s: u64) -> ChaCha20Rng {
    ChaCha20Rng::seed_from_u64(s)
}

fn setup(pir: &SpiralPir, cells: u64, width: u32, client: u64) -> (PirSetup<SpiralPir>, CellArray) {
    let db = random_cells(pir.plain_space(), width, cells, &mut rng(99)).unwrap();
    let s = pir
        .setup(
            db.clone(),
            &mut BuildCtx::new(Seed::from_u64(5)),
            &mut rng(client),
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

#[test]
fn indices_out_of_range_are_errors() {
    let pir = SpiralPir::tiny();
    // 1366 cells of 3 elements at Lambda = 4096 / 3 = 1365 cells per item: 2 items.
    let (mut s, _) = setup(&pir, 1366, 3, 1);
    let cells = pir.plan_for(&s.public).unwrap().arrangement.cells();
    assert_eq!(cells, 2 * 1365);
    for bad in [cells, cells + 1, u64::MAX] {
        assert_eq!(
            kind(pir.query(&s.public, &mut s.client, bad, &mut rng(2))),
            ErrorKind::IndexOutOfRange
        );
    }
    assert!(
        pir.query(&s.public, &mut s.client, cells - 1, &mut rng(2))
            .is_ok()
    );
}

#[test]
fn a_state_of_a_larger_database_is_out_of_range_for_a_smaller_public() {
    let pir = SpiralPir::tiny();
    let (mut big, _) = setup(&pir, 4097, 3, 1);
    let (small, _) = setup(&pir, 5, 3, 1);
    let (q, st) = pir
        .query(&big.public, &mut big.client, 4000, &mut rng(3))
        .unwrap();
    let a = pir.answer(&big.public, &big.server, &q).unwrap();
    // The small `Public` has one item: its client key has other dimensions, and so does the answer.
    let err = pir
        .recover(&small.public, &mut big.client, st, &a)
        .unwrap_err();
    assert!(matches!(
        err.kind(),
        ErrorKind::IndexOutOfRange | ErrorKind::Mismatch | ErrorKind::ShapeMismatch
    ));
}

#[test]
fn a_public_of_another_configuration_is_a_mismatch() {
    let pir = SpiralPir::tiny();
    let other = SpiralPir::new(SpiralConfig {
        t_exp_right: 29,
        ..*pir.config()
    })
    .unwrap();
    let (mut s, _) = setup(&pir, 7, 3, 1);
    let (q, st) = pir.query(&s.public, &mut s.client, 1, &mut rng(2)).unwrap();
    let a = pir.answer(&s.public, &s.server, &q).unwrap();
    assert_eq!(kind(other.plan_for(&s.public)), ErrorKind::Mismatch);
    assert_eq!(
        kind(other.query(&s.public, &mut s.client, 1, &mut rng(2))),
        ErrorKind::Mismatch
    );
    assert_eq!(
        kind(other.answer(&s.public, &s.server, &q)),
        ErrorKind::Mismatch
    );
    assert_eq!(
        kind(other.recover(&s.public, &mut s.client, st, &a)),
        ErrorKind::Mismatch
    );
}

#[test]
fn a_database_or_key_of_another_shape_is_a_mismatch() {
    let pir = SpiralPir::tiny();
    let (mut one, _) = setup(&pir, 5, 3, 1);
    let (many, _) = setup(&pir, 4097, 3, 1);
    // `Public` of 4 items against the key of 1 item.
    assert_eq!(
        kind(pir.query(&many.public, &mut one.client, 0, &mut rng(2))),
        ErrorKind::Mismatch
    );
    // A query for 1 item answered on the database of 4.
    let (q, _) = pir
        .query(&one.public, &mut one.client, 0, &mut rng(2))
        .unwrap();
    assert_eq!(
        kind(pir.answer(&one.public, &many.server, &q)),
        ErrorKind::Mismatch
    );
}

#[test]
fn another_clients_server_does_not_decode_to_the_cell() {
    let pir = SpiralPir::tiny();
    let (mut a, db) = setup(&pir, 300, 8, 1);
    let (b, _) = setup(&pir, 300, 8, 2);
    assert_eq!(a.public, b.public);
    let (q, st) = pir
        .query(&a.public, &mut a.client, 17, &mut rng(3))
        .unwrap();
    // The server holds client b's evaluation keys: the answer is well formed and decodes to noise.
    let wrong = pir.answer(&b.public, &b.server, &q).unwrap();
    let got = pir.recover(&a.public, &mut a.client, st, &wrong).unwrap();
    assert_eq!(got.len(), 8);
    assert_ne!(Some(got.as_slice()), db.cell(17));
}

#[test]
fn malformed_queries_are_wire_errors() {
    let pir = SpiralPir::tiny();
    let (mut s, _) = setup(&pir, 7, 3, 1);
    let (q, _) = pir.query(&s.public, &mut s.client, 1, &mut rng(2)).unwrap();
    let good = q.to_bytes();
    assert_eq!(good.len() as u64, layout::query_bytes());
    assert_eq!(SpiralQuery::from_bytes(&good).unwrap(), q);
    // Truncated, oversized, trailing bytes.
    assert!(SpiralQuery::from_bytes(&good[..good.len() - 1]).is_err());
    assert!(SpiralQuery::from_bytes(&[good.clone(), vec![0u8; 8]].concat()).is_err());
    assert!(SpiralQuery::from_bytes(&[]).is_err());
    // A coefficient equal to q, and 2^64 - 1, in the first and in the last word.
    for (at, v) in [(32usize, layout::Q), (good.len() - 8, u64::MAX)] {
        let mut m = good.clone();
        m[at..at + 8].copy_from_slice(&v.to_ne_bytes());
        assert_eq!(
            kind(SpiralQuery::from_bytes(&m)),
            ErrorKind::ValueOutOfRange
        );
    }
    // A query that is right in length and range still answers (to garbage) without a panic.
    for word in [0u64, 1, layout::Q - 1] {
        let mut m = vec![0u8; good.len()];
        m[..32].fill(0xAB);
        for c in m[32..].chunks_exact_mut(8) {
            c.copy_from_slice(&word.to_ne_bytes());
        }
        let q = SpiralQuery::from_bytes(&m).unwrap();
        assert!(pir.answer(&s.public, &s.server, &q).is_ok());
    }
}

#[test]
fn malformed_answers_are_errors() {
    let pir = SpiralPir::tiny();
    let (mut s, _) = setup(&pir, 7, 3, 1);
    let (q, st) = pir.query(&s.public, &mut s.client, 1, &mut rng(2)).unwrap();
    let a = pir.answer(&s.public, &s.server, &q).unwrap();
    let good = a.to_bytes();
    assert_eq!(SpiralAnswer::from_bytes(&good).unwrap(), a);
    // Length claims: beyond the cap, not a multiple of 8, longer than the input.
    for claim in [u32::MAX, layout::MAX_ANSWER_BYTES as u32 + 8, 12, 1 << 20] {
        let mut m = good.clone();
        m[..4].copy_from_slice(&claim.to_le_bytes());
        assert_eq!(kind(SpiralAnswer::from_bytes(&m)), ErrorKind::Wire);
    }
    assert!(SpiralAnswer::from_bytes(&good[..good.len() - 1]).is_err());
    // A well-formed answer of the wrong length for this `Public` is a shape error at `recover`.
    let short =
        SpiralAnswer::from_bytes(&[8u32.to_le_bytes().to_vec(), vec![0u8; 8]].concat()).unwrap();
    assert_eq!(
        kind(pir.recover(&s.public, &mut s.client, st, &short)),
        ErrorKind::ShapeMismatch
    );
    // An entry of the first row at or above q2 is a range error. The tiny set has q2_bits = 22.
    let mut m = good[4..].to_vec();
    m[..3].copy_from_slice(&[0xFF, 0xFF, 0x3F]);
    let big =
        SpiralAnswer::from_bytes(&[(m.len() as u32).to_le_bytes().to_vec(), m].concat()).unwrap();
    let (_, st) = pir.query(&s.public, &mut s.client, 1, &mut rng(2)).unwrap();
    assert_eq!(
        kind(pir.recover(&s.public, &mut s.client, st, &big)),
        ErrorKind::ValueOutOfRange
    );
}

#[test]
fn malformed_publics_are_errors() {
    let pir = SpiralPir::tiny();
    let (s, _) = setup(&pir, 7, 3, 1);
    let good = s.public.to_bytes();
    assert_eq!(SpiralPublic::from_bytes(&good).unwrap(), s.public);
    for cut in 0..good.len() {
        assert!(SpiralPublic::from_bytes(&good[..cut]).is_err());
    }
    // Every word set to extreme values: decode or plan_for fails, never panics.
    for at in (0..good.len() - 8).step_by(4) {
        for v in [0u32, 1, u32::MAX, 1 << 31] {
            let mut m = good.clone();
            m[at..at + 4].copy_from_slice(&v.to_le_bytes());
            if let Ok(pp) = SpiralPublic::from_bytes(&m) {
                let _ = pir.plan_for(&pp);
                let _ = pir.sizes(&pp);
            }
        }
    }
    // A cell count beyond the template's capacity is `TooLarge` at `plan_for`, with nothing allocated.
    let mut m = good.clone();
    m[36..44].copy_from_slice(&u64::MAX.to_le_bytes());
    let pp = SpiralPublic::from_bytes(&m).unwrap();
    assert_eq!(kind(pir.plan_for(&pp)), ErrorKind::TooLarge);
}

#[test]
fn bad_database_shapes_are_typed_errors() {
    let pir = SpiralPir::tiny();
    let space = pir.plain_space();
    let shape = |cells, width, space| DbShape {
        cells,
        width,
        space,
    };
    // A cell wider than one item (4096 elements for n = 1).
    assert_eq!(
        kind(pir.plan(&shape(4, 4097, space))),
        ErrorKind::ShapeMismatch
    );
    let wide = CellArray::zeros(space, 4097, 2).unwrap();
    assert_eq!(
        kind(pir.setup(wide, &mut BuildCtx::new(Seed::from_u64(1)), &mut rng(1))),
        ErrorKind::ShapeMismatch
    );
    // More cells than the template holds: 128 * 4 items of 1365 cells.
    let cap = 128 * 4 * 1365;
    assert!(pir.plan(&shape(cap, 3, space)).is_ok());
    assert_eq!(
        kind(pir.plan(&shape(cap + 1, 3, space))),
        ErrorKind::TooLarge
    );
    // Another plaintext space, an empty database, a zero width.
    assert_eq!(
        kind(pir.plan(&shape(4, 3, PlainSpace::pow2(7).unwrap()))),
        ErrorKind::Mismatch
    );
    assert!(pir.plan(&shape(0, 3, space)).is_err());
    assert!(pir.plan(&shape(4, 0, space)).is_err());
    // The caller's allocation ceiling in the build context.
    let db = CellArray::zeros(space, 3, 4).unwrap();
    let mut ctx = BuildCtx::new(Seed::from_u64(1)).with_limits(keyword_pir_core::Limits {
        max_buffer_words: 10,
    });
    assert_eq!(
        kind(pir.setup(db, &mut ctx, &mut rng(1))),
        ErrorKind::TooLarge
    );
}

#[test]
fn a_configuration_out_of_range_is_rejected_at_construction() {
    let t = *SpiralPir::tiny().config();
    for bad in [
        SpiralConfig { n: 0, ..t },
        SpiralConfig { n: 5, ..t },
        SpiralConfig { kappa: 17, ..t },
        SpiralConfig { dim0: 2049, ..t },
        SpiralConfig { q2_bits: 13, ..t },
        SpiralConfig { q2_bits: 15, ..t },
        SpiralConfig { q2_bits: 31, ..t },
        SpiralConfig { t_gsw: 0, ..t },
    ] {
        assert_eq!(
            kind(SpiralPir::new(bad)),
            ErrorKind::InvalidParams,
            "{bad:?}"
        );
    }
}

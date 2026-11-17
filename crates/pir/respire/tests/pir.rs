//! `RespirePir` as an `IndexPir`: round trips, wire sizes against the plan and the vendored size functions, the
//! upload, and the unhappy paths (garbled wire bytes, out-of-range indices, a `Public` that does not fit, another
//! client's server).
use keyword_pir_core::{
    BuildCtx, CellArray, DbShape, Error, ErrorKind, IndexPir, Limits, PirSetup, PlainSpace, Seed,
    Wire,
};
use keyword_pir_respire::presets::{
    DevShape, L256D3Full, L256D4Full, L1024D3Full, L1024D4Full, PRESET_LIMITS, ToyShape,
};
use keyword_pir_respire::respire::scheme::Respire;
use keyword_pir_respire::shape::{answer_bytes, eval_key_bytes, query_bytes};
use keyword_pir_respire::{RespirePir, RespireShape};
use keyword_pir_testkit::data::{random_cells, rng};

fn setup<S: RespireShape>(
    pir: &RespirePir<S>,
    cells: u64,
    width: u32,
    seed: u64,
) -> (PirSetup<RespirePir<S>>, CellArray) {
    let mut r = rng(seed);
    let db = random_cells(pir.plain_space(), width, cells, &mut r).expect("cells");
    let s = pir
        .setup(db.clone(), &mut BuildCtx::new(Seed::from_u64(seed)), &mut r)
        .expect("setup");
    (s, db)
}

fn toy() -> RespirePir<ToyShape> {
    RespirePir::<ToyShape>::tiny()
}

/// The plaintext space is `Z_32` (`kappa = 5`, the source's choice), the caps and the id are as declared.
#[test]
fn metadata() {
    let pir = toy();
    assert_eq!(pir.plain_space(), PlainSpace::pow2(5).unwrap());
    let info = pir.info();
    assert_eq!(info.id, "respire");
    assert_eq!(info.citation, "burton2024respire");
    assert!(info.caps.contains(keyword_pir_core::Caps::CLIENT_KEYS));
    assert!(info.caps.contains(keyword_pir_core::Caps::HINTLESS));
    assert!(!info.caps.contains(keyword_pir_core::Caps::ADDITIVE));
    // P10: the claim is present at the P10 parameters (`tests/p10_params.rs` has the control).
    assert_eq!(info.security.map(|c| c.bits), Some(128.0));
    assert!(pir.requires_equal_parts());
    assert_eq!(
        pir.client_init(&setup(&pir, 5, 3, 1).0.public)
            .unwrap_err()
            .kind(),
        ErrorKind::Unsupported
    );
}

/// Round trip at the development shape (4096 records), cells of 100 elements: first, last, middle.
#[test]
fn dev_shape_roundtrip() {
    let pir = RespirePir::<DevShape>::new().unwrap();
    let (mut s, db) = setup(&pir, 300, 100, 11);
    let mut r = rng(12);
    for i in [0u64, 150, 299] {
        let (q, st) = pir.query(&s.public, &mut s.client, i, &mut r).unwrap();
        let a = pir.answer(&s.public, &s.server, &q).unwrap();
        let got = pir.recover(&s.public, &mut s.client, st, &a).unwrap();
        assert_eq!(Some(got.as_slice()), db.cell(i), "cell {i}");
    }
}

/// The whole protocol through the wire: encode, decode, answer, encode, decode, recover; every payload is exactly
/// what the plan says, and equals the vendored size functions (query with its two 32-byte seeds).
#[test]
fn wire_roundtrip_and_sizes() {
    let pir = toy();
    let (mut s, db) = setup(&pir, 40, 7, 21);
    let plan = pir.plan_for(&s.public).unwrap();
    let mut r = rng(22);
    let (q, st) = pir.query(&s.public, &mut s.client, 17, &mut r).unwrap();
    let qb = q.to_bytes();
    assert_eq!(qb.len() as u64, plan.sizes.query);
    assert_eq!(
        plan.sizes.query,
        ToyShape::params_query_one_size() as u64 + 64
    );
    assert_eq!(plan.sizes.query, query_bytes::<ToyShape>());
    let q2 = <RespirePir<ToyShape> as IndexPir>::Query::from_bytes(&qb).unwrap();
    let a = pir.answer(&s.public, &s.server, &q2).unwrap();
    let ab = a.to_bytes();
    assert_eq!(ab.len() as u64, plan.sizes.answer);
    assert_eq!(
        plan.sizes.answer,
        ToyShape::params_response_one_size(1) as u64
    );
    assert_eq!(plan.sizes.answer, answer_bytes::<ToyShape>());
    let a2 = <RespirePir<ToyShape> as IndexPir>::Answer::from_bytes(&ab).unwrap();
    let got = pir.recover(&s.public, &mut s.client, st, &a2).unwrap();
    assert_eq!(Some(got.as_slice()), db.cell(17));
    assert_eq!(s.public.to_bytes().len() as u64, plan.sizes.public);
    assert_eq!(plan.sizes.hint, 0);
}

/// `Sizes::upload` is the length of the serialization of the evaluation keys as built. The vendored
/// `params_public_param_size` counts the same keys with the uniform row of each matrix replaced by a PRG seed (a
/// compression that neither upstream nor the vendored scheme implements), which is exactly half.
#[test]
fn upload_is_the_length_of_the_serialized_keys() {
    let pir = toy();
    let (s, _) = setup(&pir, 5, 3, 31);
    let plan = pir.plan_for(&s.public).unwrap();
    let bytes = s.server.upload_bytes();
    assert_eq!(bytes.len() as u64, plan.sizes.upload);
    assert_eq!(plan.sizes.upload, eval_key_bytes(&ToyShape::params()));
    // Unseeded: exactly twice the vendored (seed-compressed) count.
    assert_eq!(
        plan.sizes.upload,
        2 * ToyShape::params_public_param_size() as u64
    );
    // The serialization depends on the client key: two clients upload different bytes.
    let (s2, _) = setup(&pir, 5, 3, 32);
    assert_ne!(bytes, s2.server.upload_bytes());
}

/// The paper-scale shapes plan without allocating: sizes equal the study's figures (A2 report, from
/// `Respire::params_*`), the upload is the unseeded 10.3 MB, the ceiling is enforced.
#[test]
fn paper_shapes_plan() {
    fn check<S: RespireShape>(query_no_seeds: u64, answer: u64, upload: u64, capacity: u64) {
        let pir = RespirePir::<S>::new().unwrap().with_limits(PRESET_LIMITS);
        let shape = DbShape {
            cells: 1_000_000,
            width: 423,
            space: pir.plain_space(),
        };
        let plan = pir.plan(&shape).unwrap();
        assert_eq!(plan.sizes.query, query_no_seeds + 64);
        assert_eq!(plan.sizes.answer, answer);
        assert_eq!(plan.sizes.upload, upload);
        assert_eq!(plan.sizes.public, 28);
        assert_eq!(plan.arrangement.cells(), capacity);
        assert_eq!(plan.work.cells_processed, capacity);
        assert_eq!(plan.bounds.paper.label, "respire-estimator");
        assert!(plan.bounds.paper.delta.log2() < -40.0, "{:?}", plan.bounds);
        assert!(plan.bounds.alt.is_none());
    }
    check::<L256D3Full>(4557, 2112, 10_301_440, 1_130_496);
    check::<L256D4Full>(4375, 2176, 10_301_440, 1_077_248);
    check::<L1024D3Full>(8358, 6912, 10_172_416, 1_130_496);
    check::<L1024D4Full>(7994, 6912, 10_172_416, 1_077_248);
}

/// The default ceiling (8 GiB) refuses the 17 GiB database of `L1024D3Full` at `plan`, before any allocation.
#[test]
fn the_ceiling_is_enforced() {
    let pir = RespirePir::<L1024D3Full>::new().unwrap();
    let shape = DbShape {
        cells: 1000,
        width: 100,
        space: pir.plain_space(),
    };
    assert_eq!(pir.plan(&shape).unwrap_err().kind(), ErrorKind::TooLarge);
    let small = toy().with_limits(Limits {
        max_buffer_words: 10,
    });
    let mut r = rng(1);
    let db = random_cells(small.plain_space(), 3, 4, &mut r).unwrap();
    let err = small
        .setup(db, &mut BuildCtx::new(Seed::from_u64(1)), &mut r)
        .unwrap_err();
    assert_eq!(err.kind(), ErrorKind::TooLarge);
}

/// `plan` rejects shapes the type cannot hold: too many cells (zero padding counted), too wide, empty, another
/// plaintext space.
#[test]
fn plan_rejects_what_the_shape_cannot_hold() {
    let pir = toy();
    let space = pir.plain_space();
    let ok = |cells, width| {
        pir.plan(&DbShape {
            cells,
            width,
            space,
        })
    };
    assert!(ok(64, 512).is_ok());
    assert!(matches!(
        ok(65, 3),
        Err(Error::ShapeMismatch {
            expected: 64,
            got: 65,
            ..
        })
    ));
    assert!(matches!(
        ok(10, 513),
        Err(Error::ShapeMismatch {
            expected: 512,
            got: 513,
            ..
        })
    ));
    assert!(ok(0, 3).is_err());
    assert!(ok(3, 0).is_err());
    let other = pir.plan(&DbShape {
        cells: 3,
        width: 3,
        space: PlainSpace::pow2(4).unwrap(),
    });
    assert_eq!(other.unwrap_err().kind(), ErrorKind::Mismatch);
    // `setup` agrees with `plan`.
    let mut r = rng(2);
    let wide = random_cells(space, 513, 2, &mut r).unwrap();
    assert!(
        pir.setup(wide, &mut BuildCtx::new(Seed::from_u64(1)), &mut r)
            .is_err()
    );
    let many = random_cells(space, 3, 65, &mut r).unwrap();
    assert!(
        pir.setup(many, &mut BuildCtx::new(Seed::from_u64(1)), &mut r)
            .is_err()
    );
}

/// A cell of the maximal width `D3 = 512` round-trips.
#[test]
fn full_width_cells_roundtrip() {
    let pir = toy();
    let (mut s, db) = setup(&pir, 9, 512, 41);
    let mut r = rng(42);
    for i in [0u64, 8] {
        let (q, st) = pir.query(&s.public, &mut s.client, i, &mut r).unwrap();
        let a = pir.answer(&s.public, &s.server, &q).unwrap();
        let got = pir.recover(&s.public, &mut s.client, st, &a).unwrap();
        assert_eq!(Some(got.as_slice()), db.cell(i));
    }
}

/// Indices at or above the number of cells are `IndexOutOfRange`, also when the shape has room (the zero padding
/// is not addressable); a state whose index does not fit the `Public` is refused at `recover`.
#[test]
fn index_out_of_range() {
    let pir = toy();
    let (mut s, _) = setup(&pir, 5, 3, 51);
    let mut r = rng(52);
    for bad in [5u64, 6, 63, 64, u64::MAX] {
        let err = pir
            .query(&s.public, &mut s.client, bad, &mut r)
            .unwrap_err();
        assert!(
            matches!(err, Error::IndexOutOfRange { index, bound: 5, .. } if index == bad),
            "{err:?}"
        );
    }
    // A query for cell 4 of the larger database, recovered against the `Public` of a smaller one.
    let (mut big, _) = setup(&pir, 8, 3, 53);
    let (small, _) = setup(&pir, 2, 3, 54);
    let (q, st) = pir.query(&big.public, &mut big.client, 4, &mut r).unwrap();
    let a = pir.answer(&big.public, &big.server, &q).unwrap();
    let err = pir
        .recover(&small.public, &mut big.client, st, &a)
        .unwrap_err();
    assert_eq!(err.kind(), ErrorKind::IndexOutOfRange, "{err}");
}

/// A `Public` that does not describe the server's database, or a `Public` of another shape type, is a `Mismatch`.
#[test]
fn mismatched_public() {
    let pir = toy();
    let (mut a, _) = setup(&pir, 5, 3, 61);
    let (b, _) = setup(&pir, 6, 3, 62);
    let mut r = rng(63);
    let (q, _) = pir.query(&a.public, &mut a.client, 1, &mut r).unwrap();
    // Server of 5 cells, `Public` of 6.
    let err = pir.answer(&b.public, &a.server, &q).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::Mismatch, "{err}");
    // Same cell count, other width.
    let (c, _) = setup(&pir, 5, 4, 64);
    assert_eq!(
        pir.answer(&c.public, &a.server, &q).unwrap_err().kind(),
        ErrorKind::Mismatch
    );
    // The `Public` of the development shape under the toy PIR.
    let dev = RespirePir::<DevShape>::new().unwrap();
    let (d, _) = setup(&dev, 5, 3, 65);
    let foreign =
        <RespirePir<ToyShape> as IndexPir>::Public::from_bytes(&d.public.to_bytes()).unwrap();
    assert_eq!(
        pir.plan_for(&foreign).unwrap_err().kind(),
        ErrorKind::Mismatch
    );
    assert!(pir.query(&foreign, &mut a.client, 0, &mut r).is_err());
}

/// A `Public` that decodes but is out of bounds for the shape is an error from `plan_for`, never a panic.
#[test]
fn public_out_of_bounds() {
    let pir = toy();
    let (s, _) = setup(&pir, 5, 3, 71);
    let good = s.public.to_bytes();
    // Layout: shape id (8), cells (8), width (4), salt (8).
    let with = |at: usize, bytes: &[u8]| {
        let mut m = good.clone();
        m[at..at + bytes.len()].copy_from_slice(bytes);
        <RespirePir<ToyShape> as IndexPir>::Public::from_bytes(&m).unwrap()
    };
    for pp in [
        with(8, &0u64.to_le_bytes()),
        with(8, &65u64.to_le_bytes()),
        with(8, &u64::MAX.to_le_bytes()),
        with(16, &0u32.to_le_bytes()),
        with(16, &513u32.to_le_bytes()),
        with(16, &u32::MAX.to_le_bytes()),
        with(0, &1u64.to_le_bytes()),
    ] {
        assert!(pir.plan_for(&pp).is_err());
        assert!(pir.sizes(&pp).is_err());
    }
    // The salt is free: another salt is another valid `Public`.
    assert!(pir.plan_for(&with(20, &7u64.to_le_bytes())).is_ok());
}

/// Garbled wire bytes: trailing or missing bytes, an unreduced coefficient, an unreduced answer coefficient,
/// non-zero padding.
#[test]
fn garbled_wire_bytes() {
    type Q = <RespirePir<ToyShape> as IndexPir>::Query;
    type A = <RespirePir<ToyShape> as IndexPir>::Answer;
    let pir = toy();
    let (mut s, _) = setup(&pir, 5, 3, 81);
    let mut r = rng(82);
    let (q, st) = pir.query(&s.public, &mut s.client, 2, &mut r).unwrap();
    let a = pir.answer(&s.public, &s.server, &q).unwrap();
    let _ = pir.recover(&s.public, &mut s.client, st, &a);
    let (qb, ab) = (q.to_bytes(), a.to_bytes());

    // Length: one byte too many or too few, empty, a huge claimed size cannot exist (no counts on the wire).
    for bytes in [&qb[..qb.len() - 1], &[], &[0xFF; 3]] {
        assert_eq!(Q::from_bytes(bytes).unwrap_err().kind(), ErrorKind::Wire);
    }
    assert_eq!(
        Q::from_bytes(&[qb.as_slice(), &[0]].concat())
            .unwrap_err()
            .kind(),
        ErrorKind::Wire
    );
    assert_eq!(
        A::from_bytes(&ab[..ab.len() - 1]).unwrap_err().kind(),
        ErrorKind::Wire
    );
    assert_eq!(
        A::from_bytes(&[ab.as_slice(), &[0]].concat())
            .unwrap_err()
            .kind(),
        ErrorKind::Wire
    );
    assert_eq!(
        A::from_bytes(&[0xFF; 5000]).unwrap_err().kind(),
        ErrorKind::Wire
    );

    // A query coefficient not below Q1 (all ones in the first 56-bit coefficient after the 32-byte seed).
    let mut bad = qb.clone();
    bad[32..39].fill(0xFF);
    assert_eq!(Q::from_bytes(&bad).unwrap_err().kind(), ErrorKind::Wire);
    // An answer coefficient not below Q2 = 16760833 < 2^24 (the first 24 bits all ones).
    let mut bad = ab.clone();
    bad[0..3].fill(0xFF);
    assert_eq!(A::from_bytes(&bad).unwrap_err().kind(), ErrorKind::Wire);
    // Non-zero padding in the first-dimension stream: 8 coefficients of 56 bits have none, so it is the GSW stream
    // of the query that is checked through its coefficient bound; the padding rule itself is tested in `bits.rs`.
    assert!(Q::from_bytes(&qb).is_ok() && A::from_bytes(&ab).is_ok());
}

/// A query decoded from mutated bytes that still parses is answered without a panic (the server's input is
/// untrusted); the answer is wrong, not an error, which is inherent.
#[test]
fn mutated_queries_do_not_panic() {
    type Q = <RespirePir<ToyShape> as IndexPir>::Query;
    let pir = toy();
    let (mut s, _) = setup(&pir, 5, 3, 91);
    let mut r = rng(92);
    let (q, _) = pir.query(&s.public, &mut s.client, 2, &mut r).unwrap();
    let qb = q.to_bytes();
    let mut reached = 0;
    for at in [0usize, 31, 32, 40, 100, qb.len() - 1] {
        let mut m = qb.clone();
        m[at] ^= 0x5A;
        if let Ok(q) = Q::from_bytes(&m) {
            reached += 1;
            let _ = pir.answer(&s.public, &s.server, &q);
        }
    }
    assert!(reached > 0);
}

/// A server that holds another client's evaluation keys cannot serve this client: the answer decrypts to something
/// else (not an error, not a panic). Cells of 40 elements make a chance match negligible (2^-200).
#[test]
fn another_clients_server() {
    let pir = toy();
    let space = pir.plain_space();
    let mut r = rng(101);
    let db = random_cells(space, 40, 12, &mut r).unwrap();
    let mk = |seed: u64| {
        pir.setup(
            db.clone(),
            &mut BuildCtx::new(Seed::from_u64(1)),
            &mut rng(seed),
        )
        .unwrap()
    };
    let (mut a, b) = (mk(1), mk(2));
    // Same database, same seed, so equal `Public`; only the client keys differ.
    assert_eq!(a.public, b.public);
    let (q, st) = pir.query(&a.public, &mut a.client, 3, &mut r).unwrap();
    let wrong = pir.answer(&b.public, &b.server, &q).unwrap();
    let got = pir.recover(&a.public, &mut a.client, st, &wrong).unwrap();
    assert_ne!(Some(got.as_slice()), db.cell(3));
    // Its own server does serve it.
    let (q, st) = pir.query(&a.public, &mut a.client, 3, &mut r).unwrap();
    let right = pir.answer(&a.public, &a.server, &q).unwrap();
    assert_eq!(
        Some(
            pir.recover(&a.public, &mut a.client, st, &right)
                .unwrap()
                .as_slice()
        ),
        db.cell(3)
    );
}

/// `Public` is the same bytes whatever the client rng; the client key, not `Public`, depends on it. Another build
/// seed gives another `Public`.
#[test]
fn public_is_independent_of_the_client_rng() {
    let pir = toy();
    let mut r0 = rng(111);
    let db = random_cells(pir.plain_space(), 3, 6, &mut r0).unwrap();
    let mk = |seed: u64, client: u64| {
        pir.setup(
            db.clone(),
            &mut BuildCtx::new(Seed::from_u64(seed)),
            &mut rng(client),
        )
        .unwrap()
    };
    let (a, b, c) = (mk(1, 1), mk(1, 2), mk(2, 1));
    assert_eq!(a.public.to_bytes(), b.public.to_bytes());
    assert_ne!(a.public.to_bytes(), c.public.to_bytes());
    assert_ne!(a.server.upload_bytes(), b.server.upload_bytes());
}

/// The client holds the key and `Debug` of it prints nothing of it.
#[test]
fn debug_prints_no_key_material() {
    let pir = toy();
    let (s, _) = setup(&pir, 5, 3, 121);
    assert_eq!(format!("{:?}", s.client), "RespireClient { .. }");
    let all = format!("{:?} {:?} {:?}", s.public, s.client, s.server);
    assert!(!all.contains("evals") && !all.contains("coeff"), "{all}");
}

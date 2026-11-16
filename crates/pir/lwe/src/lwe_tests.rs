//! Unit tests of `LwePir` through the public trait surface: round trips on every shape policy and
//! both flavors, the linear-answer queries, the additive merge, payload sizes against the plan,
//! wire round trips and hardening, and the analytic bound tables.
//!

use keyword_pir_core::{
    AdditivePir, Alignment, AlignmentHint, BuildCtx, CellArray, CellMatrix, DbShape, Error,
    ErrorKind, IndexPir, LinearAnswerPir, PlainSpace, Profile, QueryVector, Seed, Wire,
};
use keyword_pir_testkit::data::rng_from_byte as rng;
use rand_core::Rng;

use crate::scheme::{Frodo, LweScheme, Simple};
use crate::{FrodoPir, KernelProfile, LwePir, LwePublic, ShapePolicy, SimplePir};

fn space(kappa: u32) -> PlainSpace {
    PlainSpace::pow2(kappa).unwrap()
}

/// `n` cells of width `w`, pseudo-random, canonical in `Z_{2^kappa}`.
fn cells(kappa: u32, n: u64, w: u32, salt: u64) -> CellArray {
    let mask = (1u64 << kappa) - 1;
    let data: Vec<u16> = (0..n * u64::from(w))
        .map(|i| {
            let v = (i + salt).wrapping_mul(0x9E37_79B9_7F4A_7C15);
            u16::try_from((v >> 29) & mask).unwrap()
        })
        .collect();
    CellArray::new(space(kappa), w, data).unwrap()
}

fn err_of<T>(r: keyword_pir_core::Result<T>) -> Error {
    match r {
        Err(e) => e,
        Ok(_) => panic!("expected an error"),
    }
}

fn ctx(x: u64) -> BuildCtx {
    BuildCtx::new(Seed::from_u64(x))
}

const POLICIES: [ShapePolicy; 5] = [
    ShapePolicy::OnePerRow,
    ShapePolicy::Square,
    ShapePolicy::Lanes(1),
    ShapePolicy::Lanes(4),
    ShapePolicy::Fixed { rows: 6, lanes: 7 },
];

fn round_trip<S: LweScheme>(base: &LwePir<S>) {
    for policy in POLICIES {
        let pir = base.clone().with_shape(policy);
        let (n_cells, w) = (37u64, 5u32);
        let db = cells(8, n_cells, w, 3);
        let reference = db.clone();
        let setup = pir.setup(db, &mut ctx(1), &mut rng(1)).unwrap();
        let (pp, mut cp, sdb) = (setup.public, setup.client, setup.server);
        let plan = pir.plan_for(&pp).unwrap();
        let bound = plan.arrangement.cells();
        assert!(bound >= n_cells, "{policy:?}");
        let mut indices = vec![0, 1, n_cells / 2, n_cells - 1];
        let mut dice = rng(77);
        indices.extend((0..3).map(|_| dice.next_u64() % n_cells));
        if bound > n_cells {
            indices.push(bound - 1); // zero padding is readable (D82 (3))
        }
        for (k, &i) in indices.iter().enumerate() {
            let (q, st) = pir.query(&pp, &mut cp, i, &mut rng(k as u8 + 10)).unwrap();
            let ans = pir.answer(&pp, &sdb, &q).unwrap();
            let got = pir.recover(&pp, &mut cp, st, &ans).unwrap();
            let want: Vec<u16> = if i < n_cells {
                reference.cell(i).unwrap().to_vec()
            } else {
                vec![0; w as usize]
            };
            assert_eq!(got, want, "{} {policy:?} index {i}", S::NAME);
        }
        // I6: past rho * L is a typed error.
        let err = pir.query(&pp, &mut cp, bound, &mut rng(99)).unwrap_err();
        assert_eq!(err.kind(), ErrorKind::IndexOutOfRange);
    }
}

#[test]
fn round_trip_every_policy_frodo() {
    round_trip(&FrodoPir::tiny());
}

#[test]
fn round_trip_every_policy_simple() {
    round_trip(&SimplePir::tiny());
}

/// F-LWEA-01: a `Fixed` shape with slack rows is built as planned (`plan == plan_for`), and every
/// index below `rows·lanes` reads back (the cells, then zeros).
#[test]
fn fixed_shape_with_slack_rows_is_built_as_planned() {
    fn check<S: LweScheme>(base: LwePir<S>) {
        let pir = base.with_shape(ShapePolicy::Fixed { rows: 10, lanes: 2 });
        let db = cells(8, 5, 1, 4);
        let reference = db.clone();
        let shape = DbShape {
            cells: 5,
            width: 1,
            space: space(8),
        };
        let planned = pir.plan(&shape).unwrap();
        let setup = pir.setup(db, &mut ctx(5), &mut rng(5)).unwrap();
        assert_eq!(setup.public.rows(), 10);
        assert_eq!(setup.public.lanes(), 2);
        assert_eq!(planned, pir.plan_for(&setup.public).unwrap());
        let (pp, mut cp, sdb) = (setup.public, setup.client, setup.server);
        for i in 0..20u64 {
            let (q, st) = pir.query(&pp, &mut cp, i, &mut rng(i as u8)).unwrap();
            let ans = pir.answer(&pp, &sdb, &q).unwrap();
            let got = pir.recover(&pp, &mut cp, st, &ans).unwrap();
            let want = reference
                .cell(i)
                .map_or_else(|| vec![0u16], <[u16]>::to_vec);
            assert_eq!(got, want, "{} index {i}", S::NAME);
        }
    }
    check(FrodoPir::tiny());
    check(SimplePir::tiny());
}

/// F-LWEA-04: a hint of more than `u32::MAX` words (it cannot be encoded) is refused by the plan and
/// by `setup` before anything is allocated, whatever `Limits` allow.
#[test]
fn hint_beyond_u32_words_is_refused_under_any_limits() {
    let pir = FrodoPir::tiny().with_lwe_dim(8192);
    let width = (1u32 << 19) + 1; // n * omega = 4_294_975_488 > u32::MAX
    let shape = keyword_pir_core::MatrixShape {
        rows: 1,
        lanes: 1,
        width,
        space: space(8),
    };
    assert_eq!(err_of(pir.plan_matrix(&shape)).kind(), ErrorKind::TooLarge);
    // Just below the bound it still plans.
    let ok = keyword_pir_core::MatrixShape {
        width: (1u32 << 19) - 1,
        ..shape
    };
    assert!(pir.plan_matrix(&ok).is_ok());
    // `setup` refuses before the 16 GiB hint is allocated (the database is only 1 MiB).
    let db = CellArray::zeros(space(8), width, 1).unwrap();
    let mut c = ctx(1).with_limits(keyword_pir_core::Limits {
        max_buffer_words: u64::MAX,
    });
    assert_eq!(
        err_of(pir.setup(db, &mut c, &mut rng(1))).kind(),
        ErrorKind::TooLarge
    );
}

/// F-LWEB-01: a cell `>= p` written through `lane_mut(..).row_mut(..)` is a typed error in every build
/// profile (it used to panic in debug and be accepted in release).
#[test]
fn setup_matrix_refuses_a_cell_at_or_above_p() {
    for (bad, kappa) in [(0xFFFFu16, 8u32), (256, 8), (1 << 9, 9)] {
        let pir = FrodoPir::new(space(kappa)).unwrap().with_lwe_dim(64);
        let mut m = CellMatrix::zeros(space(kappa), 4, 1, 2).unwrap();
        m.lane_mut(0).unwrap().row_mut(1)[1] = bad;
        let e = err_of(pir.setup_matrix(m, &mut ctx(1), &mut rng(1)));
        assert_eq!(
            e.kind(),
            ErrorKind::ValueOutOfRange,
            "{bad} at kappa {kappa}"
        );
    }
    // The largest canonical value is still accepted.
    let pir = FrodoPir::tiny();
    let mut m = CellMatrix::zeros(space(8), 4, 1, 2).unwrap();
    m.lane_mut(0).unwrap().row_mut(1)[1] = 255;
    assert!(pir.setup_matrix(m, &mut ctx(1), &mut rng(1)).is_ok());
}

#[test]
fn round_trip_through_a_deserialized_public() {
    // client_init rebuilds A from pp alone (lazily, on the first query).
    let pir = FrodoPir::tiny().with_shape(ShapePolicy::Lanes(3));
    let setup = pir
        .setup(cells(8, 20, 4, 9), &mut ctx(2), &mut rng(2))
        .unwrap();
    let pp = LwePublic::from_bytes(&setup.public.to_bytes()).unwrap();
    assert_eq!(pp, setup.public);
    let mut cp = pir.client_init(&pp).unwrap();
    let (q, st) = pir.query(&pp, &mut cp, 11, &mut rng(3)).unwrap();
    let ans = pir.answer(&pp, &setup.server, &q).unwrap();
    let got = pir.recover(&pp, &mut cp, st, &ans).unwrap();
    assert_eq!(got, cells(8, 20, 4, 9).cell(11).unwrap());
    // A client built for another instance is refused.
    let other = pir
        .setup(cells(8, 20, 4, 9), &mut ctx(3), &mut rng(2))
        .unwrap();
    let mut wrong = pir.client_init(&other.public).unwrap();
    assert_eq!(
        pir.query(&pp, &mut wrong, 0, &mut rng(4))
            .unwrap_err()
            .kind(),
        ErrorKind::Mismatch
    );
}

#[test]
fn setup_is_bit_identical_across_thread_counts_and_equals_setup_matrix() {
    let pir = SimplePir::tiny().with_shape(ShapePolicy::Lanes(3));
    let db = cells(8, 41, 6, 5);
    let one = pir.setup(db.clone(), &mut ctx(7), &mut rng(0)).unwrap();
    let four = pir
        .setup(db.clone(), &mut ctx(7).with_threads(4), &mut rng(0))
        .unwrap();
    assert_eq!(one.public.to_bytes(), four.public.to_bytes());
    // N2: setup(db) == setup_matrix(arrange(db)).
    let matrix = db.into_matrix(3).unwrap();
    let viaa = pir.setup_matrix(matrix, &mut ctx(7), &mut rng(0)).unwrap();
    assert_eq!(one.public, viaa.public);
    // Phases are logged in order.
    let mut c = ctx(7);
    pir.setup(cells(8, 9, 2, 1), &mut c, &mut rng(0)).unwrap();
    let names: Vec<_> = c.phases().iter().map(|r| r.name).collect();
    assert_eq!(names, ["lift", "expand", "hint"]);
}

#[test]
fn setup_checks_limits_before_allocating() {
    let pir = FrodoPir::tiny();
    let mut c = ctx(1).with_limits(keyword_pir_core::Limits {
        max_buffer_words: 100,
    });
    let err = err_of(pir.setup(cells(8, 50, 3, 1), &mut c, &mut rng(0)));
    assert_eq!(err.kind(), ErrorKind::TooLarge);
    assert!(c.phases().is_empty(), "nothing ran");
}

fn naive_xdb(db: &CellMatrix, x: &[u32], p: u64) -> Vec<u16> {
    let omega = usize::try_from(db.omega()).unwrap();
    (0..omega)
        .map(|j| {
            let mut acc = 0u64;
            for (r, &xr) in x.iter().enumerate() {
                acc += u64::from(xr) * u64::from(db.as_slice()[r * omega + j]);
            }
            u16::try_from(acc % p).unwrap()
        })
        .collect()
}

fn linear<S: LweScheme>(pir: &LwePir<S>) {
    let (rows, lanes, w) = (23u32, 3u32, 4u32);
    let sp = space(8);
    let data: Vec<u16> = (0..u64::from(rows * lanes * w))
        .map(|i| u16::try_from((i * 37 + 11) % 256).unwrap())
        .collect();
    let m = CellMatrix::new(sp, rows, lanes, w, data).unwrap();
    let setup = pir
        .setup_matrix(m.clone(), &mut ctx(4), &mut rng(0))
        .unwrap();
    let (pp, mut cp) = (setup.public, setup.client);
    assert_eq!(
        pir.matrix_shape(&pp).unwrap(),
        pir.plan_for(&pp).unwrap().arrangement
    );
    let dense: Vec<u16> = (0..rows)
        .map(|r| u16::try_from((r * 5 + 1) % 256).unwrap())
        .collect();
    let sparse = vec![(2u32, 7u16), (9, 255), (22, 1)];
    let mut sparse_dense = vec![0u32; rows as usize];
    for &(r, c) in &sparse {
        sparse_dense[r as usize] = u32::from(c);
    }
    let mut unit = vec![0u32; rows as usize];
    unit[5] = 1;
    let cases = [
        (
            QueryVector::Dense(dense.clone()),
            dense.iter().map(|&c| u32::from(c)).collect::<Vec<_>>(),
        ),
        (QueryVector::Sparse(sparse), sparse_dense),
        (QueryVector::Unit(5), unit),
    ];
    for (k, (x, xs)) in cases.iter().enumerate() {
        let (q, st) = pir
            .query_vector(&pp, &mut cp, x, &mut rng(k as u8 + 20))
            .unwrap();
        let ans = pir.answer(&pp, &setup.server, &q).unwrap();
        let got = pir.recover_vector(&pp, &mut cp, st, &ans).unwrap();
        assert_eq!(got, naive_xdb(&m, xs, 256), "{} case {k}", S::NAME);
        assert_eq!(got.len(), (lanes * w) as usize, "all omega columns");
    }
    // N4: invalid vectors are typed errors.
    let bad = [
        QueryVector::Dense(vec![0; rows as usize - 1]),
        QueryVector::Dense(vec![256; rows as usize]),
        QueryVector::Sparse(vec![(rows, 1)]),
        QueryVector::Sparse(vec![(3, 1), (3, 2)]),
        QueryVector::Sparse(vec![(3, 0)]),
        QueryVector::Unit(rows),
    ];
    for x in &bad {
        assert!(
            pir.query_vector(&pp, &mut cp, x, &mut rng(1)).is_err(),
            "{x:?}"
        );
    }
}

#[test]
fn query_vectors_match_naive_frodo() {
    linear(&FrodoPir::tiny());
}

#[test]
fn query_vectors_match_naive_simple() {
    linear(&SimplePir::tiny());
}

#[test]
fn aggregate_and_recover_sum_with_unequal_row_counts() {
    let lanes = 3u32;
    let (w, p) = (4u32, 256u16);
    for d in [2usize, 3, 4] {
        let pir = FrodoPir::tiny().with_shape(ShapePolicy::Lanes(lanes));
        let sizes = [10u64, 17, 23, 31];
        let dbs: Vec<CellArray> = (0..d)
            .map(|j| cells(8, sizes[j], w, j as u64 * 7))
            .collect();
        let parent = ctx(50);
        let (mut publics, mut clients, mut servers) = (Vec::new(), Vec::new(), Vec::new());
        for (j, db) in dbs.iter().enumerate() {
            let mut c = parent.child_indexed(
                keyword_pir_core::seed::labels::PART,
                u32::try_from(j).unwrap(),
            );
            let s = pir.setup(db.clone(), &mut c, &mut rng(0)).unwrap();
            publics.push(s.public);
            clients.push(s.client);
            servers.push(s.server);
        }
        assert_ne!(publics[0].matrix_seed(), publics[1].matrix_seed());
        let slot = 1u32;
        // The cell of every part in the same lane, different rows.
        let mut idx = Vec::new();
        let mut want = vec![0u32; w as usize];
        for (j, db) in dbs.iter().enumerate() {
            let row = u64::try_from(j).unwrap() % (sizes[j] / u64::from(lanes));
            let i = row * u64::from(lanes) + u64::from(slot);
            idx.push(i);
            for (acc, &c) in want.iter_mut().zip(db.cell(i).unwrap()) {
                *acc += u32::from(c);
            }
        }
        let want: Vec<u16> = want
            .into_iter()
            .map(|v| u16::try_from(v % u32::from(p)).unwrap())
            .collect();

        let pps: Vec<&LwePublic> = publics.iter().collect();
        let mut states = Vec::new();
        let mut partials = Vec::new();
        for j in 0..d {
            let (q, st) = pir
                .query(pps[j], &mut clients[j], idx[j], &mut rng(30 + j as u8))
                .unwrap();
            partials.push(pir.answer_partial(pps[j], &servers[j], &q).unwrap());
            states.push(st);
        }
        assert_eq!(pir.alignment(pps[0]).unwrap(), Alignment::SameSlot);
        assert_eq!(pir.merge_slot(pps[0], idx[0]).unwrap(), slot);
        let summed = pir.aggregate(&pps, partials).unwrap();
        assert!(summed.payload_len() as u64 <= pir.plan_for(pps[0]).unwrap().sizes.answer);
        let mut refs: Vec<&mut _> = clients.iter_mut().collect();
        let got = pir
            .recover_sum(&pps, &mut refs, states, &summed, slot)
            .unwrap();
        assert_eq!(got, want, "d = {d}");

        // The delta_hom bound uses the stacked rows: it equals plan_sum of the same shapes.
        let shapes: Vec<DbShape> = (0..d)
            .map(|j| DbShape {
                cells: sizes[j],
                width: w,
                space: space(8),
            })
            .collect();
        assert_eq!(
            pir.log2_correctness_sum(&pps).unwrap(),
            pir.plan_sum(&shapes).unwrap()
        );
        let alt = pir.log2_correctness_sum_alt(&pps).unwrap().unwrap();
        assert_eq!(alt.0, keyword_pir_core::BoundLabel::SubGaussian);
        // R4: the planned alt form (from the shapes) is the built one (from the Publics).
        assert_eq!(
            pir.plan_sum_alt(&shapes).unwrap(),
            Some(alt),
            "plan_sum_alt_equals_the_built_alt, d = {d}"
        );
    }
}

#[test]
fn misaligned_states_and_single_partial_identity() {
    let pir = FrodoPir::tiny().with_shape(ShapePolicy::Lanes(3));
    let mut s0 = pir
        .setup(cells(8, 12, 4, 1), &mut ctx(60), &mut rng(0))
        .unwrap();
    let mut s1 = pir
        .setup(cells(8, 12, 4, 2), &mut ctx(61), &mut rng(0))
        .unwrap();
    let (q0, st0) = pir
        .query(&s0.public, &mut s0.client, 0, &mut rng(1))
        .unwrap();
    let (q1, st1) = pir
        .query(&s1.public, &mut s1.client, 1, &mut rng(2))
        .unwrap();
    let a0 = pir.answer_partial(&s0.public, &s0.server, &q0).unwrap();
    let a1 = pir.answer_partial(&s1.public, &s1.server, &q1).unwrap();
    // aggregate([p]) == finalize(p), bytewise.
    let fin = pir.finalize(&s0.public, a0.clone()).unwrap();
    let agg = pir.aggregate(&[&s0.public], vec![a0.clone()]).unwrap();
    assert_eq!(fin.to_bytes(), agg.to_bytes());
    let sum = pir
        .aggregate(&[&s0.public, &s1.public], vec![a0, a1])
        .unwrap();
    let err = pir
        .recover_sum(
            &[&s0.public, &s1.public],
            &mut [&mut s0.client, &mut s1.client],
            vec![st0, st1],
            &sum,
            0,
        )
        .unwrap_err();
    assert!(
        matches!(err, Error::Misaligned { ref slots } if slots == &[0, 1]),
        "{err:?}"
    );
}

/// F-LWEB-10 / F-LWEA-10: a state of another instance, or `recover_sum` states out of order, is a typed
/// `Mismatch`, never a wrong value; a state's `Debug` does not print the queried lane (F-SEC-07).
#[test]
fn states_are_bound_to_their_instance() {
    let pir = FrodoPir::tiny().with_shape(ShapePolicy::Lanes(3));
    let mut a = pir
        .setup(cells(8, 12, 4, 1), &mut ctx(70), &mut rng(0))
        .unwrap();
    let mut b = pir
        .setup(cells(8, 12, 4, 2), &mut ctx(71), &mut rng(0))
        .unwrap();
    // Same slot (lane 1) in both instances, so only the instance binding can tell the states apart.
    let (qa, sta) = pir.query(&a.public, &mut a.client, 1, &mut rng(1)).unwrap();
    let (qb, stb) = pir.query(&b.public, &mut b.client, 4, &mut rng(2)).unwrap();
    let ans_a = pir.answer(&a.public, &a.server, &qa).unwrap();
    let ans_b = pir.answer_partial(&b.public, &b.server, &qb).unwrap();

    // The lane is not printed.
    assert!(!format!("{sta:?}").contains("lane"), "{sta:?}");

    // `recover` with the state of the other instance.
    let (_, foreign) = pir.query(&b.public, &mut b.client, 4, &mut rng(3)).unwrap();
    let e = err_of(pir.recover(&a.public, &mut a.client, foreign, &ans_a));
    assert_eq!(e.kind(), ErrorKind::Mismatch);
    // The right state still decodes.
    let got = pir.recover(&a.public, &mut a.client, sta, &ans_a).unwrap();
    assert_eq!(got, cells(8, 12, 4, 1).cell(1).unwrap());

    // `recover_sum` with the states swapped.
    let (qa, sta) = pir.query(&a.public, &mut a.client, 1, &mut rng(4)).unwrap();
    let ans_a = pir.answer_partial(&a.public, &a.server, &qa).unwrap();
    let sum = pir
        .aggregate(&[&a.public, &b.public], vec![ans_a, ans_b])
        .unwrap();
    let pps = [&a.public, &b.public];
    let mut cps = [&mut a.client, &mut b.client];
    let e = err_of(pir.recover_sum(&pps, &mut cps, vec![stb, sta], &sum, 1));
    assert_eq!(e.kind(), ErrorKind::Mismatch);
}

/// F-LWEB-06: the warm path round trip through the `LwePir` wrappers (nothing outside this crate calls
/// them): `prepare`, `query_prepared(index)` (index to `(row, lane)` through `locate`), `answer`,
/// `recover_prepared` (the lane slice) equal the stored cell, on a `Lanes(4)` shape with lanes above 0,
/// the padding, and an out-of-range index that is a typed error.
#[test]
fn warm_path_round_trips_on_every_lane() {
    fn check<S: LweScheme>(base: LwePir<S>) {
        let pir = base.with_shape(ShapePolicy::Lanes(4));
        let (n_cells, w) = (13u64, 3u32); // rho = 4 rows of 4 lanes: 3 padding cells
        let db = cells(8, n_cells, w, 9);
        let mut s = pir.setup(db.clone(), &mut ctx(31), &mut rng(31)).unwrap();
        let bound = pir.plan_for(&s.public).unwrap().arrangement.cells();
        assert_eq!(bound, 16);
        for i in 0..bound {
            let prep = pir
                .prepare(&s.public, &mut s.client, &mut rng(i as u8 + 50))
                .unwrap();
            let (q, st) = pir.query_prepared(&s.public, prep, i).unwrap();
            let ans = pir.answer(&s.public, &s.server, &q).unwrap();
            let got = pir.recover_prepared(&s.public, &st, &ans).unwrap();
            let want = db
                .cell(i)
                .map_or_else(|| vec![0u16; w as usize], <[u16]>::to_vec);
            assert_eq!(got, want, "{} index {i} (lane {})", S::NAME, i % 4);
        }
        let prep = pir.prepare(&s.public, &mut s.client, &mut rng(99)).unwrap();
        let e = err_of(pir.query_prepared(&s.public, prep, bound));
        assert_eq!(e.kind(), ErrorKind::IndexOutOfRange);
        // The cold path of the same index agrees with the warm one.
        let (q, st) = pir.query(&s.public, &mut s.client, 6, &mut rng(7)).unwrap();
        let ans = pir.answer(&s.public, &s.server, &q).unwrap();
        assert_eq!(
            pir.recover(&s.public, &mut s.client, st, &ans).unwrap(),
            db.cell(6).unwrap()
        );
    }
    check(FrodoPir::tiny());
    check(SimplePir::tiny());
}

/// The warm path is bound too: a `LwePrepared` made for one instance is refused by another.
#[test]
fn prepared_queries_are_bound_to_their_instance() {
    let pir = FrodoPir::tiny();
    let mut a = pir
        .setup(cells(8, 8, 2, 1), &mut ctx(72), &mut rng(0))
        .unwrap();
    let b = pir
        .setup(cells(8, 8, 2, 2), &mut ctx(73), &mut rng(0))
        .unwrap();
    let prep = pir.prepare(&a.public, &mut a.client, &mut rng(1)).unwrap();
    let e = err_of(pir.query_prepared(&b.public, prep, 0));
    assert_eq!(e.kind(), ErrorKind::Mismatch);
    // A prepared state of `a` is refused by `recover_prepared` against `b`.
    let prep = pir.prepare(&a.public, &mut a.client, &mut rng(2)).unwrap();
    let (q, st) = pir.query_prepared(&a.public, prep, 3).unwrap();
    let ans = pir.answer(&a.public, &a.server, &q).unwrap();
    let e = err_of(pir.recover_prepared(&b.public, &st, &ans));
    assert_eq!(e.kind(), ErrorKind::Mismatch);
}

/// F-SEC-08 / F-LWEA-08: the client's ceiling for `A` is the caller's: a tampered `rows` is refused before
/// any allocation under tight limits, and a larger ceiling admits what the default refuses.
#[test]
fn client_limits_bound_the_expansion_of_a() {
    let pir = FrodoPir::tiny();
    let s = pir
        .setup(cells(8, 8, 2, 1), &mut ctx(80), &mut rng(0))
        .unwrap();
    // A server header with a huge `rows` (hint and seed untouched): 2^30 * 64 words = 2^36.
    let mut tampered = s.public.clone();
    tampered.rows = 1 << 30;
    let tight = keyword_pir_core::Limits {
        max_buffer_words: 1 << 12,
    };
    let mut c = pir.client_init_with_limits(&tampered, tight).unwrap();
    let e = err_of(pir.query(&tampered, &mut c, 0, &mut rng(1)));
    assert_eq!(e.kind(), ErrorKind::TooLarge);
    // The default is unchanged: 2^36 words is refused there too.
    let mut c = pir.client_init(&tampered).unwrap();
    let e = err_of(pir.query(&tampered, &mut c, 0, &mut rng(1)));
    assert_eq!(e.kind(), ErrorKind::TooLarge);
    // A ceiling below the honest `rho * n` refuses, one at it admits.
    let rn = u64::from(s.public.rows()) * u64::from(s.public.lwe_dim());
    let mut low = pir
        .client_init_with_limits(
            &s.public,
            keyword_pir_core::Limits {
                max_buffer_words: rn - 1,
            },
        )
        .unwrap();
    let e = err_of(pir.query(&s.public, &mut low, 0, &mut rng(2)));
    assert_eq!(e.kind(), ErrorKind::TooLarge);
    let mut exact = pir
        .client_init_with_limits(
            &s.public,
            keyword_pir_core::Limits {
                max_buffer_words: rn,
            },
        )
        .unwrap();
    assert!(pir.query(&s.public, &mut exact, 0, &mut rng(2)).is_ok());
}

/// F-LWEA-09: the wire ids 1 and 2 belong to `Frodo` and `Simple`; a scheme of another type that
/// claims one (or just the name `"frodo"`) neither poses as FrodoPIR nor gets its security claim.
#[test]
fn reserved_wire_ids_belong_to_the_shipped_flavors() {
    use crate::scheme::ErrorDist;

    macro_rules! scheme {
        ($name:ident, $id:expr) => {
            #[derive(Clone, Copy, Debug, Default)]
            struct $name;
            impl LweScheme for $name {
                const NAME: &'static str = "frodo";
                const DEFAULT_LWE_DIM: u32 = Frodo::DEFAULT_LWE_DIM;
                const DEFAULT_CENTERING: crate::Centering = Frodo::DEFAULT_CENTERING;
                const ERROR: ErrorDist = ErrorDist::Ternary;
                const WIRE_ID: u8 = $id;
                fn sample_secret<R: rand_core::CryptoRng + ?Sized>(r: &mut R, o: &mut [u32]) {
                    Frodo::sample_secret(r, o);
                }
                fn sample_error<R: rand_core::CryptoRng + ?Sized>(r: &mut R, o: &mut [u32]) {
                    Frodo::sample_error(r, o);
                }
            }
        };
    }
    scheme!(PosesAsFrodo, 1);
    scheme!(PosesAsSimple, 2);
    scheme!(OwnId, 0x80);

    let sp = space(8);
    for (what, kind) in [
        ("posing as frodo", {
            let pir = LwePir::<PosesAsFrodo>::new(sp).unwrap().with_lwe_dim(64);
            let setup = pir.setup(cells(8, 4, 1, 1), &mut ctx(1), &mut rng(1));
            err_of(setup).kind()
        }),
        ("posing as simple", {
            let pir = LwePir::<PosesAsSimple>::new(sp).unwrap().with_lwe_dim(64);
            let setup = pir.setup(cells(8, 4, 1, 1), &mut ctx(1), &mut rng(1));
            err_of(setup).kind()
        }),
    ] {
        assert_eq!(kind, ErrorKind::Unsupported, "{what}");
    }
    // A scheme with its own id works in process but has no security claim, even at the default n.
    let own = LwePir::<OwnId>::new(sp).unwrap();
    assert!(own.info().security.is_none());
    let tiny = own.with_lwe_dim(64);
    let s = tiny
        .setup(cells(8, 4, 1, 1), &mut ctx(2), &mut rng(2))
        .unwrap();
    assert_eq!(s.public.flavor, 0x80);
    // The shipped flavors keep theirs.
    assert!(FrodoPir::new(sp).unwrap().info().security.is_some());
    assert_eq!(
        FrodoPir::tiny()
            .setup(cells(8, 4, 1, 1), &mut ctx(3), &mut rng(3))
            .unwrap()
            .public
            .flavor,
        1
    );
}

#[test]
fn aggregate_rejects_disagreeing_or_malformed_input() {
    let pir = FrodoPir::tiny().with_shape(ShapePolicy::Lanes(3));
    let a = pir
        .setup(cells(8, 12, 4, 1), &mut ctx(60), &mut rng(0))
        .unwrap();
    let narrow = pir
        .setup(cells(8, 12, 5, 1), &mut ctx(61), &mut rng(0))
        .unwrap();
    let mut ca = pir.client_init(&a.public).unwrap();
    let (q, _) = pir.query(&a.public, &mut ca, 0, &mut rng(1)).unwrap();
    let p = pir.answer_partial(&a.public, &a.server, &q).unwrap();
    assert!(pir.aggregate(&[], vec![]).is_err());
    assert!(
        pir.aggregate(&[&a.public, &narrow.public], vec![p.clone(), p.clone()])
            .is_err()
    );
    assert!(
        pir.aggregate(&[&a.public, &a.public], vec![p.clone()])
            .is_err()
    );
    // a partial of the wrong length
    let short = crate::LweAnswer::from_bytes(&[1, 0, 0, 0, 0, 0, 0, 0]).unwrap();
    assert!(pir.finalize(&a.public, short).is_err());
}

#[test]
fn payload_sizes_equal_the_plan_and_the_wire() {
    {
        let (pir_n, pir_s) = (
            FrodoPir::tiny().with_shape(ShapePolicy::Lanes(4)),
            SimplePir::tiny(),
        );
        let db = cells(8, 61, 6, 4);
        let shape = DbShape {
            cells: 61,
            width: 6,
            space: space(8),
        };
        let plan = pir_n.plan(&shape).unwrap();
        let mut s = pir_n.setup(db.clone(), &mut ctx(5), &mut rng(0)).unwrap();
        assert_eq!(plan, pir_n.plan_for(&s.public).unwrap(), "I4");
        let (q, st) = pir_n
            .query(&s.public, &mut s.client, 17, &mut rng(1))
            .unwrap();
        let ans = pir_n.answer(&s.public, &s.server, &q).unwrap();
        assert_eq!(s.public.payload_len() as u64, plan.sizes.public);
        assert_eq!(s.public.encoded_len(), s.public.to_bytes().len());
        assert_eq!(s.public.encoded_len(), s.public.payload_len() + 4);
        assert_eq!(q.payload_len() as u64, plan.sizes.query);
        assert_eq!(q.encoded_len(), q.to_bytes().len());
        assert_eq!(ans.payload_len() as u64, plan.sizes.answer);
        assert_eq!(plan.sizes.answer, plan.sizes.partial);
        assert_eq!(plan.sizes.hint + 52, plan.sizes.public);
        let rho = u64::from(plan.arrangement.rows);
        let omega = plan.arrangement.omega();
        assert_eq!(plan.sizes.query, 4 * rho);
        assert_eq!(plan.sizes.server_resident, 4 * rho * omega);
        assert_eq!(plan.sizes.client_resident, 4 * rho * 64 + plan.sizes.hint);
        assert_eq!(plan.work.macs, rho * omega);
        assert_eq!(
            plan.work.cells_processed,
            rho * u64::from(plan.arrangement.lanes)
        );
        pir_n.recover(&s.public, &mut s.client, st, &ans).unwrap();
        // The same identities for the Gaussian flavor on the square shape.
        let shape = DbShape {
            cells: 200,
            width: 3,
            space: space(8),
        };
        let plan = pir_s.plan(&shape).unwrap();
        let s = pir_s
            .setup(cells(8, 200, 3, 1), &mut ctx(6), &mut rng(0))
            .unwrap();
        assert_eq!(plan, pir_s.plan_for(&s.public).unwrap(), "I4");
        assert_eq!(s.public.payload_len() as u64, plan.sizes.public);
    }
}

#[test]
fn wire_round_trips_and_hardening() {
    let pir = SimplePir::tiny().with_shape(ShapePolicy::Lanes(2));
    let mut s = pir
        .setup(cells(8, 9, 3, 1), &mut ctx(8), &mut rng(0))
        .unwrap();
    let (q, _) = pir.query(&s.public, &mut s.client, 3, &mut rng(1)).unwrap();
    let ans = pir.answer(&s.public, &s.server, &q).unwrap();

    let pb = s.public.to_bytes();
    assert_eq!(LwePublic::from_bytes(&pb).unwrap(), s.public);
    assert_eq!(crate::LweQuery::from_bytes(&q.to_bytes()).unwrap(), q);
    assert_eq!(crate::LweAnswer::from_bytes(&ans.to_bytes()).unwrap(), ans);

    // Every truncation and a trailing byte are typed Wire errors.
    for cut in 0..pb.len() {
        let e = LwePublic::from_bytes(&pb[..cut]).unwrap_err();
        assert_eq!(e.kind(), ErrorKind::Wire, "cut {cut}");
    }
    let mut extended = pb.clone();
    extended.push(0);
    assert_eq!(
        LwePublic::from_bytes(&extended).unwrap_err().kind(),
        ErrorKind::Wire
    );
    for cut in 0..q.to_bytes().len() {
        assert!(crate::LweQuery::from_bytes(&q.to_bytes()[..cut]).is_err());
    }
    for cut in 0..ans.to_bytes().len() {
        assert!(crate::LweAnswer::from_bytes(&ans.to_bytes()[..cut]).is_err());
    }

    // Named header corruptions.
    let corrupt = |at: usize, v: u8| {
        let mut b = pb.clone();
        b[at] = v;
        LwePublic::from_bytes(&b)
    };
    assert!(corrupt(0, 0).is_err(), "flavor 0");
    assert!(corrupt(0, 3).is_err(), "flavor 3");
    assert!(corrupt(1, 0).is_err(), "kappa 0");
    assert!(corrupt(1, 17).is_err(), "kappa 17");
    assert!(corrupt(2, 2).is_err(), "centering 2");
    assert!(corrupt(3, 1).is_err(), "pad");
    // n = 0 and n above the ceiling; a hint count that lies; lanes * width overflow.
    let with_u32 = |at: usize, v: u32| {
        let mut b = pb.clone();
        b[at..at + 4].copy_from_slice(&v.to_le_bytes());
        LwePublic::from_bytes(&b)
    };
    assert!(with_u32(4, 0).is_err());
    assert!(with_u32(8, 0).is_err(), "rows 0");
    assert!(with_u32(12, 0).is_err(), "lanes 0");
    assert!(with_u32(16, 0).is_err(), "width 0");
    assert!(with_u32(4, 8193).is_err());
    assert!(with_u32(4, u32::MAX).is_err(), "n 2^32-1");
    // `rows` has no ceiling on the wire: a huge value parses and the client's `Limits` refuse it
    // before allocating (`client_limits_bound_the_expansion_of_a`).
    assert!(with_u32(8, u32::MAX).is_ok());
    assert!(with_u32(12, u32::MAX).is_err());
    assert!(with_u32(16, u32::MAX).is_err());
    assert!(
        with_u32(52, u32::MAX).is_err(),
        "declared 2^32-1 hint words, no allocation"
    );
    assert!(with_u32(52, 1).is_err());

    // Bit flips anywhere never panic, and any success is canonical.
    for byte in 0..pb.len().min(120) {
        for bit in 0..8 {
            let mut b = pb.clone();
            b[byte] ^= 1 << bit;
            if let Ok(pp) = LwePublic::from_bytes(&b) {
                assert_eq!(pp.to_bytes(), b);
            }
        }
    }
}

#[test]
fn engine_is_checked_at_the_boundaries() {
    let pir = FrodoPir::tiny();
    let simple = SimplePir::tiny();
    let s = pir
        .setup(cells(8, 10, 3, 1), &mut ctx(9), &mut rng(0))
        .unwrap();
    // A public of another flavor is refused everywhere.
    assert_eq!(
        simple.plan_for(&s.public).unwrap_err().kind(),
        ErrorKind::Mismatch
    );
    assert_eq!(
        simple.client_init(&s.public).unwrap_err().kind(),
        ErrorKind::Mismatch
    );
    // Another plaintext space is refused at plan and setup.
    let wrong = DbShape {
        cells: 10,
        width: 3,
        space: space(9),
    };
    assert_eq!(pir.plan(&wrong).unwrap_err().kind(), ErrorKind::Mismatch);
    assert_eq!(
        err_of(pir.setup(cells(9, 10, 3, 1), &mut ctx(9), &mut rng(0))).kind(),
        ErrorKind::Mismatch
    );
    // A database of another instance is refused by answer.
    let other = pir
        .setup(cells(8, 12, 3, 1), &mut ctx(9), &mut rng(0))
        .unwrap();
    let mut c = pir.client_init(&s.public).unwrap();
    let (q, _) = pir.query(&s.public, &mut c, 0, &mut rng(2)).unwrap();
    assert_eq!(
        pir.answer(&s.public, &other.server, &q).unwrap_err().kind(),
        ErrorKind::Mismatch
    );
    // A query of the wrong length is a ShapeMismatch.
    let (q2, _) = pir
        .query(
            &other.public,
            &mut pir.client_init(&other.public).unwrap(),
            0,
            &mut rng(3),
        )
        .unwrap();
    assert_eq!(
        pir.answer(&s.public, &s.server, &q2).unwrap_err().kind(),
        ErrorKind::ShapeMismatch
    );
    // The Debug forms never print secrets or buffers.
    let (_, st) = pir.query(&s.public, &mut c, 0, &mut rng(2)).unwrap();
    assert!(format!("{st:?}").len() < 80);
    assert!(format!("{:?}", s.public).len() < 160);
}

#[test]
fn shape_policy_resolve() {
    let r = |p: ShapePolicy, n: u64, w: u32| p.resolve(n, w);
    assert_eq!(r(ShapePolicy::OnePerRow, 10, 3).unwrap(), (10, 1));
    assert_eq!(r(ShapePolicy::Lanes(4), 10, 3).unwrap(), (3, 4));
    assert_eq!(
        r(ShapePolicy::Fixed { rows: 3, lanes: 4 }, 10, 3).unwrap(),
        (3, 4)
    );
    assert!(r(ShapePolicy::Fixed { rows: 3, lanes: 3 }, 10, 3).is_err());
    assert!(r(ShapePolicy::Lanes(0), 10, 3).is_err());
    assert!(r(ShapePolicy::OnePerRow, 0, 3).is_err());
    assert!(r(ShapePolicy::OnePerRow, 10, 0).is_err());
    // N = 1.01e6, l = 1024 B (w = 918): L = 33, rho = 30 607, omega = 30 294.
    assert_eq!(
        r(ShapePolicy::Square, 1_010_000, 918).unwrap(),
        (30_607, 33)
    );
    assert_eq!(33 * 918, 30_294);
    // w = 235: L = 66, rho = 15 304, omega = 15 510 (LanePIR's S-256 omega).
    assert_eq!(
        r(ShapePolicy::Square, 1_010_000, 235).unwrap(),
        (15_304, 66)
    );
    assert_eq!(66 * 235, 15_510);
    // rho and omega must fit u32.
    assert_eq!(
        r(ShapePolicy::OnePerRow, 1 << 33, 1).unwrap_err().kind(),
        ErrorKind::TooLarge
    );
    assert_eq!(
        r(ShapePolicy::Lanes(u32::MAX), 100, u32::MAX)
            .unwrap_err()
            .kind(),
        ErrorKind::TooLarge
    );
}

#[test]
fn flavors_defaults_info_and_alignment() {
    let f = FrodoPir::new(space(9)).unwrap();
    let s = SimplePir::new(space(9)).unwrap();
    assert_eq!(f.config().lwe_dim, 1566);
    assert_eq!(s.config().lwe_dim, 1275);
    assert_eq!(f.config().shape, ShapePolicy::OnePerRow);
    assert_eq!(s.config().shape, ShapePolicy::Square);
    // D116: both flavors store centered cells by default.
    assert_eq!(f.config().centering, crate::Centering::Centered);
    assert_eq!(s.config().centering, crate::Centering::Centered);
    let (fi, si) = (f.info(), s.info());
    assert_eq!((fi.id, si.id), ("frodo", "simple"));
    assert!(fi.caps.contains(keyword_pir_core::Caps::ADDITIVE));
    assert!(fi.caps.contains(keyword_pir_core::Caps::LINEAR_ANSWER));
    assert!(!fi.caps.contains(keyword_pir_core::Caps::SAME_SLOT_MERGE));
    assert!(si.caps.contains(keyword_pir_core::Caps::SAME_SLOT_MERGE));
    assert_eq!(fi.profile, Profile::Reference);
    // D82(7), D105: a claim only for the default `n` and centering (centered for Frodo since D116).
    for info in [&fi, &si] {
        let claim = info
            .security
            .as_ref()
            .expect("default parameters carry a claim");
        assert_eq!(claim.bits, 128.0);
        assert!(claim.assumption.contains("core-SVP"));
    }
    assert!(f.clone().with_lwe_dim(64).info().security.is_none());
    assert!(
        f.clone()
            .with_centering(crate::Centering::Canonical)
            .info()
            .security
            .is_none()
    );
    assert!(
        s.clone()
            .with_centering(crate::Centering::Canonical)
            .info()
            .security
            .is_none()
    );
    assert_eq!(f.alignment_hint(), AlignmentHint::OneRecordPerAnswer);
    assert_eq!(s.alignment_hint(), AlignmentHint::MayPack);
    let l1 = f.clone().with_shape(ShapePolicy::Lanes(1));
    assert_eq!(l1.alignment_hint(), AlignmentHint::OneRecordPerAnswer);
    let l4 = f.clone().with_shape(ShapePolicy::Lanes(4));
    assert_eq!(l4.alignment_hint(), AlignmentHint::MayPack);
    assert!(!f.requires_equal_parts());
    // An invalid dimension is a typed configuration error at the first use.
    let bad = f.clone().with_lwe_dim(0);
    let shape = DbShape {
        cells: 10,
        width: 3,
        space: space(9),
    };
    assert_eq!(
        bad.plan(&shape).unwrap_err().kind(),
        ErrorKind::InvalidParams
    );
    // ... or at once, through `validate` (the builder itself stays infallible).
    assert_eq!(bad.validate().unwrap_err().kind(), ErrorKind::InvalidParams);
    assert_eq!(
        f.clone()
            .with_lwe_dim(u32::MAX)
            .validate()
            .unwrap_err()
            .kind(),
        ErrorKind::InvalidParams
    );
    f.validate().unwrap();
    // The fast kernel is gated by the cargo feature.
    let fast = f.clone().with_kernel(KernelProfile::Fast);
    assert_eq!(fast.is_ok(), cfg!(feature = "fast-kernel"));
    if !cfg!(feature = "fast-kernel") {
        assert_eq!(fast.unwrap_err().kind(), ErrorKind::Unsupported);
    }
}

/// FrodoPIR's default path stores centered cells (D116) and still decodes: `FrodoPir::new` at
/// `n = 1566`, `kappa = 9`; hint, query, answer and recover return every probed row, while the
/// server's cells hold negative representatives and the hint differs from the canonical one.
#[test]
fn frodo_default_stores_centered_cells_and_round_trips() {
    let pir = FrodoPir::new(space(9)).unwrap();
    let (n_cells, w) = (300u64, 6u32);
    let db = cells(9, n_cells, w, 11);
    let s = pir.setup(db.clone(), &mut ctx(21), &mut rng(21)).unwrap();
    assert_eq!(s.public.centering, crate::Centering::Centered);
    assert_eq!(s.public.lwe_dim(), 1566);
    // Reachability: a cell >= p/2 exists and is stored as a negative two's-complement word.
    assert!(s.server.0.lifted_cells().iter().any(|&c| c >= 1u32 << 31));
    let canonical = pir.clone().with_centering(crate::Centering::Canonical);
    let c = canonical
        .setup(db.clone(), &mut ctx(21), &mut rng(21))
        .unwrap();
    assert_eq!(c.public.matrix_seed(), s.public.matrix_seed());
    assert_ne!(c.public.hint(), s.public.hint());
    let (pp, mut cp, sdb) = (s.public, s.client, s.server);
    for (k, i) in [0, 1, n_cells / 2, n_cells - 1].into_iter().enumerate() {
        let (q, st) = pir.query(&pp, &mut cp, i, &mut rng(k as u8 + 40)).unwrap();
        let ans = pir.answer(&pp, &sdb, &q).unwrap();
        let got = pir.recover(&pp, &mut cp, st, &ans).unwrap();
        assert_eq!(got, db.cell(i).unwrap(), "row {i}");
    }
}

/// F-QUAL-E19: concurrent serving outside the timed contract. `answer(&self, ..)` reads the server
/// state and writes nothing shared, and `LwePir` and `LweDb` are `Sync`, so any number of threads may
/// answer against one `LweDb`; each thread gets the answers the serial run gave (the timed runs
/// stay single-threaded). Checked for the reference kernel and, with the feature, the fast one.
#[test]
fn threads_answering_one_server_state_get_the_serial_answers() {
    fn assert_sync<T: Sync>() {}
    assert_sync::<LwePir<Frodo>>();
    assert_sync::<LwePir<Simple>>();
    assert_sync::<crate::LweDb>();
    assert_sync::<LwePublic>();

    fn check<S: LweScheme>(pir: &LwePir<S>) {
        let db = cells(8, 60, 4, 21);
        let mut s = pir.setup(db, &mut ctx(41), &mut rng(41)).unwrap();
        let queries: Vec<_> = (0..24u64)
            .map(|i| {
                pir.query(&s.public, &mut s.client, i, &mut rng(i as u8))
                    .unwrap()
                    .0
            })
            .collect();
        let serial: Vec<_> = queries
            .iter()
            .map(|q| pir.answer(&s.public, &s.server, q).unwrap())
            .collect();
        std::thread::scope(|scope| {
            let workers: Vec<_> = (0..8usize)
                .map(|t| {
                    let (pir, pp, server, queries) = (&pir, &s.public, &s.server, &queries);
                    scope.spawn(move || {
                        // Each worker walks the queries from its own offset.
                        (0..queries.len())
                            .map(|k| {
                                let i = (k + 3 * t) % queries.len();
                                (i, pir.answer(pp, server, &queries[i]).unwrap())
                            })
                            .collect::<Vec<_>>()
                    })
                })
                .collect();
            for w in workers {
                for (i, ans) in w.join().unwrap() {
                    assert_eq!(ans, serial[i], "{} query {i}", S::NAME);
                }
            }
        });
    }
    check(&FrodoPir::tiny());
    check(&SimplePir::tiny());
    #[cfg(feature = "fast-kernel")]
    check(&FrodoPir::tiny().with_kernel(KernelProfile::Fast).unwrap());
}

/// SHA-256 (hex) of a byte string.
fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    use std::fmt::Write;
    Sha256::digest(bytes)
        .iter()
        .fold(String::new(), |mut acc, b| {
            let _ = write!(acc, "{b:02x}");
            acc
        })
}

/// F-LWEB-03: a known-answer test of the production pipeline (`ctx.seed().derive("lwe/matrix")`,
/// reshape, lift, expand, hint, wire encoding) at the shipped defaults: the digest of the encoded
/// `Public` pins the matrix seed derivation, the lift (centering included) and the hint. The values
/// are what the code produced when the test was written (they pin current behaviour; they are
/// not an independent recomputation), on a fixed 2048 x 8 `CellArray` at `kappa = 9`, `Lanes(8)`.
#[test]
fn setup_known_answer_at_the_shipped_defaults() {
    fn digest_of<S: LweScheme>(pir: LwePir<S>) -> String {
        let db = cells(9, 2048, 8, 5);
        let s = pir
            .with_shape(ShapePolicy::Lanes(8))
            .setup(db, &mut ctx(7), &mut rng(7))
            .unwrap();
        assert_eq!((s.public.rows(), s.public.lanes()), (256, 8));
        sha256_hex(&s.public.to_bytes())
    }
    let frodo = digest_of(FrodoPir::new(space(9)).unwrap());
    let simple = digest_of(SimplePir::new(space(9)).unwrap());
    assert_eq!(
        frodo, "33c012726d04bc13d73a786123742ab58aa9ab6efa0811395fc1571f126e3d14",
        "FrodoPIR (centered cells) Public digest"
    );
    assert_eq!(
        simple, "bb71b629ecdef9653dc9b55a7be5bdb0f052bd0883733b6a9bdf6ecd3e4775cf",
        "SimplePIR (centered cells) Public digest"
    );
    // The representation is part of the pinned bytes: canonical Frodo cells give another Public.
    let canonical = digest_of(
        FrodoPir::new(space(9))
            .unwrap()
            .with_centering(crate::Centering::Canonical),
    );
    assert_ne!(canonical, frodo);
}

#[cfg(feature = "fast-kernel")]
#[test]
fn fast_profile_is_bit_equal_to_reference() {
    let reference = FrodoPir::tiny().with_shape(ShapePolicy::Lanes(4));
    let fast = reference.clone().with_kernel(KernelProfile::Fast).unwrap();
    assert_eq!(fast.info().profile, Profile::Fast);
    let db = cells(8, 301, 7, 2);
    let mut s = reference.setup(db, &mut ctx(12), &mut rng(0)).unwrap();
    let (q, st) = reference
        .query(&s.public, &mut s.client, 100, &mut rng(1))
        .unwrap();
    let a_ref = reference.answer(&s.public, &s.server, &q).unwrap();
    let a_fast = fast.answer(&s.public, &s.server, &q).unwrap();
    assert_eq!(a_ref, a_fast);
    assert_eq!(
        fast.recover(&s.public, &mut s.client, st, &a_fast)
            .unwrap()
            .len(),
        7
    );
}

// ---- the analytic bound tables (no allocation) ----

fn paper_delta(pir: &impl IndexPir, cells: u64, w: u32, kappa: u32) -> (f64, f64) {
    let plan = pir
        .plan(&DbShape {
            cells,
            width: w,
            space: space(kappa),
        })
        .unwrap();
    (
        plan.bounds.paper.delta.log2(),
        plan.bounds.alt.unwrap().delta.log2(),
    )
}

#[test]
fn tall_table_through_plan() {
    // N = 1.13e6 rows at kappa = 9: the default (centered cells, D116) and canonical cells, both Bernstein (D117).
    let pir = FrodoPir::new(space(9)).unwrap();
    let canonical = pir.clone().with_centering(crate::Centering::Canonical);
    let n = 1_130_000;
    for (w, bernstein, sub, canonical_bernstein, canonical_sub) in [
        (235, -246.31, -248.16, -55.15, -55.38),
        (232, -246.33, -248.18, -55.17, -55.40),
        (918, -244.35, -246.20, -53.19, -53.42),
        (914, -244.35, -246.20, -53.19, -53.42),
    ] {
        let (h, s) = paper_delta(&pir, n, w, 9);
        assert!((h - bernstein).abs() < 0.05, "w={w}: {h}");
        assert!((s - sub).abs() < 0.05, "w={w}: {s}");
        let (h, s) = paper_delta(&canonical, n, w, 9);
        assert!(
            (h - canonical_bernstein).abs() < 0.05,
            "canonical w={w}: {h}"
        );
        assert!((s - canonical_sub).abs() < 0.05, "canonical w={w}: {s}");
    }
    let plan = pir
        .plan(&DbShape {
            cells: n,
            width: 918,
            space: space(9),
        })
        .unwrap();
    assert_eq!(plan.bounds.paper.label, "bernstein");
    assert_eq!(plan.bounds.alt.unwrap().label, "subgaussian");
    assert_eq!(u64::from(plan.arrangement.rows), n);
}

/// The paper's tall row (`chalamet-f@1024`: `rho = N = 1 130 496`, `w = 914`, `kappa = 9`) on the
/// default path: centered cells (D116) put the Bernstein form (D117) at -244.24 and the sub-Gaussian
/// form at -246.09, against -53.16 and -53.40 for canonical cells (paper note N2).
#[test]
fn paper_tall_row_default_frodo_bound() {
    let shape = DbShape {
        cells: 1_130_496,
        width: 914,
        space: space(9),
    };
    let pir = FrodoPir::new(space(9)).unwrap();
    assert_eq!(pir.config().centering, crate::Centering::Centered);
    let plan = pir.plan(&shape).unwrap();
    assert_eq!(plan.arrangement.rows, 1_130_496);
    assert_eq!(plan.bounds.paper.label, "bernstein");
    let (h, s) = paper_delta(&pir, shape.cells, shape.width, 9);
    assert!((h + 244.24).abs() < 0.01, "centered Bernstein {h}");
    assert!((s + 246.09).abs() < 0.01, "centered sub-Gaussian {s}");
    let canonical = pir.with_centering(crate::Centering::Canonical);
    let (h, s) = paper_delta(&canonical, shape.cells, shape.width, 9);
    assert!((h + 53.16).abs() < 0.01, "canonical Bernstein {h}");
    assert!((s + 53.40).abs() < 0.01, "canonical sub-Gaussian {s}");
}

#[test]
fn merged_and_lanepir_f_through_plan() {
    // Sigma_hom on the tall shape at kappa = 8, w = 1032: -3985.7 centered (-1002.4 canonical,
    // Bernstein), also as four parts summing to N.
    let pir = FrodoPir::new(space(8)).unwrap();
    let whole = pir
        .plan_sum(&[DbShape {
            cells: 1_130_000,
            width: 1032,
            space: space(8),
        }])
        .unwrap();
    assert!((whole.log2() + 3985.7).abs() < 0.05, "{whole:?}");
    let canonical = pir
        .clone()
        .with_centering(crate::Centering::Canonical)
        .plan_sum(&[DbShape {
            cells: 1_130_000,
            width: 1032,
            space: space(8),
        }])
        .unwrap();
    assert!((canonical.log2() + 1002.4).abs() < 0.05, "{canonical:?}");
    let parts: Vec<DbShape> = (0..4)
        .map(|_| DbShape {
            cells: 282_500,
            width: 1032,
            space: space(8),
        })
        .collect();
    assert_eq!(pir.plan_sum(&parts).unwrap(), whole);
    // LanePIR-F: kappa = 9, rho = 255 000, L = 4: delta_lin over omega = 3672, delta over w = 918;
    // Bernstein: -1090.74 / -1092.74 centered, -267.41 / -269.41 canonical (LanePIR's Hoeffding
    // read -176.996 / -178.996, pinned in `bounds.rs`).
    let f = FrodoPir::new(space(9))
        .unwrap()
        .with_shape(ShapePolicy::Lanes(4));
    let lanepir_f = DbShape {
        cells: 1_020_000,
        width: 918,
        space: space(9),
    };
    let plan = f.plan(&lanepir_f).unwrap();
    assert_eq!(plan.arrangement.rows, 255_000);
    assert!((plan.bounds.paper.delta_lin.log2() + 1090.74).abs() < 0.01);
    assert!((plan.bounds.paper.delta.log2() + 1092.74).abs() < 0.01);
    let plan = f
        .with_centering(crate::Centering::Canonical)
        .plan(&lanepir_f)
        .unwrap();
    assert!((plan.bounds.paper.delta_lin.log2() + 267.41).abs() < 0.01);
    assert!((plan.bounds.paper.delta.log2() + 269.41).abs() < 0.01);
    // The Gaussian flavor has no second form.
    let s = SimplePir::new(space(9)).unwrap();
    let plan = s
        .plan(&DbShape {
            cells: 1_010_000,
            width: 918,
            space: space(9),
        })
        .unwrap();
    assert_eq!(plan.bounds.paper.label, "gaussian");
    assert!(plan.bounds.alt.is_none());
    assert_eq!(
        (plan.arrangement.rows, plan.arrangement.lanes),
        (30_607, 33)
    );
    assert_eq!(plan.sizes.answer, 4 * 30_294);
    assert_eq!(plan.sizes.query, 4 * 30_607);
}

#[test]
fn max_kappa_through_the_pir() {
    // 256 B records at f = 64: w = ceil((64 + 2048) / kappa).
    let pir = SimplePir::new(space(9)).unwrap();
    let got = pir.max_kappa(keyword_pir_core::Log2Prob::new(-41.0).unwrap(), |sp| {
        let w = (64 + 2048u32).div_ceil(sp.kappa());
        let cells = 1_010_000u64;
        let (rows, lanes) = ShapePolicy::Square.resolve(cells, w).ok()?;
        Some(keyword_pir_core::MatrixShape {
            rows,
            lanes,
            width: w,
            space: sp,
        })
    });
    // The exact value, so a `max_kappa` that returned the ceiling (16) cannot pass: SimplePIR's
    // Gaussian tail meets 2^-41 at kappa = 9 and misses it at 10 (app_pq.rs pins the same at S-256).
    assert_eq!(got.map(PlainSpace::kappa), Some(9), "{got:?}");
    let _ = (Frodo::NAME, Simple::NAME);
}

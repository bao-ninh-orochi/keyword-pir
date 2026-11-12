//! A rejected query vector leaves everything untouched: the caller's RNG has not advanced and
//! (for the warm path) `b0` carries no partial write (`LweError`'s "validates before mutating"
//! contract; F-LWEB-07). The engine's own length guards, which sit behind the checks of `lwe.rs`
//! and so can rot unseen, are asserted by exact value (F-LWEB-05).

use crate::engine::{self as pir, QueryVector};
use crate::error::LweError;
use crate::matrix::Database;
use crate::params::{Centering, LweParams, Shape};
use crate::scheme::Frodo;
use keyword_pir_core::Limits;
use rand_chacha::ChaCha20Rng;
use rand_core::{Rng, SeedableRng};

fn setup() -> pir::Setup<Frodo> {
    let lwe = LweParams::from_bits(8, 8, Centering::Canonical).unwrap();
    let shape = Shape::new(4, 3).unwrap();
    let db = Database::from_zp(shape, lwe, vec![1u32; 12], &Limits::DEFAULT).unwrap();
    pir::setup::<Frodo>(db, [0x31u8; 32], &Limits::DEFAULT).unwrap()
}

#[test]
fn an_invalid_query_vector_does_not_advance_the_rng() {
    let s = setup();
    let bad: [QueryVector<'_>; 5] = [
        QueryVector::Unit(4),
        QueryVector::Dense(&[0, 0, 0]),
        QueryVector::Dense(&[0, 0, 0, 256]),
        QueryVector::Sparse(&[(0, 1), (9, 1)]),
        QueryVector::Sparse(&[(0, 1), (1, 300)]),
    ];
    for q in bad {
        let mut used = ChaCha20Rng::from_seed([0x32u8; 32]);
        let mut fresh = ChaCha20Rng::from_seed([0x32u8; 32]);
        assert!(pir::query(&s.params, &s.matrix, q, &mut used).is_err());
        assert_eq!(used.next_u64(), fresh.next_u64(), "{q:?} advanced the rng");
    }
}

#[test]
fn an_invalid_prepared_query_vector_is_rejected_before_b0_is_written() {
    let s = setup();
    let mut rng = ChaCha20Rng::from_seed([0x33u8; 32]);
    let prep = pir::prepare(&s.params, &s.matrix, &s.hint, &mut rng).unwrap();
    let err = pir::query_prepared(&s.params, prep, QueryVector::Sparse(&[(0, 1), (7, 1)]))
        .err()
        .unwrap();
    assert_eq!(
        err,
        LweError::IndexOutOfRange {
            what: "row",
            index: 7,
            bound: 4
        }
    );
}

/// A setup of `rows x cols` cells at LWE dimension `n` (all cells 1), canonical, `kappa = 8`.
fn setup_of(n: u32, rows: u32, cols: u32) -> pir::Setup<Frodo> {
    let lwe = LweParams::from_bits(n, 8, Centering::Canonical).unwrap();
    let shape = Shape::new(rows, cols).unwrap();
    let cells = vec![1u32; rows as usize * cols as usize];
    let db = Database::from_zp(shape, lwe, cells, &Limits::DEFAULT).unwrap();
    pir::setup::<Frodo>(db, [0x34u8; 32], &Limits::DEFAULT).unwrap()
}

fn rng() -> ChaCha20Rng {
    ChaCha20Rng::from_seed([0x35u8; 32])
}

/// One cold query and its answer on `s`.
fn cold(s: &pir::Setup<Frodo>) -> (pir::Query, pir::QueryState, pir::Answer) {
    let (qu, st) = pir::query(&s.params, &s.matrix, QueryVector::Unit(0), &mut rng()).unwrap();
    let ans = pir::answer(&s.db, &qu).unwrap();
    (qu, st, ans)
}

fn len_mismatch(what: &'static str, expected: usize, got: usize) -> LweError {
    LweError::VectorLengthMismatch {
        what,
        expected,
        got,
    }
}

#[test]
fn answer_add_assign_rejects_a_length_mismatch() {
    let (a, b) = (setup_of(8, 4, 3), setup_of(8, 4, 5));
    let (_, _, mut ans3) = cold(&a);
    let (_, _, ans5) = cold(&b);
    assert_eq!(ans3.add_assign(&ans5), Err(len_mismatch("answer", 3, 5)));
    // The control: equal lengths add.
    let (_, _, again) = cold(&a);
    assert_eq!(ans3.add_assign(&again), Ok(()));
}

#[test]
fn query_prepared_rejects_a_prepared_query_of_another_row_count() {
    let (a, c) = (setup_of(8, 4, 3), setup_of(8, 6, 3));
    let prep = pir::prepare(&a.params, &a.matrix, &a.hint, &mut rng()).unwrap();
    let err = pir::query_prepared(&c.params, prep, QueryVector::Unit(0))
        .err()
        .unwrap();
    assert_eq!(err, len_mismatch("prepared query", 6, 4));
}

#[test]
fn recover_rejects_a_query_state_of_another_lwe_dimension() {
    let (a, d) = (setup_of(8, 4, 3), setup_of(16, 4, 3));
    let (_, st8, _) = cold(&a);
    let (_, st16, ans) = cold(&d);
    let err = pir::recover(&d.params, &d.hint, &st8, &ans).unwrap_err();
    assert_eq!(err, len_mismatch("query state", 16, 8));
    // The control: the state of the same instance recovers.
    assert!(pir::recover(&d.params, &d.hint, &st16, &ans).is_ok());
}

#[test]
fn recover_prepared_rejects_a_prepared_state_of_another_width() {
    let (a, b) = (setup_of(8, 4, 3), setup_of(8, 4, 5));
    let prep = pir::prepare(&a.params, &a.matrix, &a.hint, &mut rng()).unwrap();
    let (_, st3) = pir::query_prepared(&a.params, prep, QueryVector::Unit(0)).unwrap();
    let (_, _, ans5) = cold(&b);
    // The answer has the width of `b`, the state the width of `a`.
    let err = pir::recover_prepared(&b.params, &st3, &ans5).unwrap_err();
    assert_eq!(err, len_mismatch("prepared state", 5, 3));
}

#[test]
fn recover_sum_rejects_each_malformed_input() {
    let (a, b, d) = (setup_of(8, 4, 3), setup_of(8, 4, 5), setup_of(16, 4, 3));
    let (_, st_a, ans_a) = cold(&a);
    let (_, st_b, _) = cold(&b);
    let (_, st_d, _) = cold(&d);

    // Empty slices, and slices of different lengths.
    let shape_err = LweError::ParamsMismatch {
        what: "recover_sum needs equally many parameters, hints and states",
    };
    let none: [&pir::PublicParams<Frodo>; 0] = [];
    assert_eq!(
        pir::recover_sum(&none, &[], &[], &ans_a),
        Err(shape_err.clone())
    );
    assert_eq!(
        pir::recover_sum(&[&a.params], &[&a.hint, &a.hint], &[&st_a], &ans_a),
        Err(shape_err.clone())
    );
    assert_eq!(
        pir::recover_sum(&[&a.params], &[&a.hint], &[&st_a, &st_a], &ans_a),
        Err(shape_err)
    );

    // An answer whose length is not the width of the first instance.
    assert_eq!(
        pir::recover_sum(&[&b.params], &[&b.hint], &[&st_b], &ans_a),
        Err(len_mismatch("answer", 5, 3))
    );

    // A second instance of another width.
    assert_eq!(
        pir::recover_sum(
            &[&a.params, &b.params],
            &[&a.hint, &b.hint],
            &[&st_a, &st_b],
            &ans_a
        ),
        Err(LweError::ParamsMismatch {
            what: "instances differ in width"
        })
    );

    // A per-instance state of another LWE dimension (the second instance has n = 16).
    assert_eq!(
        pir::recover_sum(
            &[&a.params, &d.params],
            &[&a.hint, &d.hint],
            &[&st_a, &st_a],
            &ans_a
        ),
        Err(len_mismatch("query state", 16, 8))
    );

    // The control: matching instances and states are accepted.
    assert!(
        pir::recover_sum(
            &[&a.params, &d.params],
            &[&a.hint, &d.hint],
            &[&st_a, &st_d],
            &ans_a
        )
        .is_ok()
    );
}

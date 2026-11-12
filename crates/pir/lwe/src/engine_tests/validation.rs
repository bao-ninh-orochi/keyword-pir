// PORTED-FROM: LanePIR crates/lanepir-lwe/tests/validation.rs @ 13b6a5a4cc3f17970893baf998638be9bd0509ad (Apache-2.0)
// Changed: moved from an integration test into the crate (`src/engine_tests/`); imports retargeted
// (`Limits` is core's, `rand_core::SeedableRng`). Test bodies are unchanged.

//! Claim: every untrusted-input boundary `keyword-pir-lwe` is responsible for
//! is enforced, and every rejection happens before any large allocation
//! or mutation — never a panic on caller-supplied input.
//!
//! Technique: one test per boundary row, each constructing the smallest
//! input that triggers exactly that rejection and asserting the specific
//! `LweError` variant (not just "is an error"). `allocation_bound_is_checked_before_allocating`
//! additionally uses a `Limits` far too small to hold the buffer the
//! *rest* of the call would need, at dimensions that would OOM or hang if
//! the allocation actually ran first — the test completing quickly is
//! itself part of the assertion.

use crate::engine::{self as pir, PublicParams, QueryVector};
use crate::error::LweError;
use crate::matrix::{self, Database};
use crate::params::{Centering, LweParams, Shape};
use crate::scheme::Frodo;
use keyword_pir_core::Limits;
use rand_chacha::ChaCha20Rng;
use rand_core::SeedableRng;

fn tiny_db() -> Database {
    let lwe = LweParams::from_bits(8, 8, Centering::Canonical).unwrap();
    let shape = Shape::new(2, 3).unwrap();
    Database::from_zp(shape, lwe, vec![0u32; 6], &Limits::DEFAULT).unwrap()
}

// --- Query to the server (`answer`): qu.len() == rho ---

#[test]
fn answer_rejects_query_length_mismatch() {
    let db = tiny_db();
    let qu = pir::Query::from_vec(vec![0u32; 1]);
    let err = pir::answer(&db, &qu).unwrap_err();
    assert_eq!(
        err,
        LweError::VectorLengthMismatch {
            what: "query",
            expected: 2,
            got: 1
        }
    );
}

// --- Answer to the client (`recover`/`recover_prepared`): ans.len() == omega; state length ---

#[test]
fn recover_rejects_answer_length_mismatch() {
    let db = tiny_db();
    let setup = pir::setup::<Frodo>(db, [0x01u8; 32], &Limits::DEFAULT).unwrap();
    let mut rng = ChaCha20Rng::from_seed([0x02u8; 32]);
    let (_, st) = pir::query(&setup.params, &setup.matrix, QueryVector::Unit(0), &mut rng).unwrap();
    let bad = pir::Answer::from_vec(vec![0u32; 1]);
    let err = pir::recover(&setup.params, &setup.hint, &st, &bad).unwrap_err();
    assert_eq!(
        err,
        LweError::VectorLengthMismatch {
            what: "answer",
            expected: 3,
            got: 1
        }
    );
}

#[test]
fn recover_prepared_rejects_answer_length_mismatch() {
    let db = tiny_db();
    let setup = pir::setup::<Frodo>(db, [0x03u8; 32], &Limits::DEFAULT).unwrap();
    let mut rng = ChaCha20Rng::from_seed([0x04u8; 32]);
    let prepared = pir::prepare(&setup.params, &setup.matrix, &setup.hint, &mut rng).unwrap();
    let (_, st) = pir::query_prepared(&setup.params, prepared, QueryVector::Unit(0)).unwrap();
    let bad = pir::Answer::from_vec(vec![0u32; 99]);
    let err = pir::recover_prepared(&setup.params, &st, &bad).unwrap_err();
    assert_eq!(
        err,
        LweError::VectorLengthMismatch {
            what: "answer",
            expected: 3,
            got: 99
        }
    );
}

// --- Published params: p = 2^kappa, 1 <= kappa <= 16; 1 <= n <= MAX_LWE_DIM; rho, omega >= 1 ---

#[test]
fn lwe_params_rejects_p_not_power_of_two() {
    let err = LweParams::new(64, 991, Centering::Canonical).unwrap_err();
    assert_eq!(err, LweError::PlaintextModulusNotPowerOfTwo { got: 991 });
}

#[test]
fn lwe_params_rejects_kappa_out_of_range() {
    let too_high = LweParams::from_bits(64, 17, Centering::Canonical).unwrap_err();
    assert!(matches!(
        too_high,
        LweError::PlaintextBitsOutOfRange { got: 17, .. }
    ));
    let too_low = LweParams::from_bits(64, 0, Centering::Canonical).unwrap_err();
    assert!(matches!(
        too_low,
        LweError::PlaintextBitsOutOfRange { got: 0, .. }
    ));
}

#[test]
fn lwe_params_rejects_lwe_dim_out_of_range() {
    let zero = LweParams::from_bits(0, 9, Centering::Canonical).unwrap_err();
    assert_eq!(zero, LweError::ZeroLweDim);
    let too_large =
        LweParams::from_bits(crate::params::MAX_LWE_DIM + 1, 9, Centering::Canonical).unwrap_err();
    assert!(matches!(too_large, LweError::LweDimTooLarge { .. }));
}

#[test]
fn shape_rejects_zero_dimension() {
    let zero_rows = Shape::new(0, 4).unwrap_err();
    assert_eq!(zero_rows, LweError::ZeroDimension { what: "rows" });
    let zero_cols = Shape::new(4, 0).unwrap_err();
    assert_eq!(zero_cols, LweError::ZeroDimension { what: "cols" });
}

/// `PublicParams::validate` checks all three products (`ρ·n`, `n·ω`,
/// `ρ·ω`) against `Limits` before the caller allocates anything —
/// exercised as three separate shapes, each engineered so exactly one of
/// the three products exceeds the ceiling while the other two stay well
/// under it, so a validator that only checked one or two of the three
/// would pass at least one of these.
#[test]
fn public_params_validate_rejects_each_of_the_three_products() {
    let limit = Limits {
        max_buffer_words: 500_000,
    };

    // rho*n = 1,000,000 (over); n*omega = 1,000 (under); rho*omega = 1,000 (under).
    let params_rho_n = PublicParams::<Frodo>::new(
        LweParams::from_bits(1000, 9, Centering::Canonical).unwrap(),
        Shape::new(1000, 1).unwrap(),
        [0u8; 32],
    );
    assert!(matches!(
        params_rho_n.validate(&limit).unwrap_err(),
        LweError::AllocationTooLarge { .. }
    ));

    // rho*n = 1,000 (under); n*omega = 1,000,000 (over); rho*omega = 1,000 (under).
    let params_n_omega = PublicParams::<Frodo>::new(
        LweParams::from_bits(1000, 9, Centering::Canonical).unwrap(),
        Shape::new(1, 1000).unwrap(),
        [0u8; 32],
    );
    assert!(matches!(
        params_n_omega.validate(&limit).unwrap_err(),
        LweError::AllocationTooLarge { .. }
    ));

    // rho*n = 1,000 (under); n*omega = 1,000 (under); rho*omega = 1,000,000 (over).
    let params_rho_omega = PublicParams::<Frodo>::new(
        LweParams::from_bits(1, 9, Centering::Canonical).unwrap(),
        Shape::new(1000, 1000).unwrap(),
        [0u8; 32],
    );
    assert!(matches!(
        params_rho_omega.validate(&limit).unwrap_err(),
        LweError::AllocationTooLarge { .. }
    ));

    // A ceiling that comfortably allows every product succeeds.
    assert!(params_rho_n.validate(&Limits::DEFAULT).is_ok());
}

// --- Query vector: Dense len == rho, entries < p; Sparse row < rho, coeff < p; Unit row < rho ---

#[test]
fn dense_query_rejects_wrong_length() {
    let db = tiny_db();
    let setup = pir::setup::<Frodo>(db, [0x05u8; 32], &Limits::DEFAULT).unwrap();
    let mut rng = ChaCha20Rng::from_seed([0x06u8; 32]);
    let err = pir::query(
        &setup.params,
        &setup.matrix,
        QueryVector::Dense(&[0u32; 1]),
        &mut rng,
    )
    .unwrap_err();
    assert_eq!(
        err,
        LweError::VectorLengthMismatch {
            what: "query",
            expected: 2,
            got: 1
        }
    );
}

#[test]
fn dense_query_rejects_entry_out_of_range() {
    let db = tiny_db();
    let setup = pir::setup::<Frodo>(db, [0x07u8; 32], &Limits::DEFAULT).unwrap();
    let mut rng = ChaCha20Rng::from_seed([0x08u8; 32]);
    let err = pir::query(
        &setup.params,
        &setup.matrix,
        QueryVector::Dense(&[0u32, 256]),
        &mut rng,
    )
    .unwrap_err();
    assert_eq!(
        err,
        LweError::QueryCoefficientOutOfRange {
            value: 256,
            modulus: 256
        }
    );
}

#[test]
fn sparse_query_rejects_row_out_of_range() {
    let db = tiny_db();
    let setup = pir::setup::<Frodo>(db, [0x09u8; 32], &Limits::DEFAULT).unwrap();
    let mut rng = ChaCha20Rng::from_seed([0x0Au8; 32]);
    let err = pir::query(
        &setup.params,
        &setup.matrix,
        QueryVector::Sparse(&[(9, 1)]),
        &mut rng,
    )
    .unwrap_err();
    assert_eq!(
        err,
        LweError::IndexOutOfRange {
            what: "row",
            index: 9,
            bound: 2
        }
    );
}

#[test]
fn sparse_query_rejects_coefficient_out_of_range() {
    let db = tiny_db();
    let setup = pir::setup::<Frodo>(db, [0x0Bu8; 32], &Limits::DEFAULT).unwrap();
    let mut rng = ChaCha20Rng::from_seed([0x0Cu8; 32]);
    let err = pir::query(
        &setup.params,
        &setup.matrix,
        QueryVector::Sparse(&[(0, 300)]),
        &mut rng,
    )
    .unwrap_err();
    assert_eq!(
        err,
        LweError::QueryCoefficientOutOfRange {
            value: 300,
            modulus: 256
        }
    );
}

#[test]
fn unit_query_rejects_row_out_of_range() {
    let db = tiny_db();
    let setup = pir::setup::<Frodo>(db, [0x0Du8; 32], &Limits::DEFAULT).unwrap();
    let mut rng = ChaCha20Rng::from_seed([0x0Eu8; 32]);
    let err = pir::query(&setup.params, &setup.matrix, QueryVector::Unit(2), &mut rng).unwrap_err();
    assert_eq!(
        err,
        LweError::IndexOutOfRange {
            what: "row",
            index: 2,
            bound: 2
        }
    );
}

// --- Database cells: cells.len() == rho*omega; every cell < p ---

#[test]
fn database_rejects_length_mismatch() {
    let lwe = LweParams::from_bits(8, 8, Centering::Canonical).unwrap();
    let shape = Shape::new(2, 3).unwrap();
    let err = Database::from_zp(shape, lwe, vec![0u32; 5], &Limits::DEFAULT).unwrap_err();
    assert_eq!(
        err,
        LweError::VectorLengthMismatch {
            what: "database",
            expected: 6,
            got: 5
        }
    );
}

#[test]
fn database_rejects_cell_out_of_range() {
    let lwe = LweParams::from_bits(8, 8, Centering::Canonical).unwrap();
    let shape = Shape::new(1, 2).unwrap();
    let err = Database::from_zp(shape, lwe, vec![0u32, 256], &Limits::DEFAULT).unwrap_err();
    assert_eq!(
        err,
        LweError::CellOutOfRange {
            value: 256,
            modulus: 256
        }
    );
}

/// A `CellOutOfRange` rejection leaves nothing lifted: the input `Vec`
/// itself was moved into the failed call, so there is no way to observe
/// a partially-centered buffer from the caller's side — the type system
/// enforces "no mutation on rejection" here, not merely a runtime check.
/// What this test pins instead is that a *valid* prefix followed by one
/// bad cell still rejects on that one cell, not silently accepting a
/// truncated database.
#[test]
fn database_rejects_a_single_bad_cell_among_valid_ones() {
    let lwe = LweParams::from_bits(8, 8, Centering::Canonical).unwrap();
    let shape = Shape::new(2, 3).unwrap();
    let cells = vec![0u32, 1, 2, 3, 4, 256];
    let err = Database::from_zp(shape, lwe, cells, &Limits::DEFAULT).unwrap_err();
    assert_eq!(
        err,
        LweError::CellOutOfRange {
            value: 256,
            modulus: 256
        }
    );
}

// --- Hint::from_parts: lwe_dim, cols nonzero; data.len() == lwe_dim*cols ---

#[test]
fn hint_from_parts_rejects_zero_dims() {
    let zero_n = matrix::Hint::from_parts(0, 5, vec![], &Limits::DEFAULT).unwrap_err();
    assert_eq!(zero_n, LweError::ZeroLweDim);
    let zero_cols = matrix::Hint::from_parts(5, 0, vec![], &Limits::DEFAULT).unwrap_err();
    assert_eq!(zero_cols, LweError::ZeroDimension { what: "cols" });
}

#[test]
fn hint_from_parts_rejects_length_mismatch() {
    let err = matrix::Hint::from_parts(4, 5, vec![0u32; 19], &Limits::DEFAULT).unwrap_err();
    assert_eq!(
        err,
        LweError::VectorLengthMismatch {
            what: "hint",
            expected: 20,
            got: 19
        }
    );
}

// --- Params mismatch across objects ---

#[test]
fn compute_hint_rejects_row_count_mismatch() {
    let a = matrix::expand_public_matrix(&[0x0Fu8; 32], 4, 8, &Limits::DEFAULT).unwrap();
    let lwe = LweParams::from_bits(8, 8, Centering::Canonical).unwrap();
    let shape = Shape::new(5, 3).unwrap();
    let db = Database::from_zp(shape, lwe, vec![0u32; 15], &Limits::DEFAULT).unwrap();
    let err = matrix::compute_hint(&a, &db, &Limits::DEFAULT).unwrap_err();
    assert!(matches!(err, LweError::ParamsMismatch { .. }));
}

#[test]
fn query_rejects_public_matrix_mismatch() {
    let db = tiny_db();
    let setup = pir::setup::<Frodo>(db, [0x10u8; 32], &Limits::DEFAULT).unwrap();
    let other = matrix::expand_public_matrix(&[0xFFu8; 32], 2, 40, &Limits::DEFAULT).unwrap();
    let mut rng = ChaCha20Rng::from_seed([0x11u8; 32]);
    let err = pir::query(&setup.params, &other, QueryVector::Unit(0), &mut rng).unwrap_err();
    assert!(matches!(err, LweError::ParamsMismatch { .. }));
}

#[test]
fn prepare_rejects_hint_mismatch() {
    let setup_a = pir::setup::<Frodo>(tiny_db(), [0x12u8; 32], &Limits::DEFAULT).unwrap();
    let lwe_b = LweParams::from_bits(8, 8, Centering::Canonical).unwrap();
    let shape_b = Shape::new(2, 9).unwrap();
    let db_b = Database::from_zp(shape_b, lwe_b, vec![0u32; 18], &Limits::DEFAULT).unwrap();
    let setup_b = pir::setup::<Frodo>(db_b, [0x13u8; 32], &Limits::DEFAULT).unwrap();
    let mut rng = ChaCha20Rng::from_seed([0x14u8; 32]);
    let err = pir::prepare(&setup_a.params, &setup_a.matrix, &setup_b.hint, &mut rng).unwrap_err();
    assert!(matches!(err, LweError::ParamsMismatch { .. }));
}

#[test]
fn recover_rejects_hint_mismatch() {
    let setup_a = pir::setup::<Frodo>(tiny_db(), [0x15u8; 32], &Limits::DEFAULT).unwrap();
    let lwe_b = LweParams::from_bits(8, 8, Centering::Canonical).unwrap();
    let shape_b = Shape::new(2, 9).unwrap();
    let db_b = Database::from_zp(shape_b, lwe_b, vec![0u32; 18], &Limits::DEFAULT).unwrap();
    let setup_b = pir::setup::<Frodo>(db_b, [0x16u8; 32], &Limits::DEFAULT).unwrap();
    let mut rng = ChaCha20Rng::from_seed([0x17u8; 32]);
    let (_, st) = pir::query(
        &setup_a.params,
        &setup_a.matrix,
        QueryVector::Unit(0),
        &mut rng,
    )
    .unwrap();
    let ans = pir::Answer::from_vec(vec![0u32; setup_a.params.shape().cols() as usize]);
    let err = pir::recover(&setup_a.params, &setup_b.hint, &st, &ans).unwrap_err();
    assert!(matches!(err, LweError::ParamsMismatch { .. }));
}

// --- Allocation bound checked before allocating (the iipir lesson) ---

/// A tiny `Limits` rejects a `setup` that would otherwise need to
/// allocate gigabytes: the dimensions here (`ρ = ω = 100,000`) would
/// make `expand_public_matrix`/`compute_hint` allocate tens of GB if the
/// bound were checked only after (or not at all) — the test finishing in
/// well under a second, without exhausting memory, is the point.
#[test]
fn allocation_bound_is_checked_before_allocating() {
    // lwe_dim stays within MAX_LWE_DIM (8192); the huge shape alone is
    // enough to make rho*n, n*omega, and rho*omega all balloon into the
    // billions, which a 1000-word ceiling rejects immediately.
    let lwe = LweParams::from_bits(8192, 9, Centering::Canonical).unwrap();
    let shape = Shape::new(1_000_000, 1_000_000).unwrap();
    let params = PublicParams::<Frodo>::new(lwe, shape, [0u8; 32]);
    let tight = Limits {
        max_buffer_words: 1000,
    };
    let err = params.validate(&tight).unwrap_err();
    assert!(matches!(err, LweError::AllocationTooLarge { .. }));

    // Same story for the standalone entry points a client might call
    // without going through PublicParams::validate first.
    let err2 = matrix::expand_public_matrix(&[0u8; 32], 1_000_000, 8192, &tight).unwrap_err();
    assert!(matches!(err2, LweError::AllocationTooLarge { .. }));
    let err3 = matrix::Hint::from_parts(100_000, 100_000, vec![], &tight).unwrap_err();
    assert!(matches!(err3, LweError::AllocationTooLarge { .. }));
}

/// No public function in this crate panics on the malformed inputs
/// above: every one of them returned `Err`, not a panic, which is the
/// property this whole file exists to pin (`catch_unwind` makes that
/// explicit for the one call most likely to be tempted into an
/// arithmetic panic — a huge, mismatched shape).
#[test]
fn malformed_input_never_panics() {
    let result = std::panic::catch_unwind(|| {
        let too_large =
            LweParams::from_bits(crate::params::MAX_LWE_DIM + 1, 9, Centering::Canonical);
        assert!(too_large.is_err());
        Database::from_zp(
            Shape::new(1, 1).unwrap(),
            LweParams::from_bits(8, 8, Centering::Canonical).unwrap(),
            vec![],
            &Limits::DEFAULT,
        )
    });
    assert!(
        result.is_ok(),
        "a validated rejection must return Err, not unwind"
    );
    assert!(result.unwrap().is_err());
}

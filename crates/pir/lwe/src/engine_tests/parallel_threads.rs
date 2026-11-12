//! The parallel twins at more than one thread count (F-LWEB-04, D13).
//!
//! `parallel_equivalence.rs` forces `threads = 4`. The invariant is "bit-identical to the serial
//! path for any thread count", so this file loops the hint, the matrix expansion and the whole
//! `setup` over counts that exercise the partition edges: counts that do not divide the work, a
//! count above the number of hint rows (one row per band), and the `MAX_SETUP_THREADS` cap.

use crate::engine as pir;
use crate::matrix::{self, Database};
use crate::parallel::{MAX_SETUP_THREADS, PAR_MIN_HINT_MACS, PAR_MIN_WORDS};
use crate::params::{Centering, LweParams, Shape};
use crate::scheme::Simple;
use keyword_pir_core::Limits;

fn make_db(rows: u32, cols: u32, lwe_dim: u32) -> Database {
    let lwe = LweParams::from_bits(lwe_dim, 8, Centering::Canonical).unwrap();
    let shape = Shape::new(rows, cols).unwrap();
    let cells: Vec<u32> = (0..u64::from(rows) * u64::from(cols))
        .map(|i| ((i.wrapping_mul(40_503) ^ (i << 5)) % u64::from(lwe.plaintext_modulus())) as u32)
        .collect();
    Database::from_zp(shape, lwe, cells, &Limits::DEFAULT).unwrap()
}

/// Thread counts: some that do not divide the work, one above `n` rows, the cap.
fn counts(n: u32) -> Vec<usize> {
    vec![2, 3, 5, 7, 64, n as usize + 3, MAX_SETUP_THREADS]
}

/// A ragged shape: `n = 251` hint rows, `omega = 257`, `37` database rows (about 2.4 M multiply-adds).
#[test]
fn hint_is_bit_identical_at_every_thread_count() {
    let (rows, cols, lwe_dim) = (37u32, 257u32, 251u32);
    let macs = u64::from(rows) * u64::from(lwe_dim) * u64::from(cols);
    assert!(
        macs >= PAR_MIN_HINT_MACS,
        "fixture must clear the fan-out threshold"
    );
    let limits = Limits::DEFAULT;
    let a = matrix::expand_public_matrix(&[0x71u8; 32], rows, lwe_dim, &limits).unwrap();
    let db = make_db(rows, cols, lwe_dim);
    let reference = matrix::compute_hint(&a, &db, &limits).unwrap();
    for threads in counts(lwe_dim) {
        let parallel =
            matrix::compute_hint_parallel_with_threads(&a, &db, &limits, threads).unwrap();
        assert_eq!(
            reference.as_slice(),
            parallel.as_slice(),
            "threads = {threads}"
        );
    }
}

/// `300 * 1275 = 382 500` words: above `PAR_MIN_WORDS` and not a multiple of the 64-word ChaCha
/// buffer, so the last chunk is ragged at every count.
#[test]
fn expansion_is_bit_identical_at_every_thread_count() {
    let (rows, lwe_dim) = (300u32, 1275u32);
    let words = rows as usize * lwe_dim as usize;
    assert!(
        words >= PAR_MIN_WORDS,
        "fixture must clear the fan-out threshold"
    );
    assert_ne!(words % 64, 0, "fixture must end in a ragged ChaCha chunk");
    let (seed, limits) = ([0x72u8; 32], Limits::DEFAULT);
    let reference = matrix::expand_public_matrix(&seed, rows, lwe_dim, &limits).unwrap();
    for threads in counts(lwe_dim) {
        let parallel = matrix::expand_public_matrix_parallel_with_threads(
            &seed, rows, lwe_dim, &limits, threads,
        )
        .unwrap();
        assert_eq!(
            reference.as_slice(),
            parallel.as_slice(),
            "threads = {threads}"
        );
    }
}

/// The whole `Setup` (matrix, hint and lifted cells) at the same edge counts.
#[test]
fn setup_is_bit_identical_at_every_thread_count() {
    let (rows, cols, lwe_dim) = (37u32, 257u32, 251u32);
    let (seed, limits) = ([0x73u8; 32], Limits::DEFAULT);
    let reference = pir::setup::<Simple>(make_db(rows, cols, lwe_dim), seed, &limits).unwrap();
    for threads in counts(lwe_dim) {
        let parallel = pir::setup_parallel_with_threads::<Simple>(
            make_db(rows, cols, lwe_dim),
            seed,
            &limits,
            threads,
        )
        .unwrap();
        assert_eq!(
            reference.matrix.as_slice(),
            parallel.matrix.as_slice(),
            "threads = {threads}"
        );
        assert_eq!(
            reference.hint.as_slice(),
            parallel.hint.as_slice(),
            "threads = {threads}"
        );
        assert_eq!(
            reference.db.lifted_cells(),
            parallel.db.lifted_cells(),
            "threads = {threads}"
        );
    }
}

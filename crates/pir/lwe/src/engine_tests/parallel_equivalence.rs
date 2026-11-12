// PORTED-FROM: LanePIR crates/lanepir-lwe/tests/parallel_equivalence.rs @ 13b6a5a4cc3f17970893baf998638be9bd0509ad (Apache-2.0)
// Changed: moved into the crate (`src/engine_tests/`); the hand-kept `PAR_MIN_*` mirrors are replaced
// by `crate::parallel::PAR_MIN_*`; the env-var wrappers (`expand_public_matrix_parallel`,
// `compute_hint_parallel`, `setup_parallel`) no longer exist, so the checks that called them are
// dropped and mentions of `LANEPIR_SETUP_THREADS` removed.

//! Claim: every `*_parallel` entry point in this crate is bit-identical
//! to its single-threaded reference (`CLAUDE.md` "Timed paths are
//! single-threaded"), so the timed reference `Setup` path stays the one
//! that is ever measured, and the parallel path is only ever a drop-in,
//! provably-equivalent accelerator for the untimed preamble.
//!
//! Technique: run the reference and the `*_parallel_with_threads(4)`
//! twin on the identical input and assert `==`, at a shape big enough to
//! clear each fan-out's own size threshold
//! (`crate::parallel::{PAR_MIN_WORDS, PAR_MIN_HINT_MACS}`) —
//! asserted explicitly, per file `fixture_exceeds_parallel_thresholds`,
//! so a shrunk fixture could never silently stop exercising the fan-out
//! (IKPIR PR #23's lesson). `threads = 4` is forced explicitly rather
//! than read from any environment, so a 1-core
//! CI box still runs the multi-chunk path.

use crate::engine as pir;
use crate::matrix::{self, Database};
use crate::parallel::{PAR_MIN_HINT_MACS, PAR_MIN_WORDS};
use crate::params::{Centering, LweParams, Shape};
use crate::scheme::Simple;
use keyword_pir_core::Limits;

const THREADS: usize = 4;

fn make_cells(rows: u32, cols: u32, p: u32) -> Vec<u32> {
    (0..u64::from(rows) * u64::from(cols))
        .map(|i| ((i.wrapping_mul(40_503) ^ (i << 5)) % u64::from(p)) as u32)
        .collect()
}

fn make_db(rows: u32, cols: u32, kappa: u32, centering: Centering, lwe_dim: u32) -> Database {
    let lwe = LweParams::from_bits(lwe_dim, kappa, centering).unwrap();
    let shape = Shape::new(rows, cols).unwrap();
    let cells = make_cells(rows, cols, lwe.plaintext_modulus());
    Database::from_zp(shape, lwe, cells, &Limits::DEFAULT).unwrap()
}

/// `expand_parallel_is_bit_identical`: `expand_public_matrix_parallel_with_threads`
/// matches `expand_public_matrix` word for word, at a shape that clears
/// `PAR_MIN_WORDS`.
#[test]
fn expand_parallel_is_bit_identical() {
    let (rows, lwe_dim) = (300u32, 1275u32);
    assert!(
        (rows as usize) * (lwe_dim as usize) >= PAR_MIN_WORDS,
        "fixture_exceeds_parallel_thresholds: {} < PAR_MIN_WORDS={PAR_MIN_WORDS}",
        (rows as usize) * (lwe_dim as usize)
    );
    let seed = [0x61u8; 32];
    let limits = Limits::DEFAULT;

    let reference = matrix::expand_public_matrix(&seed, rows, lwe_dim, &limits).unwrap();
    let parallel =
        matrix::expand_public_matrix_parallel_with_threads(&seed, rows, lwe_dim, &limits, THREADS)
            .unwrap();
    assert_eq!(reference.as_slice(), parallel.as_slice());
}

/// `compute_hint_parallel_is_bit_identical`: `compute_hint_parallel_with_threads`
/// matches `compute_hint`, at a shape that clears `PAR_MIN_HINT_MACS`,
/// for both a whole-number-of-bands `lwe_dim` and a ragged one (so the
/// last band's row count differs from every other band's).
#[test]
fn compute_hint_parallel_is_bit_identical() {
    for &(rows, cols, lwe_dim) in &[(40u32, 300u32, 256u32), (37u32, 257u32, 251u32)] {
        let macs = u64::from(rows) * u64::from(lwe_dim) * u64::from(cols);
        assert!(
            macs >= PAR_MIN_HINT_MACS,
            "fixture_exceeds_parallel_thresholds: {macs} < PAR_MIN_HINT_MACS={PAR_MIN_HINT_MACS} at rows={rows} cols={cols} lwe_dim={lwe_dim}"
        );
        let seed = [0x62u8; 32];
        let limits = Limits::DEFAULT;
        let a = matrix::expand_public_matrix(&seed, rows, lwe_dim, &limits).unwrap();
        let db = make_db(rows, cols, 8, Centering::Canonical, lwe_dim);

        let reference = matrix::compute_hint(&a, &db, &Limits::DEFAULT).unwrap();
        let parallel =
            matrix::compute_hint_parallel_with_threads(&a, &db, &Limits::DEFAULT, THREADS).unwrap();
        assert_eq!(
            reference.as_slice(),
            parallel.as_slice(),
            "rows={rows} cols={cols} lwe_dim={lwe_dim}"
        );
    }
}

/// `setup_parallel_is_bit_identical`: the whole `Setup<S>` (matrix and
/// hint together) from `setup_parallel_with_threads` matches `setup`,
/// for two independently-built databases with the same logical content
/// (so `setup`'s consuming `db` by value doesn't force sharing one
/// `Database` between the reference and parallel runs).
#[test]
fn setup_parallel_is_bit_identical() {
    let (rows, cols, lwe_dim, kappa) = (300u32, 300u32, 1275u32, 9u32);
    let macs = u64::from(rows) * u64::from(lwe_dim) * u64::from(cols);
    assert!(
        macs >= PAR_MIN_HINT_MACS,
        "fixture_exceeds_parallel_thresholds: {macs}"
    );
    assert!(
        (rows as usize) * (lwe_dim as usize) >= PAR_MIN_WORDS,
        "fixture_exceeds_parallel_thresholds (matrix)"
    );

    let seed = [0x63u8; 32];
    let limits = Limits::DEFAULT;
    let db_ref = make_db(rows, cols, kappa, Centering::Centered, lwe_dim);
    let db_par = make_db(rows, cols, kappa, Centering::Centered, lwe_dim);

    let reference = pir::setup::<Simple>(db_ref, seed, &limits).unwrap();
    let parallel =
        pir::setup_parallel_with_threads::<Simple>(db_par, seed, &limits, THREADS).unwrap();

    assert_eq!(reference.matrix.as_slice(), parallel.matrix.as_slice());
    assert_eq!(reference.hint.as_slice(), parallel.hint.as_slice());
    assert_eq!(reference.db.lifted_cells(), parallel.db.lifted_cells());
}

/// Below `PAR_MIN_WORDS`/`PAR_MIN_HINT_MACS`, the parallel entry points
/// degrade to the reference schedule internally (see `matrix.rs`) but
/// must still agree with it exactly — this is the complementary case to
/// the fan-out tests above, not a relaxation of the bit-identical
/// contract.
#[test]
fn parallel_matches_reference_below_threshold_too() {
    let seed = [0x64u8; 32];
    let limits = Limits::DEFAULT;
    let (rows, lwe_dim) = (2u32, 8u32);
    assert!((rows as usize) * (lwe_dim as usize) < PAR_MIN_WORDS);
    let reference = matrix::expand_public_matrix(&seed, rows, lwe_dim, &limits).unwrap();
    let parallel =
        matrix::expand_public_matrix_parallel_with_threads(&seed, rows, lwe_dim, &limits, THREADS)
            .unwrap();
    assert_eq!(reference.as_slice(), parallel.as_slice());

    let (rows2, cols2, lwe_dim2) = (2u32, 3u32, 4u32);
    assert!(u64::from(rows2) * u64::from(lwe_dim2) * u64::from(cols2) < PAR_MIN_HINT_MACS);
    let a = matrix::expand_public_matrix(&seed, rows2, lwe_dim2, &limits).unwrap();
    let db = make_db(rows2, cols2, 8, Centering::Canonical, lwe_dim2);
    let reference_hint = matrix::compute_hint(&a, &db, &Limits::DEFAULT).unwrap();
    let parallel_hint =
        matrix::compute_hint_parallel_with_threads(&a, &db, &Limits::DEFAULT, THREADS).unwrap();
    assert_eq!(reference_hint.as_slice(), parallel_hint.as_slice());
}

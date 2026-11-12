// PORTED-FROM: LanePIR crates/lanepir-lwe/tests/lemma_1.rs @ 13b6a5a4cc3f17970893baf998638be9bd0509ad (Apache-2.0)
// Changed: moved from an integration test into the crate (`src/engine_tests/`) because the engine is
// crate-private; imports retargeted to `crate::{engine, matrix, params, scheme}`, `Limits` is core's,
// `rand::SeedableRng` becomes `rand_core::SeedableRng`. Test bodies are unchanged.

//! Claim: `prop:lin` (Lemma 1 of the LanePIR paper, not Lemma 1 of this one) — SimplePIR and FrodoPIR, in the
//! shapes `engine.rs` implements, are linear-answer PIR (LA-PIR): for
//! `p | q`, `Δ = q/p`, and an arbitrary public query vector `q ∈ Z_p^ρ`,
//! `Recover(Setup(D), Query(q), Answer(Query(q), D)) = qᵀD mod p` except
//! with probability `δ_Π`, an event independent of `q`.
//!
//! Technique: build a small `Setup<S>`, issue a query built from
//! [`QueryVector::Dense`]/[`Sparse`]/[`Unit`], answer it against the
//! database, and check the recovered vector against an oracle computed
//! directly from `Database::zp_cell` (the crate's own canonical-cell
//! accessor, independent of `matvec`/centering internals) rather than
//! from any of `engine.rs`'s own arithmetic. Every shape here is small
//! enough that the noise margin is astronomically safe (`app:pq`, `docs/math/prop-lin.md`), so
//! every assertion below is a hard equality, not a statistical one — a
//! failure means a correctness bug, not a rare tail event.
//!
//! Parameters: `n = 64` for the shape sweep (`ρ ∈ {1, 7, 64, 300}`,
//! `ω ∈ {1, 5, 130, 1100}`), `n ∈ {1275, 1566}` for the deployed-dimension
//! check, `κ = 8` throughout (small enough that even ρ=300 rows of
//! ternary/Gaussian noise stay far under `Δ/2`).

use crate::engine::{self as pir, QueryVector};
use crate::matrix::Database;
use crate::params::{Centering, LweParams, Shape};
use crate::scheme::{Frodo, LweScheme, Simple};
use keyword_pir_core::Limits;
use rand_chacha::ChaCha20Rng;
use rand_core::SeedableRng;

/// Deterministic, non-uniform-looking fill so a transposition bug can't
/// hide behind a symmetric fixture.
fn make_cells(rows: u32, cols: u32, p: u32) -> Vec<u32> {
    (0..u64::from(rows) * u64::from(cols))
        .map(|i| ((i.wrapping_mul(2_654_435_761) ^ (i >> 3)) % u64::from(p)) as u32)
        .collect()
}

fn make_db(rows: u32, cols: u32, kappa: u32, centering: Centering, lwe_dim: u32) -> Database {
    let lwe = LweParams::from_bits(lwe_dim, kappa, centering).unwrap();
    let shape = Shape::new(rows, cols).unwrap();
    let cells = make_cells(rows, cols, lwe.plaintext_modulus());
    Database::from_zp(shape, lwe, cells, &Limits::DEFAULT).unwrap()
}

/// Canonical `qᵀD mod p`, computed directly from `Database::zp_cell` —
/// independent of `matvec`, of `recover`'s rounding, and of whichever
/// `Centering` the database happens to use.
fn expected_qt_d(db: &Database, q: &[u32]) -> Vec<u32> {
    let shape = db.shape();
    let p = u64::from(db.lwe().plaintext_modulus());
    (0..shape.cols())
        .map(|col| {
            let mut acc = 0u64;
            for row in 0..shape.rows() {
                acc += u64::from(q[row as usize]) * u64::from(db.zp_cell(row, col).unwrap());
            }
            (acc % p) as u32
        })
        .collect()
}

fn expected_row(db: &Database, row: u32) -> Vec<u32> {
    (0..db.shape().cols())
        .map(|col| db.zp_cell(row, col).unwrap())
        .collect()
}

/// Run one cold roundtrip (`query` -> `answer` -> `recover`) and assert
/// it matches `expected_qt_d`.
fn assert_cold_dense<S: LweScheme>(
    db: Database,
    seed_setup: [u8; 32],
    seed_rng: [u8; 32],
    q: &[u32],
) {
    let expected = expected_qt_d(&db, q);
    let setup = pir::setup::<S>(db, seed_setup, &Limits::DEFAULT).unwrap();
    let mut rng = ChaCha20Rng::from_seed(seed_rng);
    let (qu, st) = pir::query(
        &setup.params,
        &setup.matrix,
        QueryVector::Dense(q),
        &mut rng,
    )
    .unwrap();
    let ans = pir::answer(&setup.db, &qu).unwrap();
    let recovered = pir::recover(&setup.params, &setup.hint, &st, &ans).unwrap();
    assert_eq!(
        recovered,
        expected,
        "cold: rho={} omega={}",
        setup.params.shape().rows(),
        setup.params.shape().cols()
    );
}

/// Run one warm roundtrip (`prepare` + `query_prepared` -> `answer` ->
/// `recover_prepared`) and assert it matches `expected_qt_d`.
fn assert_warm_dense<S: LweScheme>(
    db: Database,
    seed_setup: [u8; 32],
    seed_rng: [u8; 32],
    q: &[u32],
) {
    let expected = expected_qt_d(&db, q);
    let setup = pir::setup::<S>(db, seed_setup, &Limits::DEFAULT).unwrap();
    let mut rng = ChaCha20Rng::from_seed(seed_rng);
    let prepared = pir::prepare(&setup.params, &setup.matrix, &setup.hint, &mut rng).unwrap();
    let (qu, st) = pir::query_prepared(&setup.params, prepared, QueryVector::Dense(q)).unwrap();
    let ans = pir::answer(&setup.db, &qu).unwrap();
    let recovered = pir::recover_prepared(&setup.params, &st, &ans).unwrap();
    assert_eq!(
        recovered,
        expected,
        "warm: rho={} omega={}",
        setup.params.shape().rows(),
        setup.params.shape().cols()
    );
}

/// A pseudo-random dense query vector in `[0, p)`, distinct in shape from
/// the database fill above so a swapped-argument bug would not cancel
/// out.
fn make_query(rho: u32, p: u32) -> Vec<u32> {
    (0..rho)
        .map(|i| ((i.wrapping_mul(1_664_525).wrapping_add(1_013_904_223)) % p))
        .collect()
}

/// `arbitrary_query_vectors_recover_qt_d_mod_p`: dense random `q`, every
/// `ρ ∈ {1, 7, 64, 300}` × `ω ∈ {1, 5, 130, 1100}`, `n = 64`, both
/// schemes, both centerings (a scheme's default and the other one,
/// forced — `prop:lin`'s correctness does not depend on which
/// representation `D`'s cells use, only on the noise margin, SimplePIR's
/// Appendix C), cold and warm.
#[test]
fn arbitrary_query_vectors_recover_qt_d_mod_p() {
    let kappa = 8u32;
    let n = 64u32;
    let mut seed_byte = 0x10u8;
    for &rho in &[1u32, 7, 64, 300] {
        for &omega in &[1u32, 5, 130, 1100] {
            for &centering in &[Centering::Centered, Centering::Canonical] {
                let p = 1u32 << kappa;
                let q = make_query(rho, p);

                seed_byte = seed_byte.wrapping_add(1);
                let s1 = [seed_byte; 32];
                seed_byte = seed_byte.wrapping_add(1);
                let r1 = [seed_byte; 32];
                assert_cold_dense::<Simple>(make_db(rho, omega, kappa, centering, n), s1, r1, &q);

                seed_byte = seed_byte.wrapping_add(1);
                let s2 = [seed_byte; 32];
                seed_byte = seed_byte.wrapping_add(1);
                let r2 = [seed_byte; 32];
                assert_warm_dense::<Simple>(make_db(rho, omega, kappa, centering, n), s2, r2, &q);

                seed_byte = seed_byte.wrapping_add(1);
                let s3 = [seed_byte; 32];
                seed_byte = seed_byte.wrapping_add(1);
                let r3 = [seed_byte; 32];
                assert_cold_dense::<Frodo>(make_db(rho, omega, kappa, centering, n), s3, r3, &q);

                seed_byte = seed_byte.wrapping_add(1);
                let s4 = [seed_byte; 32];
                seed_byte = seed_byte.wrapping_add(1);
                let r4 = [seed_byte; 32];
                assert_warm_dense::<Frodo>(make_db(rho, omega, kappa, centering, n), s4, r4, &q);
            }
        }
    }
}

/// `sparse_band_queries_recover_band_sums`: a Ribbon-band-shaped sparse
/// query (a contiguous run of `1`-coefficients, the shape any-lane
/// placement issues) recovers the same vector as the equivalent dense
/// query.
#[test]
fn sparse_band_queries_recover_band_sums() {
    let (rho, omega, kappa, n) = (64u32, 40u32, 9u32, 64u32);
    let db = make_db(rho, omega, kappa, Centering::Centered, n);
    let setup = pir::setup::<Simple>(db, [0xB1u8; 32], &Limits::DEFAULT).unwrap();

    let band_start = 10u32;
    let band_len = 8u32;
    let sparse: Vec<(u32, u32)> = (band_start..band_start + band_len)
        .map(|r| (r, 1u32))
        .collect();
    let mut dense = vec![0u32; rho as usize];
    for &(r, c) in &sparse {
        dense[r as usize] = c;
    }

    let mut rng = ChaCha20Rng::from_seed([0xB2u8; 32]);
    let (qu, st) = pir::query(
        &setup.params,
        &setup.matrix,
        QueryVector::Sparse(&sparse),
        &mut rng,
    )
    .unwrap();
    let ans = pir::answer(&setup.db, &qu).unwrap();
    let recovered = pir::recover(&setup.params, &setup.hint, &st, &ans).unwrap();

    assert_eq!(recovered, expected_qt_d(&setup.db, &dense));
}

/// `one_hot_recovers_row`: `QueryVector::Unit(r)` recovers row `r`
/// exactly, for several `r` including the first and last.
#[test]
fn one_hot_recovers_row() {
    let (rho, omega, kappa, n) = (20u32, 13u32, 8u32, 64u32);
    for &centering in &[Centering::Centered, Centering::Canonical] {
        let db = make_db(rho, omega, kappa, centering, n);
        let setup = pir::setup::<Frodo>(db, [0xC1u8; 32], &Limits::DEFAULT).unwrap();
        for &row in &[0u32, 1, 10, rho - 1] {
            let mut rng = ChaCha20Rng::from_seed([0xC2u8 ^ (row as u8); 32]);
            let (qu, st) = pir::query(
                &setup.params,
                &setup.matrix,
                QueryVector::Unit(row),
                &mut rng,
            )
            .unwrap();
            let ans = pir::answer(&setup.db, &qu).unwrap();
            let recovered = pir::recover(&setup.params, &setup.hint, &st, &ans).unwrap();
            assert_eq!(recovered, expected_row(&setup.db, row), "row={row}");
        }
    }
}

/// `noise_event_does_not_depend_on_q`: the same `e` (and `s`), two
/// different `q`, give the same noise contribution. Demonstrated at the
/// query-ciphertext level, without any private accessor: `prepare` is
/// called twice with RNGs seeded identically, so both calls draw the
/// identical `(s, e)` (sampling happens before `q` is ever touched), and
/// hence the identical `b0 = sᵀA + eᵀ`. `query_prepared` then adds a
/// *different* `Δ·q` to each. Their difference is therefore *exactly*
/// the public, `q`-only term `Δ·(q1 − q2)`, with nothing left over from
/// `s` or `e` — which is precisely "the noise term does not depend on
/// `q`": if it did, it would not cancel out of this difference.
///
/// This is a ciphertext-level check (it never looks at `eᵀD`); the noise vector itself is compared
/// by `engine::tests::noise_term_is_independent_of_q`.
#[test]
fn noise_event_does_not_depend_on_q() {
    let (rho, omega, kappa, n) = (16u32, 9u32, 9u32, 64u32);
    let db = make_db(rho, omega, kappa, Centering::Canonical, n);
    let setup = pir::setup::<Frodo>(db, [0xD1u8; 32], &Limits::DEFAULT).unwrap();

    let shared_seed = [0xD2u8; 32];
    let mut rng1 = ChaCha20Rng::from_seed(shared_seed);
    let mut rng2 = ChaCha20Rng::from_seed(shared_seed);
    let prepared1 = pir::prepare(&setup.params, &setup.matrix, &setup.hint, &mut rng1).unwrap();
    let prepared2 = pir::prepare(&setup.params, &setup.matrix, &setup.hint, &mut rng2).unwrap();

    let (row_a, row_b) = (2u32, 11u32);
    let (qu1, _st1) =
        pir::query_prepared(&setup.params, prepared1, QueryVector::Unit(row_a)).unwrap();
    let (qu2, _st2) =
        pir::query_prepared(&setup.params, prepared2, QueryVector::Unit(row_b)).unwrap();

    let delta = 1u32 << (32 - kappa);
    let mut expected_diff = vec![0u32; rho as usize];
    expected_diff[row_a as usize] = expected_diff[row_a as usize].wrapping_add(delta);
    expected_diff[row_b as usize] = expected_diff[row_b as usize].wrapping_sub(delta);

    let diff: Vec<u32> = qu1
        .as_slice()
        .iter()
        .zip(qu2.as_slice())
        .map(|(&a, &b)| a.wrapping_sub(b))
        .collect();
    assert_eq!(diff, expected_diff);

    // And both still decode correctly (reachability: this is not a
    // vacuous shape where recovery always trivially succeeds regardless
    // of the claim above).
    let ans1 = pir::answer(&setup.db, &qu1).unwrap();
    let ans2 = pir::answer(&setup.db, &qu2).unwrap();
    let mut rng1b = ChaCha20Rng::from_seed(shared_seed);
    let mut rng2b = ChaCha20Rng::from_seed(shared_seed);
    let prepared1b = pir::prepare(&setup.params, &setup.matrix, &setup.hint, &mut rng1b).unwrap();
    let prepared2b = pir::prepare(&setup.params, &setup.matrix, &setup.hint, &mut rng2b).unwrap();
    let (_qu1b, st1b) =
        pir::query_prepared(&setup.params, prepared1b, QueryVector::Unit(row_a)).unwrap();
    let (_qu2b, st2b) =
        pir::query_prepared(&setup.params, prepared2b, QueryVector::Unit(row_b)).unwrap();
    assert_eq!(
        pir::recover_prepared(&setup.params, &st1b, &ans1).unwrap(),
        expected_row(&setup.db, row_a)
    );
    assert_eq!(
        pir::recover_prepared(&setup.params, &st2b, &ans2).unwrap(),
        expected_row(&setup.db, row_b)
    );
}

/// `deployed_n_roundtrip`: `n = 1275` (SimplePIR's deployed dimension)
/// and `n = 1566` (FrodoPIR's), `ρ = 512`, `ω = 940` (one of the four
/// paper `ω` values), cold and warm.
#[test]
fn deployed_n_roundtrip() {
    let (rho, omega, kappa) = (512u32, 940u32, 9u32);
    let q = make_query(rho, 1u32 << kappa);

    assert_cold_dense::<Simple>(
        make_db(
            rho,
            omega,
            kappa,
            Simple::DEFAULT_CENTERING,
            Simple::DEFAULT_LWE_DIM,
        ),
        [0xE1u8; 32],
        [0xE2u8; 32],
        &q,
    );
    assert_warm_dense::<Simple>(
        make_db(
            rho,
            omega,
            kappa,
            Simple::DEFAULT_CENTERING,
            Simple::DEFAULT_LWE_DIM,
        ),
        [0xE3u8; 32],
        [0xE4u8; 32],
        &q,
    );
    assert_cold_dense::<Frodo>(
        make_db(
            rho,
            omega,
            kappa,
            Frodo::DEFAULT_CENTERING,
            Frodo::DEFAULT_LWE_DIM,
        ),
        [0xE5u8; 32],
        [0xE6u8; 32],
        &q,
    );
    assert_warm_dense::<Frodo>(
        make_db(
            rho,
            omega,
            kappa,
            Frodo::DEFAULT_CENTERING,
            Frodo::DEFAULT_LWE_DIM,
        ),
        [0xE7u8; 32],
        [0xE8u8; 32],
        &q,
    );
}

/// `recover_reads_all_omega_columns`: at a wide shape (`ω = 1100`, the
/// widest in the sweep above), every single column of the recovered
/// vector — not merely a prefix — matches the oracle, including the
/// last column (reachability: a bug that only decoded, say, the first
/// `ω/2` columns would still pass a prefix-only check).
#[test]
fn recover_reads_all_omega_columns() {
    let (rho, omega, kappa, n) = (30u32, 1100u32, 8u32, 64u32);
    let db = make_db(rho, omega, kappa, Centering::Centered, n);
    let setup = pir::setup::<Simple>(db, [0xF1u8; 32], &Limits::DEFAULT).unwrap();
    let mut rng = ChaCha20Rng::from_seed([0xF2u8; 32]);
    let (qu, st) =
        pir::query(&setup.params, &setup.matrix, QueryVector::Unit(3), &mut rng).unwrap();
    let ans = pir::answer(&setup.db, &qu).unwrap();
    let recovered = pir::recover(&setup.params, &setup.hint, &st, &ans).unwrap();

    assert_eq!(recovered.len(), omega as usize);
    let expected = expected_row(&setup.db, 3);
    assert_eq!(recovered, expected);
    // Reachability: the last column actually carries information (is
    // not trivially zero), so a truncated-recover bug could not pass by
    // accident.
    assert_ne!(*recovered.last().unwrap(), 0);
}

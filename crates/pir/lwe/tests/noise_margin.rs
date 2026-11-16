// PORTED-FROM: LanePIR crates/lanepir-lwe/tests/noise_margin.rs @ 13b6a5a4cc3f17970893baf998638be9bd0509ad (Apache-2.0)
// Changed: `use rand::{RngCore, SeedableRng}` becomes `use rand_core::{Rng, SeedableRng}` (rand 0.10); the doc command names this crate.
// A doc paragraph notes that the FrodoPIR probes keep LanePIR's canonical cells while this crate's FrodoPIR centers (D116).
// `probe_shape` takes the clean and cliff kappas; three probes of the shipped centered FrodoPIR shapes are added.
// Self-contained (own samplers), so it stays an integration test; all four tests stay `#[ignore]`.

// PORTED-FROM: IKPIR crates/ikpir-common/src/backend/frodo/backend.rs @ fcfb2b5 (Apache-2.0)
// PORTED-FROM: IKPIR crates/ikpir-common/src/backend/simple/backend.rs @ fcfb2b5 (Apache-2.0)
// Changed: `measure_decode_noise` and the `noise_margin_*` tests from both backends'
// `#[cfg(test)] mod tests` are retargeted to LanePIR's four paper shapes (`ρ`, `ω` from
// `appendix-c-params.tex`) instead of IKPIR's per-segment bucket/cuckoo shapes; SimplePIR's
// simulated cells are centered before the noise sum (IKPIR always used uncentered `[0,p)`
// cells for both backends); the probe window is the full `ω` rather than IKPIR's smaller
// `probe_cols`/`row_width` sub-window; and the samplers/accumulation loop are reimplemented
// directly in this file (see the "Technique" paragraph below for why).

//! Claim: at `κ = 9` (the plaintext bit-width the LanePIR paper's parameter appendix selects) the
//! decode noise `eᵀD` stays strictly under `Δ/2` on every draw, at each
//! of the four LanePIR paper shapes, with the probe window equal to **all ω
//! columns** (not a sub-window — `recover` always decodes every column).
//! At `κ = 11`, two bits past the selected point, the same probe shows a
//! real cliff: a materially nonzero failure rate, confirming that
//! ceiling is an empirical fact about this noise distribution, not
//! merely an artifact of a loose analytic bound. These four probes are the
//! port-fidelity check of LanePIR's claim (canonical FrodoPIR cells, LanePIR's `κ = 9` geometry).
//!
//! Three further probes check the shipped FrodoPIR configurations of the AWS run, on the default
//! centered cells (D116) at the recipe's `κ` (D118) and at the recipe's `κ + 2`: `lanepir-f` (`κ = 10`,
//! `ρ = 252 526`, `ω = 848`), `risepir-f` (`κ = 10`, `ρ = 131 072`, `ω = 848`) and `kpir-hash-f@256`
//! (`κ = 11`, `ρ = 15 385`, `ω = 18 624`). The cliff is asserted two bits above the recipe, not one:
//! with centered uniform cells and ternary `e` the noise has `σ = sqrt(ρ·(2/3)·p²/12)`, and `Δ/2`
//! over `σ` is 17.3 (`lanepir-f`), 24.0 (`risepir-f`) and 17.5 (`kpir-hash-f@256`) at the recipe `κ`,
//! but only 4.3, 6.0 and 4.4 at `κ + 1` (a single decode then usually passes) and 1.1 to 1.5 at
//! `κ + 2`, where every draw fails. The analytic bound (Bernstein, D117/D118) is the proof; these
//! probes are extra assurance.
//!
//! Technique: ported from IKPIR's `measure_decode_noise` (both
//! backends), retargeted to LanePIR's four paper shapes
//! (the LanePIR paper's parameter appendix, `m = 10^6`) with two changes its
//! per-shape centering requires: SimplePIR's simulated database cells
//! are **centered** to
//! `[−p/2, p/2)` before the noise sum (IKPIR always used uncentered
//! `[0, p)` cells for both backends), and the probe window is the full
//! `ω` rather than IKPIR's smaller `probe_cols`/`row_width` sub-window.
//! The error sampler (ternary for FrodoPIR, discrete Gaussian `σ = 6.4`
//! for SimplePIR) and the noise accumulation are reimplemented directly
//! here rather than calling the crate's `pub(crate)` sampler/kernel,
//! since an integration test file cannot reach those — this file is
//! therefore an independent check, not a self-fulfilling one.
//!
//! The four LanePIR FrodoPIR probes keep LanePIR's canonical cells (`centered =
//! false`), so they check LanePIR's claim. This crate's FrodoPIR centers
//! its cells by default (D116), which divides the variance of each noise
//! term by 4 (`p²/18` instead of `2p²/9`), so its margin at `κ = 9` is
//! wider than the one probed there; the three centered probes check it.
//!
//! Every test here is `#[ignore]` (paper-scale `ρ`, up to 255,000) and
//! must be run in `--release`:
//!
//! ```text
//! cargo test -p keyword-pir-lwe --release -- --ignored noise_margin
//! ```

use rand_chacha::ChaCha20Rng;
use rand_core::{Rng, SeedableRng};

/// Ternary `{−1, 0, +1}` sampler, matching `sampler::sample_ternary_into`
/// (2 bits per draw, reject `0b11`).
fn sample_ternary(rng: &mut ChaCha20Rng, dst: &mut [u32]) {
    let mut idx = 0;
    while idx < dst.len() {
        let mut word = rng.next_u32();
        for _ in 0..16 {
            if idx == dst.len() {
                return;
            }
            match word & 0b11 {
                0 => {
                    dst[idx] = 0;
                    idx += 1;
                }
                1 => {
                    dst[idx] = 1;
                    idx += 1;
                }
                2 => {
                    dst[idx] = u32::MAX;
                    idx += 1;
                }
                _ => {}
            }
            word >>= 2;
        }
    }
}

/// Discrete-Gaussian sampler, matching
/// `sampler::sample_discrete_gaussian_into` (weight-table rejection,
/// tail cut `t = ⌈20σ⌉`).
fn sample_discrete_gaussian(rng: &mut ChaCha20Rng, sigma: f64, dst: &mut [u32]) {
    let t = (20.0 * sigma).ceil() as usize;
    let two_sigma_sq = 2.0 * sigma * sigma;
    let mut weights = Vec::with_capacity(t + 1);
    weights.push(0.5);
    weights.extend((1..=t).map(|x| (-((x * x) as f64) / two_sigma_sq).exp()));
    let base = (t as u64) + 1;
    let zone = u64::MAX - (u64::MAX % base);

    for cell in dst.iter_mut() {
        let magnitude = loop {
            let candidate = loop {
                let u = rng.next_u64();
                if u < zone {
                    break (u % base) as usize;
                }
            };
            let y = {
                let bits = rng.next_u64() >> 11;
                (bits as f64) * (1.0_f64 / ((1u64 << 53) as f64))
            };
            if y < weights[candidate] {
                break candidate;
            }
        };
        let negate = rng.next_u64() & 1 == 1;
        let signed = if negate {
            -(magnitude as i32)
        } else {
            magnitude as i32
        };
        *cell = signed as u32;
    }
}

/// Center a canonical cell `x ∈ [0, p)` to `[−p/2, p/2)`, matching
/// `arith::center_lift`.
fn center_lift(x: u32, plaintext_bits: u32) -> u32 {
    let p = 1u32 << plaintext_bits;
    if x >= p / 2 { x.wrapping_sub(p) } else { x }
}

/// Simulate `draws` independent decodes over the full `omega`-cell
/// window: each draw samples a fresh error vector (as `query`/`prepare`
/// would) and checks every column against `Δ/2`. `centered` selects
/// whether the simulated database cells are lifted to `[−p/2, p/2)` before the noise sum
/// (SimplePIR and this crate's FrodoPIR: yes; LanePIR's FrodoPIR: no).
/// Returns `(failed_draws,
/// overflowed_cells, max |noise| / (Δ/2))`.
#[allow(clippy::too_many_arguments)] // the simulation parameters are independent knobs of one noise draw
fn measure_decode_noise(
    rho: u32,
    omega: u32,
    plaintext_bits: u32,
    draws: usize,
    gaussian_sigma: Option<f64>,
    centered: bool,
    db_seed: [u8; 32],
    error_seed: [u8; 32],
) -> (u64, u64, f64) {
    let rows = rho as usize;
    let cols = omega as usize;
    let mask = (1u32 << plaintext_bits) - 1;

    let mut db_rng = ChaCha20Rng::from_seed(db_seed);
    let mut d = vec![0u32; rows * cols];
    for cell in &mut d {
        let canonical = db_rng.next_u32() & mask;
        *cell = if centered {
            center_lift(canonical, plaintext_bits)
        } else {
            canonical
        };
    }

    let delta_half = 1i64 << (32 - plaintext_bits - 1);
    let mut error_rng = ChaCha20Rng::from_seed(error_seed);
    let mut e = vec![0u32; rows];
    let mut acc = vec![0u32; cols];
    let (mut failed_draws, mut overflowed_cells, mut max_abs) = (0u64, 0u64, 0i64);

    for _ in 0..draws {
        match gaussian_sigma {
            Some(sigma) => sample_discrete_gaussian(&mut error_rng, sigma, &mut e),
            None => sample_ternary(&mut error_rng, &mut e),
        }
        acc.fill(0);
        for (row, &ei) in e.iter().enumerate() {
            if ei == 0 {
                continue;
            }
            let off = row * cols;
            for (c, a) in acc.iter_mut().enumerate() {
                *a = a.wrapping_add(ei.wrapping_mul(d[off + c]));
            }
        }
        let mut bad = 0u64;
        for &x in &acc {
            let mut v = i64::from(x);
            if v >= 1i64 << 31 {
                v -= 1i64 << 32;
            }
            let a = v.abs();
            bad += u64::from(a >= delta_half);
            max_abs = max_abs.max(a);
        }
        overflowed_cells += bad;
        failed_draws += u64::from(bad > 0);
    }
    (
        failed_draws,
        overflowed_cells,
        max_abs as f64 / delta_half as f64,
    )
}

/// One shape's two probes: `kappa_ok` must be clean (no failed draw), `kappa_cliff` must show a
/// cliff (at least one failed draw); both are timed and reported.
fn probe_shape(
    name: &str,
    rho: u32,
    omega: u32,
    gaussian_sigma: Option<f64>,
    centered: bool,
    kappa_ok: u32,
    kappa_cliff: u32,
) {
    let draws = 8usize;

    let t0 = std::time::Instant::now();
    let (failed_ok, cells_ok, ratio_ok) = measure_decode_noise(
        rho,
        omega,
        kappa_ok,
        draws,
        gaussian_sigma,
        centered,
        [0xA5; 32],
        [0x5A; 32],
    );
    let elapsed_ok = t0.elapsed();
    println!(
        "noise_margin {name} kappa={kappa_ok} rho={rho} omega={omega} draws={draws}: \
         failed={failed_ok}/{draws} overflowed_cells={cells_ok} max|noise|/(Delta/2)={ratio_ok:.4} \
         elapsed={elapsed_ok:.2?}"
    );
    assert_eq!(
        failed_ok, 0,
        "{name} at kappa={kappa_ok} must not fail any decode"
    );
    assert!(
        ratio_ok < 1.0,
        "{name} at kappa={kappa_ok}: ratio {ratio_ok} >= 1.0"
    );

    let t1 = std::time::Instant::now();
    let (failed_cliff, cells_cliff, ratio_cliff) = measure_decode_noise(
        rho,
        omega,
        kappa_cliff,
        draws,
        gaussian_sigma,
        centered,
        [0xA6; 32],
        [0x5B; 32],
    );
    let elapsed_cliff = t1.elapsed();
    println!(
        "noise_margin {name} kappa={kappa_cliff} rho={rho} omega={omega} draws={draws}: \
         failed={failed_cliff}/{draws} overflowed_cells={cells_cliff} max|noise|/(Delta/2)={ratio_cliff:.4} \
         elapsed={elapsed_cliff:.2?}"
    );
    assert!(
        failed_cliff > 0,
        "{name} at kappa={kappa_cliff} was expected to show a cliff (>=1 failed draw), got 0/{draws}"
    );
}

/// LanePIR-S, 256 B records: `ρ = 15,500`, `ω = 15,510`, SimplePIR
/// (Gaussian `σ = 6.4`, centered).
#[test]
#[ignore = "paper-scale probe; run with --release -- --ignored noise_margin"]
fn noise_margin_s_256() {
    probe_shape("S-256", 15_500, 15_510, Some(6.4), true, 9, 11);
}

/// LanePIR-S, 1024 B records: `ρ = 30,600`, `ω = 30,294`.
#[test]
#[ignore = "paper-scale probe; run with --release -- --ignored noise_margin"]
fn noise_margin_s_1024() {
    probe_shape("S-1024", 30_600, 30_294, Some(6.4), true, 9, 11);
}

/// LanePIR-F, 256 B records: `ρ = 255,000`, `ω = 940`, FrodoPIR (ternary,
/// canonical).
#[test]
#[ignore = "paper-scale probe; run with --release -- --ignored noise_margin"]
fn noise_margin_f_256() {
    probe_shape("F-256", 255_000, 940, None, false, 9, 11);
}

/// LanePIR-F, 1024 B records: `ρ = 255,000`, `ω = 3,672`.
#[test]
#[ignore = "paper-scale probe; run with --release -- --ignored noise_margin"]
fn noise_margin_f_1024() {
    probe_shape("F-1024", 255_000, 3_672, None, false, 9, 11);
}

/// The shipped `lanepir-f@256` (`recipes/lanepir-f.toml`): centered FrodoPIR cells, `κ = 10`,
/// `ρ = 252 526`, `ω = 848`; clean at 10, cliff at 12 (`Δ/2` is 17.3 `σ` at 10, 1.08 `σ` at 12).
#[test]
#[ignore = "paper-scale probe; run with --release -- --ignored noise_margin"]
fn noise_margin_lanepir_f_256_centered() {
    probe_shape("lanepir-f@256", 252_526, 848, None, true, 10, 12);
}

/// The shipped `risepir-f`: centered FrodoPIR cells, `κ = 10`, `ρ = 131 072`, `ω = 848`; clean at 10,
/// cliff at 12 (`Δ/2` is 24.0 `σ` at 10, 1.5 `σ` at 12).
#[test]
#[ignore = "paper-scale probe; run with --release -- --ignored noise_margin"]
fn noise_margin_risepir_f_centered() {
    probe_shape("risepir-f", 131_072, 848, None, true, 10, 12);
}

/// The shipped `kpir-hash-f@256`: centered FrodoPIR cells, `κ = 11`, `ρ = 15 385`, `ω = 18 624`;
/// clean at 11, cliff at 13 (`Δ/2` is 17.5 `σ` at 11, 1.1 `σ` at 13).
#[test]
#[ignore = "paper-scale probe; run with --release -- --ignored noise_margin"]
fn noise_margin_kpir_hash_f_256_centered() {
    probe_shape("kpir-hash-f@256", 15_385, 18_624, None, true, 11, 13);
}

// PORTED-FROM: interleaved-bff-pir crates/ibff-spiral/src/noise.rs @ 7e440a716e416635608548d506045081bfbf953b (Apache-2.0)
// Changed: doc comments only: the invariant about the presets (`tests/presets.rs` of the source, not ported) and the
// related-files line (`presets.rs`, `docs/math/lemma-rlwe-spiral.md`) are reworded; the code and the tests are unchanged. Phase 2: one more doc line (the per-preset values are checked in `tests/bounds.rs`).

//! Noise estimators of the Spiral merge: the failure bound `log2 δ` of a
//! parameter set when `d` pre-switch answers are summed.
//!
//! # Purpose
//!
//! The sum-before-switch merge is correct only if the noise of
//! the summed, once-switched answer stays below the decoding threshold. This
//! module ports the study's estimators (`spiral_est.py`, itself a port of
//! `noise_estimate.rs`) and adds the merged-sum option.
//!
//! # Design
//!
//! One error model, three variants:
//!
//! - [`Model::Rust`](crate::noise::Model::Rust): the vendored estimator as shipped (the key-switching
//!   terms of the expansion omit the factor `d = 2048` the paper has);
//! - [`Model::Rust5b`](crate::noise::Model::Rust5b): the same with a `×32` (+5 bit) allowance on the
//!   pre-switch variance (the measured gap between the estimator and the
//!   real noise reached 4.3 bits);
//! - [`Model::Paper`](crate::noise::Model::Paper): the paper-conservative variant (factor `d` restored in
//!   the expansion terms, the GSW term scaled by `d·(5σ)²`).
//!
//! The binding value is the **dual** one, the larger of `Rust5b` and `Paper`,
//! so that nobody can say Spiral's own correctness analysis was weakened.
//!
//! For `s` summed answers the pre-switch variance of the main term is
//! multiplied by `s` (independent errors add), while the packing term and the
//! modulus-switch rounding term appear once: `denominator = infl · (s·(σ₀² +
//! σ_rest) + σ_pack)·(p/q)² + σ_round²·(p/q2)²`. [`SumPoint::PostSwitch`](crate::noise::SumPoint::PostSwitch)
//! models the negative control (finished answers added): every term,
//! including the rounding, scales with `s`.
//!
//! The failure probability is a union bound over the `n²·2048·instances`
//! decoded coefficients: `log2 δ = (ln 2 − π·t²/denominator + ln(union))/ln 2`
//! with threshold `t = 1/4 − (1/8)·(4p/q)`.
//!
//! # Invariants
//!
//! - `s = 1` in the `Rust` model reproduces the vendored
//!   `Params::estimate_log2_err_prob` exactly for a power-of-two first
//!   dimension (tested).
//! - The unit tests reproduce the reference values of the study's Python port
//!   (`spiral_est.py`) at one configuration; the study's per-preset values are
//!   checked against `plan` in `tests/bounds.rs`.
//!
//! # Related files
//!
//! `spiral/noise_estimate.rs` (the vendored estimator); `tests/sum_before_switch.rs`
//! (the measured gap between the two sum points).

use std::f64::consts::PI;

use crate::params::SpiralConfig;
use crate::spiral::params::Q2_VALUES;

/// Target failure probability exponent: `log2 δ ≤ −40`.
pub const TARGET_LOG2_DELTA: f64 = -40.0;

const RING_DEGREE: f64 = 2048.0;
const SIGMA: f64 = 6.4;
const HAMMING_WEIGHT: f64 = 256.0;
/// `q = 268369921 · 249561089`, the ring modulus (about `2^56`).
const Q: f64 = 268369921.0 * 249561089.0;
const Q_BITS: f64 = 56.0;

/// Which of the three estimators to use; see the module docs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Model {
    /// The vendored estimator as shipped.
    Rust,
    /// `Rust` with a `×32` allowance on the pre-switch variance.
    Rust5b,
    /// The paper-conservative estimator.
    Paper,
}

/// Where `s` answers are summed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SumPoint {
    /// Before the modulus switch (the merge): one rounding.
    PreSwitch,
    /// After it (negative control): `s` roundings.
    PostSwitch,
}

fn base(t: u32) -> f64 {
    2f64.powf((Q_BITS / f64::from(t)).ceil())
}

fn ceil_log2(x: u64) -> u32 {
    // Exact: the bit length of `x - 1`.
    if x <= 1 {
        0
    } else {
        64 - (x - 1).leading_zeros()
    }
}

/// The pre-switch variance of one answer, split into the part that scales
/// with the number of summed answers (first dimension, fold, expansion) and
/// the packing part.
///
/// Returns `(main, packing)`.
pub fn variance_terms(cfg: &SpiralConfig, model: Model) -> (f64, f64) {
    let (n, p) = (f64::from(cfg.n), (1u64 << cfg.kappa) as f64);
    let nu2 = cfg.nu2;
    let dim0 = f64::from(cfg.dim0);
    let z_gsw = base(cfg.t_gsw);
    let m_gsw = 2.0 * f64::from(cfg.t_gsw);
    let z_conv = base(cfg.t_conv);
    let zl = base(cfg.t_exp_left);
    let zr = base(cfg.t_exp_right);
    let dfac = if model == Model::Paper {
        RING_DEGREE
    } else {
        1.0
    };

    let num_exp_reg = ceil_log2(u64::from(cfg.dim0)) + 1;
    let sreg = 4f64.powi(num_exp_reg as i32)
        * SIGMA.powi(2)
        * (1.0 + dfac * f64::from(cfg.t_exp_left) * zl.powi(2) / 3.0);
    let num_exp_gsw = if nu2 > 0 {
        ceil_log2(u64::from(cfg.t_gsw) * u64::from(nu2)) + 1
    } else {
        1
    };
    let sgsw = 4f64.powi(num_exp_gsw as i32)
        * SIGMA.powi(2)
        * (1.0 + dfac * f64::from(cfg.t_exp_right) * zr.powi(2) / 3.0);
    let gexp = (f64::from(cfg.t_conv) * RING_DEGREE) * SIGMA.powi(2) * z_conv.powi(2) / 4.0;
    let gsw_scale = if model == Model::Paper {
        RING_DEGREE * (5.0 * SIGMA).powi(2)
    } else {
        2.0 * HAMMING_WEIGHT
    };
    let sgsw = sgsw * gsw_scale + 2.0 * gexp;
    let s0 = dim0 * RING_DEGREE * (p / 2.0).powi(2) * sreg;
    let rest = f64::from(nu2) * RING_DEGREE * m_gsw * z_gsw.powi(2) / 2.0 * sgsw;
    let pack = (RING_DEGREE * n * f64::from(cfg.t_conv)) * SIGMA.powi(2) * z_conv.powi(2) / 4.0;
    (s0 + rest, pack)
}

/// `log2 δ` of the decoding of `summed` answers added at `point`, under
/// `model`.
pub fn log2_failure_at(cfg: &SpiralConfig, summed: u32, model: Model, point: SumPoint) -> f64 {
    let p = (1u64 << cfg.kappa) as f64;
    let q2 = Q2_VALUES[cfg.q2_bits as usize] as f64;
    let thresh = 0.25 - (1.0 / 8.0) * (4.0 * p / Q);
    let s_round2 = SIGMA.powi(2) * RING_DEGREE / 4.0;
    let (main, pack) = variance_terms(cfg, model);
    let infl = if model == Model::Rust5b { 32.0 } else { 1.0 };
    let s = f64::from(summed);
    let denom = match point {
        SumPoint::PreSwitch => {
            infl * (s * main + pack) * (p / Q).powi(2) + s_round2 * (p / q2).powi(2)
        }
        SumPoint::PostSwitch => {
            s * (infl * (main + pack) * (p / Q).powi(2) + s_round2 * (p / q2).powi(2))
        }
    };
    let single = std::f64::consts::LN_2 + (-PI * thresh.powi(2) / denom);
    let union = f64::from(cfg.n) * f64::from(cfg.n) * RING_DEGREE;
    (single + union.ln()) / std::f64::consts::LN_2
}

/// `log2 δ` of the pre-switch sum of `summed` answers (the merge) under
/// `model`.
pub fn log2_failure(cfg: &SpiralConfig, summed: u32, model: Model) -> f64 {
    log2_failure_at(cfg, summed, model, SumPoint::PreSwitch)
}

/// The binding bound: the larger of `Rust5b` and `Paper` for
/// `summed` pre-switch answers.
pub fn log2_failure_dual(cfg: &SpiralConfig, summed: u32) -> f64 {
    log2_failure(cfg, summed, Model::Rust5b).max(log2_failure(cfg, summed, Model::Paper))
}

/// `true` if the dual bound for `summed` answers is at most `2^-40`.
pub fn meets_target(cfg: &SpiralConfig, summed: u32) -> bool {
    log2_failure_dual(cfg, summed) <= TARGET_LOG2_DELTA
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::params::SpiralParams;
    use crate::spiral::noise_estimate::NoiseEstimator;

    fn cfg() -> SpiralConfig {
        SpiralConfig {
            n: 2,
            kappa: 8,
            dim0: 512,
            nu2: 6,
            t_gsw: 8,
            t_conv: 4,
            t_exp_left: 8,
            t_exp_right: 56,
            q2_bits: 20,
        }
    }

    /// Upstream's own test configuration (`CFG_20_256`); the reference values
    /// are those of the study's Python port (`spiral_est.py`).
    #[test]
    fn reproduces_the_vendored_estimator_and_the_studys_reference_point() {
        let c = cfg();
        let rust = log2_failure(&c, 1, Model::Rust);
        let vendored = SpiralParams::new(c)
            .unwrap()
            .vendored()
            .estimate_log2_err_prob();
        assert!((rust - vendored).abs() < 1e-9, "{rust} vs {vendored}");
        assert!((rust - -113.385).abs() < 0.01, "{rust}");
        for (d, want) in [(1, -20.327), (2, -5.83), (4, 3.25)] {
            let paper = log2_failure(&c, d, Model::Paper);
            assert!((paper - want).abs() < 0.01, "paper d = {d}: {paper}");
        }
        // The pre-switch Rust estimate is almost independent of d
        // (rounding-dominated): -113.39, -113.30, -113.21, -113.12.
        for (d, want) in [(2, -113.30), (3, -113.21), (4, -113.12)] {
            let v = log2_failure(&c, d, Model::Rust);
            assert!((v - want).abs() < 0.01, "rust d = {d}: {v}");
        }
    }

    #[test]
    fn merging_costs_main_noise_but_not_the_rounding() {
        let c = cfg();
        let d1 = log2_failure(&c, 1, Model::Rust);
        let pre4 = log2_failure(&c, 4, Model::Rust);
        let post4 = log2_failure_at(&c, 4, Model::Rust, SumPoint::PostSwitch);
        // Pre-switch summing stays within a fraction of a bit of d = 1;
        // post-switch summing pays the rounding four times.
        assert!(pre4 - d1 < 0.5, "pre {pre4} d1 {d1}");
        assert!(post4 > pre4 + 50.0, "post {post4} pre {pre4}");
        // With one answer the two sum points coincide.
        let post1 = log2_failure_at(&c, 1, Model::Rust, SumPoint::PostSwitch);
        assert!((post1 - d1).abs() < 1e-9);
    }

    #[test]
    fn more_summed_answers_never_help() {
        let c = cfg();
        for model in [Model::Rust, Model::Rust5b, Model::Paper] {
            let v: Vec<f64> = (1..=6).map(|s| log2_failure(&c, s, model)).collect();
            assert!(v.windows(2).all(|w| w[0] <= w[1]), "{model:?}: {v:?}");
        }
    }
}

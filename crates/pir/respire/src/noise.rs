// PORTED-FROM: interleaved-bff-pir crates/ibff-respire/src/noise.rs @ 7e440a716e416635608548d506045081bfbf953b (Apache-2.0)
// Changed: Module docs only: the references to `tests/presets.rs` and `presets.rs` (phase 2) are marked or replaced;
//   `tests/sum_before_compress.rs` holds the one-answer check; two intra-doc links lose their redundant explicit target
//   (rustdoc `-D warnings`). No code change.

//! Noise estimator of the Respire merge: the failure bound `log2 δ` of a
//! parameter set when `d` pre-Compress answers are summed.
//!
//! # Purpose
//!
//! The sum-before-Compress merge is correct only if the noise of
//! the summed, once-compressed answer stays below the decoding threshold. This
//! module ports Respire's `params_error_rate_estimate`
//! (`AMACB/respire` `src/pir/respire.rs`, the vendored copy of it is
//! `Respire::params_error_rate_estimate`) as a plain function of a parameter
//! set, adds the merged-sum option, and adds the negative control (summing
//! *finished* answers). It is the port the parameter study used
//! (`respire_est.py`), so the study's numbers reproduce.
//!
//! # Design
//!
//! One error model. The pre-Compress variance `e_pre` of a single answer is the
//! sum of the query-expansion, first-dimension, fold, rotate, projection and
//! vectorisation terms; the first dimension scales with the number of real rows
//! `DIM1`. Compress then adds a gadget term and a rounding term:
//!
//! - `e_subg_pre = 8·e_pre·(Q3/Q1)²` — the pre-switch noise scaled to `Q3`
//!   (the `8` is the tail factor of Respire's analysis);
//! - `e_subg_gad = (Q3/(2·Q2))²·(D1·σ_s² + 4·D1·gadget(T_COMPRESS)·σ_c²)` — the
//!   key-switch of Compress;
//! - `e_round = (2 + Q3/Q1·(Q1 mod p))/2` — rounding, with the wrap term of a
//!   plaintext `≥ p`;
//! - `log2 δ = log2(2·D3) − π·(Q3/(2p) − e_round)²/(e_subg_pre + e_subg_gad)/ln 2`
//!   (vacuous, `log2(2·D3)`, when `e_round` alone reaches `Q3/(2p)`: upstream squares the margin, so
//!   a negative one would read as a positive margin).
//!
//! For `s` answers summed **before** Compress ([`SumPoint::PreCompress`]) the
//! pre-Compress variance is `s·e_pre` (independent errors add) while the
//! Compress terms appear once; the wrap term of `e_round` is `s·Q3/Q1·(Q1 mod
//! p)` (at most `s − 1` wraps of the plaintext, each an error of `Q1 mod p` before
//! scaling; `Q1 mod p = 1` for every preset, so it is negligible). For `s`
//! finished answers summed ([`SumPoint::PostCompress`], the negative control)
//! every term scales with `s`: the variances of both terms and the rounding
//! bound.
//!
//! # Invariants
//!
//! - `s = 1` reproduces the logarithm of the vendored `Respire::params_error_rate_estimate`
//!   exactly (`tests/sum_before_compress.rs`).
//! - The study's `log2 δ` of every preset and mode reproduce within 0.1 bit
//!   (the presets module and its test, `tests/presets.rs`, are phase 2).
//!
//! # Related files
//!
//! `respire/scheme.rs` (`params_error_rate_estimate`),
//! `tests/sum_before_compress.rs`, `docs/math/lemma-rlwe-respire.md`.

use std::f64::consts::PI;

use crate::respire::math::utils::ceil_log;
use crate::respire::scheme::RespireParamsExpanded;

/// Target failure probability exponent: `log2 δ ≤ −40`.
pub const TARGET_LOG2_DELTA: f64 = -40.0;

/// Where `s` answers are summed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SumPoint {
    /// Before Compress (the merge): one Compress.
    PreCompress,
    /// After it (negative control): `s` Compresses.
    PostCompress,
}

/// The terms of the estimate for one answer (`s = 1`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Terms {
    /// `e_pre`: the pre-Compress variance of one answer (square subgaussian widths).
    pub pre: f64,
    /// `e_subg_pre` for one answer: `8·e_pre·(Q3/Q1)²`.
    pub subg_pre: f64,
    /// `e_subg_gad`: the Compress key-switch term.
    pub subg_gadget: f64,
    /// `e_round` for one answer (the wrap term is added per summed answer).
    pub round: f64,
    /// The first-dimension term of `e_pre`.
    pub first_dim: f64,
}

fn gadget_factor(t: usize, z: u64) -> f64 {
    assert!(z >= 2);
    let z_factor = match z {
        // With probability <= 2^(-48.421), a random binary gadget has <= 1200 ones.
        2 => 1200_f64 / 2048_f64,
        _ => ((z / 2) as f64).powi(2),
    };
    (t as f64) * z_factor
}

/// The variance terms of one answer under `p` (the first
/// dimension counts `DIM1` real rows).
pub fn terms(p: &RespireParamsExpanded) -> Terms {
    let d1 = p.D1 as f64;
    let sq = |millionths: u64| (millionths as f64 / 1_000_000_f64).powi(2);
    let ew = sq(p.ERROR_WIDTH_MILLIONTHS);
    let ewv = sq(p.ERROR_WIDTH_VEC_MILLIONTHS);
    let ews = sq(p.ERROR_WIDTH_COMPRESS_MILLIONTHS);
    let swv = sq(p.SECRET_WIDTH_VEC_MILLIONTHS);
    let sb = (p.SECRET_BOUND as f64).powi(2);
    let log_d = ceil_log(2, p.D1 as u64);
    let nu3 = ceil_log(2, (p.D1 / p.D3) as u64);
    let prr = p.D2 / p.D3;

    let select = |e_gsw: f64, e_reg: f64, depth: usize| {
        e_reg + (depth as f64) * 2_f64 * d1 * gadget_factor(p.T_GSW, p.Z_GSW) * e_gsw
    };
    let proj = |e: f64, t: usize, z: u64, depth: usize| {
        let ct = (4usize.pow(depth as u32) - 1) / 3;
        e + ct as f64 * d1 * gadget_factor(t, z) * ew
    };

    // Query expansion.
    let e_reg = proj(ew, p.T_PROJ_SHORT, p.Z_PROJ_SHORT, log_d);
    let e_gsw_raw = proj(ew, p.T_PROJ_LONG, p.Z_PROJ_LONG, log_d);
    let e_gsw =
        d1 * e_gsw_raw * sb + 2_f64 * d1 * gadget_factor(p.T_RLWE_TO_GSW, p.Z_RLWE_TO_GSW) * ew;
    // First dimension, fold, rotate.
    let first_dim = (p.DIM1 as f64) * d1 * ((p.P / 2) as f64).powi(2) * e_reg;
    let e_fold = select(e_gsw, first_dim, p.NU2);
    let e_rot = select(e_gsw, e_fold, nu3);
    // Projection and packing.
    let e_proj = proj(0_f64, p.T_PROJ_LONG, p.Z_PROJ_LONG, nu3);
    let ring_records = p.BATCH_SIZE.min(prr);
    let e_pack_ring = e_rot + e_proj * ring_records as f64;
    let vec_elems = p.BATCH_SIZE.div_ceil(prr).min(p.N_VEC);
    let e_pre =
        e_pack_ring + vec_elems as f64 * d1 * gadget_factor(p.T_VECTORIZE, p.Z_VECTORIZE) * ewv;

    let q1 = p.Q1 as f64;
    let q2 = p.Q2 as f64;
    let q3 = p.Q3 as f64;
    let subg_pre = 8_f64 * e_pre * q3.powi(2) / q1.powi(2);
    let subg_gadget = q3.powi(2) / (4_f64 * q2.powi(2))
        * (d1 * swv + 4_f64 * d1 * gadget_factor(p.T_COMPRESS, p.Z_COMPRESS) * ews);
    let round = (2_f64 + q3 / q1 * (p.Q1 % p.P) as f64) / 2_f64;
    Terms {
        pre: e_pre,
        subg_pre,
        subg_gadget,
        round,
        first_dim,
    }
}

/// `log2` of the failure probability of the merged answer when `summed`
/// answers are added at `point` (`summed = 1` is a plain answer).
///
/// The result is a union bound over the `D3` decoded coefficients, as in
/// Respire's analysis; it is `> 0` (vacuous) when the rounding bound alone reaches
/// the decoding threshold.
pub fn log2_failure(p: &RespireParamsExpanded, summed: u32, point: SumPoint) -> f64 {
    let s = f64::from(summed.max(1));
    let t = terms(p);
    let q1 = p.Q1 as f64;
    let q3 = p.Q3 as f64;
    let wrap = q3 / q1 * (p.Q1 % p.P) as f64;
    let (subg, round) = match point {
        // One Compress: the pre-Compress variance adds, the rest appears once.
        SumPoint::PreCompress => (s * t.subg_pre + t.subg_gadget, (2_f64 + s * wrap) / 2_f64),
        // `s` Compresses: both variances and the rounding bound add.
        SumPoint::PostCompress => (s * (t.subg_pre + t.subg_gadget), s * t.round),
    };
    // The rounding bound alone may already exceed the threshold `Q3/(2p)`; the tail bound
    // is then vacuous (the formula squares the margin, so a negative one must not count as
    // a positive margin): `log2 δ = log2(2·D3) > 0`.
    let arg = (0.5_f64 * (p.Q3 / p.P) as f64 - round).max(0.0);
    (2_f64 * p.D3 as f64).log2() - PI * arg * arg / subg / std::f64::consts::LN_2
}

/// `true` if `log2_failure` meets the `2^-40` target.
pub fn meets_target(p: &RespireParamsExpanded, summed: u32, point: SumPoint) -> bool {
    log2_failure(p, summed, point) <= TARGET_LOG2_DELTA
}

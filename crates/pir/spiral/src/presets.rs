//! The named configurations of [`SpiralPir`]: all of them in this one file.
//!
//! **The lattice is not a preset.** Every configuration runs on the crate's lattice, [`LATTICE`](crate::params::LATTICE):
//! ring degree `d = 4096`, `q = 268369921 * 249561089` (about `2^56`), error width 6.4 and the sparse ternary secret.
//! P14 chose it for the 128-bit yardstick of P10: 244.8 bits by the full lattice estimator (`lattice-estimator`
//! `7d59f86`, MATZOV cost model), where the Blyss ring `d = 2048` is 118.3. The price is a query and an answer twice as
//! large as at `d = 2048`.
//!
//! **PROVISIONAL.** The gadgets, `kappa`, `nu2` and `q2_bits` below come from the parameter study `P-SPIRAL-study.md`
//! (the search of its family F1 at `N = 10^6` cells, `f = 64`, one database, `full` mode, objective: modelled
//! single-thread server time), **re-derived under the exact gadget digit** (see below). They are not the sets of the
//! `interleaved-bff-pir` repository, whose presets are for `d = 2048` and fail the correctness bound at `d = 4096`.
//!
//! **Bounds.** Both bounds of `plan` use the digit the vendored gadget uses, `2^(floor(q_bits / t) + 1)`
//! ([`noise::base`](crate::noise::base)); the vendored estimator and the first search of the study took
//! `2^ceil(q_bits / t)`, one bit less whenever `t` divides `ceil(log2 q) = 56`, and its sets
//! (`L256 = 7/3/4/20`, `L1024 = 8/3/6/20`, `q2` of 19 bits; paper bounds `-60.6` and `-43.6` with the short digit)
//! come out at paper `-4.1` / `-1.0` and `x32` `-34.1` / `-21.1` with the real one, above `2^-40`. Each preset
//! satisfies `max(paper, alt) <= 2^-40` at `N = 10^6` (`tests/bounds.rs`).
//!
//! In each set `n`, `kappa`, `q2_bits` and the four gadget lengths are the preset's; `dim0` is `1024`, the template's
//! largest first dimension (half of what the ring admits, `2 dim0 - 1 < 4096`, `SpiralConfig::validate`: the study's
//! choice; `plan` resolves `dim0` and `nu2` from the database), so the template serves every database up to
//! `1024 * 2^nu2` items. The failure bound is computed per shape by `plan`, and the PIR does not enforce a
//! target: a caller that needs `2^-40` reads `Plan::bounds`.

use crate::SpiralPir;
use crate::params::SpiralConfig;
use keyword_pir_core::Limits;

/// Allocation ceiling for the named configurations, in `u32` words: the largest paper database (`L1024` at
/// `N = 10^6`, about 13.6 GiB) is above `Limits::DEFAULT`.
pub const NAMED_LIMITS: Limits = Limits {
    max_buffer_words: 1 << 35,
};

/// Cells of 256 bytes: `n = 2`, `kappa = 4`, gadgets 8/3/5/20, `q2` of 19 bits, `nu2 = 6`. `w = 528` elements per
/// cell (`ceil((64 + 8 * 256) / kappa) = 528`), `Lambda = 31` cells per item; at `N = 10^6`: 32259 items,
/// `dim0 = 505`, query 32800 B, answer 31744 B, upload 6.5 MiB, bounds paper `-60.2`, `x32` `-152.7`.
///
/// The study's `dualx` search (exact digit, objective modelled server time) has this set on its Pareto front at 2.74 s
/// against 2.68 s for its optimum (`kappa = 5`, 9/3/5/20: paper `-43.3`, answer 33792 B). This one has the smaller
/// answer and a paper margin of 20 bits instead of 3.
pub const L256: SpiralConfig = SpiralConfig {
    n: 2,
    kappa: 4,
    dim0: 1024,
    nu2: 6,
    t_gsw: 8,
    t_conv: 3,
    t_exp_left: 5,
    t_exp_right: 20,
    q2_bits: 19,
};

/// Cells of 1024 bytes: `n = 2`, `kappa = 5`, gadgets 9/3/6/32, `q2` of 19 bits, `nu2 = 7`. `w = 1652` elements per
/// cell (`ceil((64 + 8 * 1024) / kappa)`), `Lambda = 9` cells per item; at `N = 10^6`: 111112 items, `dim0 = 869`,
/// query 32800 B, answer 33792 B, upload 9.6 MiB, bounds paper `-97.5`, `x32` `-103.8`.
///
/// The study's `dualx` search has this set on its Pareto front at 6.88 s against 6.74 s for its optimum (9/3/6/20,
/// `q2` of 22 bits: paper `-40.3`, answer 36864 B, upload 7.0 MiB): 2 % slower, a 3 KB smaller answer, a 57-bit larger
/// margin and 2.7 MiB more one-time upload.
pub const L1024: SpiralConfig = SpiralConfig {
    n: 2,
    kappa: 5,
    dim0: 1024,
    nu2: 7,
    t_gsw: 9,
    t_conv: 3,
    t_exp_left: 6,
    t_exp_right: 32,
    q2_bits: 19,
};

/// The conformance set (see [`SpiralPir::tiny`]): `n = 1`, `kappa = 8`, `nu2 = 2`, `dim0 = 128`, gadgets
/// 15/3/7/15, `q2` of 22 bits. A choice of this crate, not a study set: of a grid of gadget lengths 3..=24 (3..=40 for
/// the right expansion) and `q2` of 16..=22 bits, the set with the fewest evaluation-key polynomials (155) whose two
/// bounds are both below `2^-60` at the template shape (the smaller shapes the suites reach have less noise), then
/// the largest `q2` (paper `-90.8`, `x32` `-226.6`; `tests/bounds.rs`).
pub const TINY: SpiralConfig = SpiralConfig {
    n: 1,
    kappa: 8,
    dim0: 128,
    nu2: 2,
    t_gsw: 15,
    t_conv: 3,
    t_exp_left: 7,
    t_exp_right: 15,
    q2_bits: 22,
};

pub(crate) fn tiny() -> SpiralPir {
    // `TINY` is a constant that `tests/bounds.rs` validates.
    SpiralPir::new(TINY).expect("invariant: TINY is a valid configuration")
}

impl SpiralPir {
    /// Cells of 256 bytes at `kappa = 4` (the provisional [`L256`] set), with [`NAMED_LIMITS`].
    #[must_use]
    pub fn l256() -> Self {
        SpiralPir::new(L256)
            .expect("invariant: L256 is a valid configuration")
            .with_limits(NAMED_LIMITS)
    }

    /// Cells of 1024 bytes at `kappa = 5` (the provisional [`L1024`] set), with [`NAMED_LIMITS`].
    #[must_use]
    pub fn l1024() -> Self {
        SpiralPir::new(L1024)
            .expect("invariant: L1024 is a valid configuration")
            .with_limits(NAMED_LIMITS)
    }
}

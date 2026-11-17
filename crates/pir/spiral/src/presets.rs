//! The named configurations of [`SpiralPir`]: all of them in this one file.
//!
//! **PROVISIONAL.** The parameter sets come from the parameter study of the author's `interleaved-bff-pir`
//! repository (`crates/ibff-spiral/src/presets.rs` @ `7e440a7`, the `d = 3` presets, which the study chose for
//! `m = 10^6` keys, `f = 64` and a Spiral answer per probe) and are taken here for the `full` mode, one
//! database and not partitions. The lead may change the default parameters after the security ruling P10;
//! nothing else in the crate names a number from this file.
//!
//! In each set `n`, `kappa`, `q2_bits` and the four gadget lengths are the preset's; the fold dimension `nu2` is
//! the preset's `full` mode (`ModeShape::nu2`, as built); `dim0` is the ring capacity `1024` (the largest first
//! dimension the packed query admits, `2 dim0 - 1 < 2048`, `SpiralConfig::validate`), so the template serves
//! every database up to `1024 * 2^nu2` items. The failure bound is computed per shape by `plan`, and the PIR
//! does not enforce a target: a caller that needs `2^-40` reads `Plan::bounds`.

use crate::SpiralPir;
use crate::params::SpiralConfig;
use keyword_pir_core::Limits;

/// Allocation ceiling for the named configurations, in `u32` words: the largest paper database (`l1024-d3`
/// `full`, about 11.5 GiB) is above `Limits::DEFAULT` (`PRESET_LIMITS` of the source's `presets.rs`).
pub const NAMED_LIMITS: Limits = Limits {
    max_buffer_words: 1 << 35,
};

/// Cells of 256 bytes (`spiral-l256-d3`: source `presets.rs:337-352`, `n = 2`, `kappa = 7`, gadgets 8/4/8/28,
/// `q2` of 19 bits; `full` mode `nu2 = 6`, `presets.rs:405-406`). `Lambda = 27` cells of 302 elements per item.
/// This set is the source's re-optimisation under the real constraints, not the study's own.
pub const L256: SpiralConfig = SpiralConfig {
    n: 2,
    kappa: 7,
    dim0: 1024,
    nu2: 6,
    t_gsw: 8,
    t_conv: 4,
    t_exp_left: 8,
    t_exp_right: 28,
    q2_bits: 19,
};

/// Cells of 1024 bytes (`spiral-l1024-d3`: source `presets.rs:527-542`, `n = 2`, `kappa = 7`, gadgets
/// 8/5/8/56, `q2` of 25 bits; `full` mode as built `nu2 = 8`, `presets.rs:594-595`: the study's `nu2 = 7` would
/// need `dim0 = 1472 > 1024`). `Lambda = 6` cells of 1180 elements per item.
pub const L1024: SpiralConfig = SpiralConfig {
    n: 2,
    kappa: 7,
    dim0: 1024,
    nu2: 8,
    t_gsw: 8,
    t_conv: 5,
    t_exp_left: 8,
    t_exp_right: 56,
    q2_bits: 25,
};

/// The conformance set (see [`SpiralPir::tiny`]): the vendored `FAST_SPEC` family at `n = 1`, `kappa = 8`,
/// gadgets 8/4/8/28 (the `t_exp_right` of the study's `l256` sets), `q2` of 20 bits, `nu2 = 2`, `dim0 = 128`.
/// A choice of this crate, not a study set: it is the smallest that keeps the paper-conservative bound far below
/// `2^-30` (about `2^-104`; `tests/bounds.rs`).
pub const TINY: SpiralConfig = SpiralConfig {
    n: 1,
    kappa: 8,
    dim0: 128,
    nu2: 2,
    t_gsw: 8,
    t_conv: 4,
    t_exp_left: 8,
    t_exp_right: 28,
    q2_bits: 20,
};

pub(crate) fn tiny() -> SpiralPir {
    // `TINY` is a constant that `tests/bounds.rs` validates.
    SpiralPir::new(TINY).expect("invariant: TINY is a valid configuration")
}

impl SpiralPir {
    /// Cells of 256 bytes at `kappa = 7` (the provisional [`L256`] set), with [`NAMED_LIMITS`].
    #[must_use]
    pub fn l256() -> Self {
        SpiralPir::new(L256)
            .expect("invariant: L256 is a valid configuration")
            .with_limits(NAMED_LIMITS)
    }

    /// Cells of 1024 bytes at `kappa = 7` (the provisional [`L1024`] set), with [`NAMED_LIMITS`].
    #[must_use]
    pub fn l1024() -> Self {
        SpiralPir::new(L1024)
            .expect("invariant: L1024 is a valid configuration")
            .with_limits(NAMED_LIMITS)
    }
}

// PORTED-FROM: interleaved-bff-pir crates/ibff-spiral/src/params.rs @ 7e440a716e416635608548d506045081bfbf953b (Apache-2.0)
// Changed: `ibff_pir::Limits` and `SpiralError` become `keyword_pir_core::{Limits, Error, Result}`: `InvalidParams` -> `Error::invalid`, the allocation bound is `Error::TooLarge` (`Limits::check`); the docs no longer name `backend.rs` and `presets.rs`. Phase 2: the range checks of `SpiralParams::with_limits` move into the new `SpiralConfig::validate` (same checks, same messages; the `2^g <= 2048` check uses the closed form `layout::g` instead of the parameter object), so that the wrapper validates a configuration without building a parameter object.

//! `SpiralConfig` / `SpiralParams` — the validated Spiral parameter set the
//! `AdditivePir` implementation runs on.
//!
//! # Purpose
//!
//! Spiral's parameters are the ring `(d = 2048, q ≈ 2^56)` and noise width
//! of the Blyss version (fixed here: security is the published one), plus
//! the knobs a deployment tunes: the item shape `n` (an item is `n²`
//! polynomials), the plaintext modulus `p = 2^κ`, the database shape
//! `(dim0, ν2)`, the gadget lengths `(t_gsw, t_conv, t_exp_left,
//! t_exp_right)` and the response modulus `q2` (`q2_bits`). [`SpiralConfig`]
//! is that tuple; [`SpiralParams::new`] validates it and builds the vendored
//! parameter object once.
//!
//! # Design
//!
//! - **One database shape per parameter set.** All databases of a batch share
//!   `(dim0, ν2)`: a database holds `dim0 · 2^ν2` items, a *free first
//!   dimension* with `dim0 ≤ 2^ν1`, `ν1 = ⌈log2 dim0⌉`; the
//!   record matrix may have fewer rows (zero items are added) but not more.
//! - **Item layout.** An item has `n² · 2048` coefficients over `Z_p`: the
//!   coefficient `t = 2048·τ + z` of a record row is coefficient `z` of the
//!   polynomial of sub-database ("trial") `τ = r·n + c` (row-major over the
//!   `n × n` polynomial matrix the decode returns). A record of `width ≤
//!   n² · 2048` cells is stored at coefficients `0..width`; the rest are zero.
//! - **Packing capacity.** The query packs the first-dimension one-hot
//!   vector into the even coefficients and the fold bits into the odd ones of
//!   one ring element, so `2·dim0 − 1 < 2048` and `2 · t_gsw · ν2 ≤ 2048`
//!   (`g ≤ 11`); [`SpiralParams::new`] rejects anything larger
//!   ([`Error::InvalidParams`]).
//! - **No noise check here.** Whether a parameter set decrypts correctly for
//!   `d` summed answers is the job of `noise.rs`.
//!
//! # Invariants
//!
//! - `p = 2^κ`; `instances = 1`; `version = 0`; queries are expanded
//!   server-side (the only mode the vendored code keeps).
//! - Every size is validated against the allocation bound before any buffer
//!   is built.
//!
//! # Related files
//!
//! `db.rs`, `noise.rs`; `spiral/params.rs` (the vendored parameter object). The
//! `IndexPir` wrapper that consumes it is `SpiralPir` (`pir.rs`).

use keyword_pir_core::{Error, Limits, Result};

use crate::spiral::arith::log2_ceil_usize;
use crate::spiral::params::{MIN_Q2_BITS, Params};
use crate::spiral::util::{ParamSpec, params_from_spec};

/// Ring degree of the Blyss version of Spiral.
pub const POLY_LEN: usize = 2048;

/// The tunable part of a Spiral parameter set; see the module docs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SpiralConfig {
    /// `n`: an item is `n²` polynomials (`1..=4`; the paper uses 1 and 2).
    pub n: u32,
    /// `κ`: the plaintext modulus is `p = 2^κ` (`1..=16`).
    pub kappa: u32,
    /// Real first-dimension rows `dim0 ≥ 1` (the database has
    /// `dim0 · 2^nu2` items).
    pub dim0: u32,
    /// `ν2`: the fold dimension has `2^nu2` entries.
    pub nu2: u32,
    /// Gadget length of the GSW (fold) ciphertexts.
    pub t_gsw: u32,
    /// Gadget length of the conversion / packing keys.
    pub t_conv: u32,
    /// Gadget length of the left expansion keys (first-dimension bits).
    pub t_exp_left: u32,
    /// Gadget length of the right expansion keys (fold bits).
    pub t_exp_right: u32,
    /// Bits of the response modulus `q2` (`14..=36`).
    pub q2_bits: u32,
}

impl SpiralConfig {
    /// Check every field against its range and the packed query against the ring: the checks of
    /// [`SpiralParams::new`] that need no parameter object and no allocation.
    ///
    /// # Errors
    ///
    /// [`Error::InvalidParams`] for a dimension or gadget out of range or a packed query that does
    /// not fit one ring element (`2^g > 2048`).
    pub fn validate(&self) -> Result<()> {
        let bad = |what: &'static str| Err(Error::invalid(what));
        if !(1..=4).contains(&self.n) {
            return bad("n must be in 1..=4");
        }
        if !(1..=16).contains(&self.kappa) {
            return bad("kappa must be in 1..=16");
        }
        if self.dim0 == 0 {
            return bad("dim0 must be positive");
        }
        if self.nu2 > 24 {
            return bad("nu2 must be at most 24");
        }
        let gadgets = [self.t_gsw, self.t_conv, self.t_exp_left, self.t_exp_right];
        if gadgets.iter().any(|&t| !(1..=56).contains(&t)) {
            return bad("every gadget length must be in 1..=56");
        }
        if !(MIN_Q2_BITS as u32..=36).contains(&self.q2_bits) {
            return bad("q2_bits must be in 14..=36");
        }
        if crate::layout::g(self) > POLY_LEN.ilog2() as usize {
            return bad("the packed query does not fit in one ring element (2^g > 2048)");
        }
        Ok(())
    }

    /// The number of items of a database: `dim0 · 2^nu2`.
    pub fn num_items(&self) -> u64 {
        u64::from(self.dim0) << self.nu2
    }

    /// The number of `Z_p` coefficients of an item: `n² · 2048`.
    pub fn item_coefficients(&self) -> u64 {
        u64::from(self.n) * u64::from(self.n) * POLY_LEN as u64
    }
}

/// A validated Spiral parameter set (cheap to clone).
#[derive(Clone, Debug, PartialEq)]
pub struct SpiralParams {
    config: SpiralConfig,
    inner: Params,
    limits: Limits,
}

impl SpiralParams {
    /// Validate `config` and build the vendored parameter object, with the
    /// default allocation limit.
    ///
    /// # Errors
    ///
    /// [`Error::InvalidParams`] for a dimension or gadget out of range
    /// or a packed query that does not fit the ring;
    /// [`Error::TooLarge`] if the database would exceed the allocation
    /// bound.
    pub fn new(config: SpiralConfig) -> Result<Self> {
        Self::with_limits(config, Limits::DEFAULT)
    }

    /// As [`SpiralParams::new`], with an explicit allocation limit (in `u32`
    /// words; a database of `W` `u64` words counts as `2W`).
    ///
    /// # Errors
    ///
    /// As [`SpiralParams::new`].
    pub fn with_limits(config: SpiralConfig, limits: Limits) -> Result<Self> {
        config.validate()?;

        let nu1 = log2_ceil_usize(config.dim0 as usize);
        let kappa = config.kappa;
        // `db_item_size` in bytes: n² · 2048 coefficients of κ bits.
        let db_item_size = (config.item_coefficients() * u64::from(kappa) / 8) as usize;
        let p2 = params_from_spec(&ParamSpec {
            n: config.n as usize,
            nu_1: nu1,
            nu_2: config.nu2 as usize,
            p: 1u64 << kappa,
            q2_bits: u64::from(config.q2_bits),
            t_gsw: config.t_gsw as usize,
            t_conv: config.t_conv as usize,
            t_exp_left: config.t_exp_left as usize,
            t_exp_right: config.t_exp_right as usize,
            instances: 1,
            db_item_size,
        });
        let inner = p2
            .with_dim0(config.dim0 as usize)
            .ok_or_else(|| Error::invalid("dim0 and nu_1 are inconsistent"))?;
        // `validate` checked `2^g <= 2048` from the configuration (`layout::g`); the parameter object agrees.
        debug_assert_eq!(inner.g(), crate::layout::g(&config));
        let words = u128::from(config.num_items()) * u128::from(config.item_coefficients()) * 2; // u64 words counted as two u32 words
        let words = u64::try_from(words).unwrap_or(u64::MAX);
        limits.check("spiral database", words)?;
        Ok(Self {
            config,
            inner,
            limits,
        })
    }

    /// The configuration this parameter set was built from.
    pub fn config(&self) -> &SpiralConfig {
        &self.config
    }

    /// The vendored parameter object.
    pub fn vendored(&self) -> &Params {
        &self.inner
    }

    /// The allocation limit used for databases.
    pub fn limits(&self) -> &Limits {
        &self.limits
    }

    /// `p = 2^κ`.
    pub fn plaintext_modulus(&self) -> u32 {
        1u32 << self.config.kappa
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg() -> SpiralConfig {
        SpiralConfig {
            n: 2,
            kappa: 5,
            dim0: 100,
            nu2: 3,
            t_gsw: 7,
            t_conv: 3,
            t_exp_left: 4,
            t_exp_right: 8,
            q2_bits: 19,
        }
    }

    #[test]
    fn accepts_a_free_first_dimension_and_derives_the_shape() {
        let p = SpiralParams::new(cfg()).unwrap();
        let v = p.vendored();
        assert_eq!((v.dim0, v.db_dim_1, v.db_dim_2), (100, 7, 3));
        assert_eq!(v.num_items(), 800);
        assert_eq!(p.plaintext_modulus(), 32);
        assert_eq!(v.item_size(), 2 * 2 * 2048 * 5 / 8);
        assert_eq!(v.modp_words_per_chunk(), 2048);
    }

    #[test]
    fn rejects_out_of_range_parameters() {
        let mut bad = vec![];
        for f in [
            |c: &mut SpiralConfig| c.n = 0,
            |c: &mut SpiralConfig| c.n = 5,
            |c: &mut SpiralConfig| c.kappa = 0,
            |c: &mut SpiralConfig| c.kappa = 17,
            |c: &mut SpiralConfig| c.dim0 = 0,
            |c: &mut SpiralConfig| c.t_gsw = 0,
            |c: &mut SpiralConfig| c.t_exp_right = 57,
            |c: &mut SpiralConfig| c.q2_bits = 13,
            |c: &mut SpiralConfig| c.q2_bits = 37,
            // 2 * dim0 - 1 does not fit the ring: dim0 > 1024.
            |c: &mut SpiralConfig| c.dim0 = 1025,
            // 2 * t_gsw * nu2 does not fit: 56 * 24 > 1024.
            |c: &mut SpiralConfig| {
                c.t_gsw = 56;
                c.nu2 = 24;
            },
        ] {
            let mut c = cfg();
            f(&mut c);
            bad.push(c);
        }
        for c in bad {
            assert!(
                matches!(SpiralParams::new(c), Err(Error::InvalidParams { .. })),
                "{c:?}"
            );
        }
    }

    #[test]
    fn the_allocation_bound_is_checked_before_anything_is_built() {
        let mut c = cfg();
        c.dim0 = 1024;
        c.nu2 = 20; // 2^30 items
        let err = SpiralParams::with_limits(c, Limits::DEFAULT).unwrap_err();
        assert!(matches!(err, Error::TooLarge { .. }));
    }
}

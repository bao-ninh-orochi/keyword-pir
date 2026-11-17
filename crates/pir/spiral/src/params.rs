// PORTED-FROM: interleaved-bff-pir crates/ibff-spiral/src/params.rs @ 7e440a716e416635608548d506045081bfbf953b (Apache-2.0)
// Changed: `ibff_pir::Limits` and `SpiralError` become `keyword_pir_core::{Limits, Error, Result}`: `InvalidParams` -> `Error::invalid`, the allocation bound is `Error::TooLarge` (`Limits::check`); the docs no longer name `backend.rs` and `presets.rs`. Phase 2: the range checks of `SpiralParams::with_limits` move into the new `SpiralConfig::validate` (same checks, same messages; the `2^g <= 2048` check uses the closed form `layout::g` instead of the parameter object), so that the wrapper validates a configuration without building a parameter object. P14: the lattice is the crate constant `LATTICE` (ring degree 4096 instead of 2048, the moduli, the error width and the secret weight unchanged); `POLY_LEN` is its ring degree, the packing limit, the item size and the `2^g` check follow it, and `q2_bits` is validated against `Q2_VALUES` (`MIN_Q2_BITS..=MAX_Q2_BITS`, the sizes that have a prime `q2 = 1 mod 2d`).

//! `SpiralConfig` / `SpiralParams` — the validated Spiral parameter set the
//! `AdditivePir` implementation runs on.
//!
//! # Purpose
//!
//! Spiral's lattice is the crate constant [`LATTICE`]: the ring `(d = 4096, q ≈ 2^56)`, the error
//! width of the Blyss version and its sparse ternary secret (P10, P14: 244.8 bits by the full lattice
//! estimator; the Blyss ring `d = 2048` is 118.3 bits), plus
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
//! - **Item layout.** An item has `n² · 4096` coefficients over `Z_p`: the
//!   coefficient `t = 4096·τ + z` of a record row is coefficient `z` of the
//!   polynomial of sub-database ("trial") `τ = r·n + c` (row-major over the
//!   `n × n` polynomial matrix the decode returns). A record of `width ≤
//!   n² · 4096` cells is stored at coefficients `0..width`; the rest are zero.
//! - **Packing capacity.** The query packs the first-dimension one-hot
//!   vector into the even coefficients and the fold bits into the odd ones of
//!   one ring element, so `2·dim0 − 1 < 4096` and `2 · t_gsw · ν2 ≤ 4096`
//!   (`g ≤ 12`); [`SpiralParams::new`] rejects anything larger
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
use crate::spiral::client::HAMMING_WEIGHT;
use crate::spiral::params::{MAX_Q2_BITS, MIN_Q2_BITS, Params};
use crate::spiral::util::{ParamSpec, params_from_spec};

/// The RLWE lattice of this crate: every constant that fixes the hardness of the scheme. It is a crate constant,
/// not a field of [`SpiralConfig`], so that the `Wire` decoders (`wire.rs`), which cannot see a configuration,
/// stay context-free and the `Public` format carries no lattice field.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lattice {
    /// Ring degree `d` of `Z_q[x] / (x^d + 1)`.
    pub ring_degree: usize,
    /// The two NTT primes of `q` (both `= 1 mod 2d`, below `2^32`).
    pub moduli: [u64; 2],
    /// Width `s` of the discrete Gaussian error (`std = s / sqrt(2 pi)`).
    pub error_width: f64,
    /// The secret has this many `+1` and this many `-1` coefficients per polynomial, the rest `0`.
    pub hamming_weight: usize,
}

impl Lattice {
    /// `q`, the product of the two moduli.
    pub const fn modulus(&self) -> u64 {
        self.moduli[0] * self.moduli[1]
    }

    /// `ceil(log2 q)`: the vendored `modulus_log2`, which sets the gadget digit width (`gadget::get_bits_per`).
    pub const fn modulus_bits(&self) -> u32 {
        u64::BITS - (self.modulus() - 1).leading_zeros()
    }
}

/// The lattice of every `SpiralPir`: `d = 4096`, `q = 268369921 * 249561089` (about `2^56`; both primes are
/// `= 1 mod 8192`, so the NTT of degree 4096 exists), error width 6.4 and the sparse ternary secret of weight
/// `256 + 256`. P14 chose it over the Blyss ring `d = 2048`, whose full-estimator security is 118.3 bits; at
/// `d = 4096` the same `q`, error and secret give 244.81 bits (`reports/S0-security.md` 5.1, row
/// `v_sp_ii_d4096_sp256`, lattice-estimator `7d59f86`, MATZOV cost model). The price is a query and an answer twice
/// as large.
pub const LATTICE: Lattice = Lattice {
    ring_degree: 4096,
    moduli: [268_369_921, 249_561_089],
    error_width: 6.4,
    hamming_weight: HAMMING_WEIGHT,
};

/// Ring degree of the crate's lattice ([`LATTICE`]).
pub const POLY_LEN: usize = LATTICE.ring_degree;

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
    /// Bits of the response modulus `q2` (`16..=30`: the sizes with a prime `q2 = 1 mod 8192` that the NTT can run,
    /// `Q2_VALUES`).
    pub q2_bits: u32,
}

impl SpiralConfig {
    /// Check every field against its range and the packed query against the ring: the checks of
    /// [`SpiralParams::new`] that need no parameter object and no allocation.
    ///
    /// # Errors
    ///
    /// [`Error::InvalidParams`] for a dimension or gadget out of range or a packed query that does
    /// not fit one ring element (`2^g >` the ring degree).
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
        if !(MIN_Q2_BITS as u32..=MAX_Q2_BITS as u32).contains(&self.q2_bits) {
            return bad("q2_bits must be in 16..=30");
        }
        if crate::layout::g(self) > POLY_LEN.ilog2() as usize {
            return bad("the packed query does not fit in one ring element (2^g > ring degree)");
        }
        Ok(())
    }

    /// The number of items of a database: `dim0 · 2^nu2`.
    pub fn num_items(&self) -> u64 {
        u64::from(self.dim0) << self.nu2
    }

    /// The number of `Z_p` coefficients of an item: `n² · 4096`.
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
        // `db_item_size` in bytes: n² · 4096 coefficients of κ bits.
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
        // `validate` checked `2^g <= 4096` from the configuration (`layout::g`); the parameter object agrees.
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
        assert_eq!(v.item_size(), 2 * 2 * 4096 * 5 / 8);
        assert_eq!(v.modp_words_per_chunk(), 4096);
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
            // No prime `q2 = 1 mod 8192` below 2^15, and the NTT cannot run a `q2` of 31 bits or more.
            |c: &mut SpiralConfig| c.q2_bits = 13,
            |c: &mut SpiralConfig| c.q2_bits = 15,
            |c: &mut SpiralConfig| c.q2_bits = 31,
            |c: &mut SpiralConfig| c.q2_bits = 37,
            // 2 * dim0 - 1 does not fit the ring: dim0 > 2048.
            |c: &mut SpiralConfig| c.dim0 = 2049,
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

    /// The packing limit at `d = 4096`: `dim0 = 2048` is the largest first dimension (`g = 12`); `2 t_gsw nu2` is
    /// at most `2 * 56 * 24 = 2688`, so the fold bits always fit.
    #[test]
    fn the_packing_limit_is_the_ring_degree() {
        let mut c = cfg();
        c.dim0 = 2048;
        c.nu2 = 1;
        assert_eq!(crate::layout::g(&c), 12);
        SpiralParams::new(c).unwrap();
        c.dim0 = 2049;
        assert!(SpiralParams::new(c).is_err());
        c.dim0 = 100;
        (c.t_gsw, c.nu2) = (56, 24);
        assert_eq!(crate::layout::g(&c), 12);
        c.validate().unwrap();
        assert_eq!(c.item_coefficients(), 4 * 4096);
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

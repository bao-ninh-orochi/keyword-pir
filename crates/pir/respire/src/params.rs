// PORTED-FROM: interleaved-bff-pir crates/ibff-respire/src/params.rs @ 7e440a716e416635608548d506045081bfbf953b (Apache-2.0)
// Changed: `ibff_pir::Limits` becomes `keyword_pir_core::Limits`; `check_shape` returns `keyword_pir_core::Error`
//   (`InvalidParams`) instead of `RespireError`. Module docs: the references to `backend.rs` and `presets.rs`
//   (phase 2) are removed. The numbers, the checks and `ShapeInfo` are unchanged.

//! `RespireConfig` and `ShapeInfo` — what a Respire instance is besides its type.
//!
//! # Purpose
//!
//! The vendored Respire fixes everything in the *type*: the ring dimensions,
//! moduli, gadget lengths and the database shape `(DIM1, ν2)` are `const`
//! generic parameters of `RespireImpl` (see `respire/scheme.rs`). So the
//! runtime parameter object of the `AdditivePir` implementation only carries
//! what the type cannot: the allocation ceiling. [`ShapeInfo`] reads the
//! numbers of a shape back out of the type, and [`check_shape`] rejects the
//! shapes this backend cannot drive.
//!
//! # Design
//!
//! - **One type per shape.** Two shapes of the same parameter set (for
//!   instance `DIM1 = 368` and `DIM1 = 552`) are two types; the keyword layer
//!   picks the type by preset and mode (the registry is phase 2).
//! - **What the backend supports.** One record per query and one ring element
//!   per response (`BATCH_SIZE = N_VEC = 1`): the merge adds whole answers, it
//!   does not use Respire's batch packing. `D3 | D1` with a power-of-two
//!   quotient (the rotation dimension `ν3 = log2(D1 / D3)`), `D3 | D2 | D1`,
//!   `1 ≤ DIM1 ≤ D1` (the first-dimension one-hot of a query lives in one ring
//!   element), `(ν2 + ν3)·T_GSW ≤ D1` (the same for the fold/rotate bits),
//!   `p` a power of two dividing `Q3`.
//!
//! # Related files
//!
//! `respire/scheme.rs`; the `IndexPir` wrapper (phase 2) calls `check_shape` from `setup`.

use keyword_pir_core::{Error, Limits};

use crate::respire::scheme::Respire;

/// The runtime part of a Respire instance: the allocation ceiling for the
/// preprocessed database.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RespireConfig {
    /// Ceiling on the database buffer, in `u32` words (a database of `W`
    /// `u64` words counts as `2W`).
    pub limits: Limits,
}

impl RespireConfig {
    /// A configuration with an explicit allocation ceiling.
    pub fn new(limits: Limits) -> Self {
        Self { limits }
    }
}

impl Default for RespireConfig {
    /// The default ceiling of `keyword_pir_core::Limits::DEFAULT` (8 GiB of `u32`
    /// words); the paper-scale shapes need more.
    fn default() -> Self {
        Self::new(Limits::DEFAULT)
    }
}

/// The numbers of one shape, read out of its type.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShapeInfo {
    /// Ring dimension `D1` of the ciphertext ring `R_{Q1}`.
    pub d1: usize,
    /// Dimension `D2` of the compression target.
    pub d2: usize,
    /// Coefficients per record `D3`.
    pub d3: usize,
    /// Real first-dimension rows.
    pub dim1: usize,
    /// `ν1 = ⌈log2 DIM1⌉` (informational: the first dimension is not padded to `2^ν1`).
    pub nu1: usize,
    /// Fold depth `ν2`.
    pub nu2: usize,
    /// Rotation depth `ν3 = log2(D1 / D3)`.
    pub nu3: usize,
    /// Plaintext modulus `p`.
    pub p: u64,
    /// Records packed into one ring element, `D1 / D3`.
    pub records_per_poly: usize,
    /// Ring elements of one database, `DIM1 · 2^ν2`.
    pub db_polys: u64,
    /// Records of one database, `db_polys · records_per_poly`: the number of
    /// rows of a database (its row capacity).
    pub db_records: u64,
    /// `u64` words of the preprocessed database, `D1 · db_polys`.
    pub db_words: u64,
}

impl ShapeInfo {
    /// The shape of the type `S`.
    pub fn of<S: Respire>() -> Self {
        let p = S::params();
        Self {
            d1: p.D1,
            d2: p.D2,
            d3: p.D3,
            dim1: p.DIM1,
            nu1: S::NU1,
            nu2: p.NU2,
            nu3: S::NU3,
            p: p.P,
            records_per_poly: S::PACK_RATIO_DB,
            db_polys: S::PACKED_DB_SIZE as u64,
            db_records: S::DB_SIZE as u64,
            db_words: (p.D1 as u64) * (S::PACKED_DB_SIZE as u64),
        }
    }
}

/// Reject a shape this backend cannot drive (see the module docs).
///
/// # Errors
///
/// [`Error::InvalidParams`] naming the violated condition.
pub fn check_shape<S: Respire>() -> Result<(), Error> {
    let p = S::params();
    let bad = |what: &'static str| Err(Error::invalid(what));
    if p.BATCH_SIZE != 1 || p.N_VEC != 1 {
        return bad("the backend answers one record per query (BATCH_SIZE = N_VEC = 1)");
    }
    if p.D3 == 0 || p.D3 > p.D1 || p.D1 % p.D3 != 0 || !(p.D1 / p.D3).is_power_of_two() {
        return bad("D3 must divide D1 with a power-of-two quotient");
    }
    if p.D2 < p.D3 || p.D2 > p.D1 || p.D2 % p.D3 != 0 {
        return bad("D2 must be a multiple of D3 and at most D1");
    }
    if p.DIM1 == 0 || p.DIM1 > p.D1 {
        return bad("DIM1 must be in 1..=D1 (the first-dimension one-hot is one ring element)");
    }
    if S::GSW_COUNT > p.D1 {
        return bad(
            "(nu2 + nu3) * T_GSW must be at most D1 (the fold/rotate bits are one ring element)",
        );
    }
    if !p.P.is_power_of_two() || p.P > u64::from(u32::MAX) || p.Q3 % p.P != 0 {
        return bad("p must be a power of two below 2^32 dividing Q3");
    }
    if p.Q1A > u64::from(u32::MAX) || p.Q1B > u64::from(u32::MAX) {
        return bad("the CRT moduli must fit 32 bits");
    }
    Ok(())
}

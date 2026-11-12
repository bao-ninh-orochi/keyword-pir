// PORTED-FROM: LanePIR crates/lanepir-lwe/src/params.rs @ 13b6a5a4cc3f17970893baf998638be9bd0509ad (Apache-2.0)
// Changed: `Limits` is removed (`keyword_pir_core::Limits` replaces it, identical ceiling) and its
// check becomes the crate-private `check_limit` returning `LweError`; its test moves with it.
// `Seed` becomes a crate-private alias (the engine takes the 32 raw matrix-seed bytes), and
// `LweParams`, `Shape` and the constants are `pub(crate)`; `Centering` stays public. One new test
// pins `MAX_PLAINTEXT_BITS == PlainSpace::MAX_KAPPA`. `for_scheme_uses_scheme_defaults` expects
// FrodoPIR's default centering to be `Centered` (D116; LanePIR: `Canonical`). `LweParams::new`,
// `for_scheme` and `delta` are `#[cfg(test)]` (no production caller); `Centering` is `#[non_exhaustive]`.

//! Parameter and shape types for the LA-PIR schemes: `LweParams`, `Shape`,
//! and the seed and modulus constants (paper notation: `ρ`, `ω`,
//! `n`, `κ`, `p = 2^κ`, `q = 2^32`).
//!
//! # Purpose
//!
//! Every other module in this crate is generic over a plaintext modulus
//! `p = 2^κ` and an LWE dimension `n`; this module is the one place those
//! two numbers, together with the matrix shape `(ρ, ω)` and the shared
//! allocation ceiling, are validated and carried around as small `Copy`
//! values.
//!
//! # Design / architecture
//!
//! - `q = 2^32` is never a runtime value: it is native `u32` wraparound
//!   (`Q_BITS` exists only for documentation and shift arithmetic).
//! - `LweParams::new`/`from_bits` are the only place `p | q` is enforced —
//!   every other module receives an already-validated `LweParams` and
//!   trusts it (`prop:lin` needs `p = 2^κ`; see `app:pq` of the CSF paper
//!   and `docs/math/app-pq.md`).
//! - `check_limit` is the single allocation gate every fallible
//!   constructor in this crate calls before allocating a `Vec` sized from
//!   caller-supplied dimensions — checked against the real allocation
//!   bound, never against one field in isolation.
//!
//! # Related files
//!
//! `error.rs` (the `LweError` variants constructed here), `matrix.rs` and
//! `engine.rs` (every `Shape`/`LweParams` consumer), `scheme.rs`
//! (`LweScheme::DEFAULT_LWE_DIM`/`DEFAULT_CENTERING` feed
//! `LweParams::for_scheme`).

use crate::error::LweError;
use keyword_pir_core::Limits;

/// 32-byte public seed for expanding the LWE public matrix `A` via
/// ChaCha20 (`sampler::sample_public_matrix`).
pub(crate) type Seed = [u8; 32];

/// log₂ of the ciphertext modulus `q`. `q = 2^32` is realized as native
/// `u32` wrapping arithmetic throughout this crate; this constant exists
/// for shift arithmetic (`Δ = 2^(Q_BITS − κ)`) and documentation, never as
/// a runtime modulus value.
pub(crate) const Q_BITS: u32 = 32;

/// Largest plaintext bit-width `κ` this workspace ever selects.
///
/// # Rationale
///
/// Downstream record widths are packed into `u16` cells (the
/// `keyword-pir-core` cell codec), which caps the useful range of `κ` well below the `1..=31`
/// range `p | q` alone would allow.
pub(crate) const MAX_PLAINTEXT_BITS: u32 = 16;

/// Largest LWE dimension `n` this workspace ever selects.
///
/// # Rationale
///
/// The paper's deployed shapes use `n ∈ {1275, 1566}`; this
/// ceiling is a generous multiple of that, chosen so `LweParams`
/// construction rejects a clearly-wrong dimension before it can drive an
/// oversized allocation elsewhere.
pub(crate) const MAX_LWE_DIM: u32 = 8192;

/// How a `Database`'s cells are represented in `Z_q` relative to the
/// plaintext ring `Z_p`.
///
/// # Purpose
///
/// The `prop:lin` correctness argument bounds the noise term `eᵀD`, whose
/// magnitude depends on how large `D`'s entries are once lifted from
/// `Z_p` into the integers — `Centered` halves the worst-case magnitude
/// relative to `Canonical`, at no cost to correctness of the
/// recovered value, since the two representations agree modulo `p`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Centering {
    /// Cells are stored as their non-negative representative in `[0, p)`.
    Canonical,
    /// Cells are stored as their representative in `[−p/2, p/2)`,
    /// encoded as a `u32` via two's-complement wraparound
    /// (`x ≥ p/2 ↦ x − p`).
    Centered,
}

/// Check a buffer of `words` `u32` words against `limits` before allocating it.
///
/// Core's [`Limits::check`] returns the framework `Error`; the engine speaks `LweError`, so this is
/// the same comparison with the engine's error type.
///
/// # Errors
///
/// [`LweError::AllocationTooLarge`] if `words > limits.max_buffer_words`.
pub(crate) fn check_limit(limits: &Limits, what: &'static str, words: u64) -> Result<(), LweError> {
    if words > limits.max_buffer_words {
        return Err(LweError::AllocationTooLarge {
            what,
            words,
            max: limits.max_buffer_words,
        });
    }
    Ok(())
}

/// Validated LWE parameters: dimension `n`, plaintext bit-width `κ`
/// (`p = 2^κ`), and the database's cell representation.
///
/// # Purpose
///
/// The one place `p | q` (`prop:lin`'s hypothesis, `app:pq`) is checked; every other
/// function in this crate that needs `p`, `κ`, or `Δ` reads it from an
/// already-validated `LweParams` rather than re-deriving or re-checking
/// it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct LweParams {
    lwe_dim: u32,
    plaintext_bits: u32,
    centering: Centering,
}

impl LweParams {
    /// Build `LweParams` from an explicit plaintext modulus `p`.
    ///
    /// # Errors
    ///
    /// - [`LweError::PlaintextModulusNotPowerOfTwo`] if `p` is not a power
    ///   of two (`prop:lin` needs `p | q`, and `q = 2^32`, so `p` must be
    ///   `2^κ`).
    /// - Everything [`LweParams::from_bits`] can return, for the derived
    ///   `κ = log2(p)`.
    #[cfg(test)]
    pub fn new(
        lwe_dim: u32,
        plaintext_modulus: u32,
        centering: Centering,
    ) -> Result<Self, LweError> {
        if !plaintext_modulus.is_power_of_two() {
            return Err(LweError::PlaintextModulusNotPowerOfTwo {
                got: plaintext_modulus,
            });
        }
        Self::from_bits(lwe_dim, plaintext_modulus.trailing_zeros(), centering)
    }

    /// Build `LweParams` from an explicit plaintext bit-width `κ`
    /// (`p = 2^κ`).
    ///
    /// # Errors
    ///
    /// - [`LweError::ZeroLweDim`] if `lwe_dim == 0`.
    /// - [`LweError::LweDimTooLarge`] if `lwe_dim > MAX_LWE_DIM`.
    /// - [`LweError::PlaintextBitsOutOfRange`] if `plaintext_bits` is `0`
    ///   or exceeds [`MAX_PLAINTEXT_BITS`].
    pub fn from_bits(
        lwe_dim: u32,
        plaintext_bits: u32,
        centering: Centering,
    ) -> Result<Self, LweError> {
        if lwe_dim == 0 {
            return Err(LweError::ZeroLweDim);
        }
        if lwe_dim > MAX_LWE_DIM {
            return Err(LweError::LweDimTooLarge {
                got: lwe_dim,
                max: MAX_LWE_DIM,
            });
        }
        if plaintext_bits == 0 || plaintext_bits > MAX_PLAINTEXT_BITS {
            return Err(LweError::PlaintextBitsOutOfRange {
                got: plaintext_bits,
                max: MAX_PLAINTEXT_BITS,
            });
        }
        Ok(Self {
            lwe_dim,
            plaintext_bits,
            centering,
        })
    }

    /// Build `LweParams` at a scheme's default LWE dimension and
    /// centering, for a caller-chosen `κ`.
    ///
    /// # Errors
    ///
    /// Everything [`LweParams::from_bits`] can return.
    #[cfg(test)]
    pub fn for_scheme<S: crate::scheme::LweScheme>(plaintext_bits: u32) -> Result<Self, LweError> {
        Self::from_bits(S::DEFAULT_LWE_DIM, plaintext_bits, S::DEFAULT_CENTERING)
    }

    /// The LWE dimension `n`.
    pub fn lwe_dim(&self) -> u32 {
        self.lwe_dim
    }

    /// The plaintext bit-width `κ` (`p = 2^κ`).
    pub fn plaintext_bits(&self) -> u32 {
        self.plaintext_bits
    }

    /// The plaintext modulus `p = 2^κ`.
    pub fn plaintext_modulus(&self) -> u32 {
        1u32 << self.plaintext_bits
    }

    /// `Δ = q / p = 2^(32 − κ)`, exact since `p | q`.
    #[cfg(test)]
    pub fn delta(&self) -> u32 {
        1u32 << (Q_BITS - self.plaintext_bits)
    }

    /// The database's cell representation.
    pub fn centering(&self) -> Centering {
        self.centering
    }
}

/// A validated LA-PIR matrix shape `(ρ, ω)`: `ρ` rows (the query length),
/// `ω` columns (the answer length).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Shape {
    rows: u32,
    cols: u32,
}

impl Shape {
    /// Build a shape, rejecting a zero dimension.
    ///
    /// # Errors
    ///
    /// [`LweError::ZeroDimension`] if `rows == 0` or `cols == 0`.
    pub fn new(rows: u32, cols: u32) -> Result<Self, LweError> {
        if rows == 0 {
            return Err(LweError::ZeroDimension { what: "rows" });
        }
        if cols == 0 {
            return Err(LweError::ZeroDimension { what: "cols" });
        }
        Ok(Self { rows, cols })
    }

    /// Number of rows `ρ` (query length, database row count).
    pub fn rows(&self) -> u32 {
        self.rows
    }

    /// Number of columns `ω` (answer length, database row width).
    pub fn cols(&self) -> u32 {
        self.cols
    }

    /// Total cell count `ρ · ω`, widened to `u64` so it cannot overflow
    /// for any `u32` pair.
    pub fn cells(&self) -> u64 {
        u64::from(self.rows) * u64::from(self.cols)
    }
}

#[cfg(test)]
mod tests {
    //! Unit tests for the validated constructors: every rejection this
    //! module is responsible for (`prop:lin`'s `p | q` hypothesis, the
    //! shared dimension ceilings, and the shape's zero-dimension guard),
    //! plus the arithmetic identity `delta() * plaintext_modulus() == q`
    //! that everything downstream relies on.

    use super::*;
    use crate::scheme::LweScheme;

    #[test]
    fn rejects_p_not_power_of_two() {
        let err = LweParams::new(64, 991, Centering::Canonical).unwrap_err();
        assert_eq!(err, LweError::PlaintextModulusNotPowerOfTwo { got: 991 });
    }

    #[test]
    fn rejects_kappa_17() {
        let err = LweParams::from_bits(64, 17, Centering::Canonical).unwrap_err();
        assert_eq!(
            err,
            LweError::PlaintextBitsOutOfRange {
                got: 17,
                max: MAX_PLAINTEXT_BITS
            }
        );
    }

    #[test]
    fn rejects_kappa_zero() {
        let err = LweParams::from_bits(64, 0, Centering::Canonical).unwrap_err();
        assert_eq!(
            err,
            LweError::PlaintextBitsOutOfRange {
                got: 0,
                max: MAX_PLAINTEXT_BITS
            }
        );
    }

    #[test]
    fn rejects_zero_lwe_dim() {
        let err = LweParams::from_bits(0, 9, Centering::Canonical).unwrap_err();
        assert_eq!(err, LweError::ZeroLweDim);
    }

    #[test]
    fn rejects_lwe_dim_too_large() {
        let err = LweParams::from_bits(MAX_LWE_DIM + 1, 9, Centering::Canonical).unwrap_err();
        assert_eq!(
            err,
            LweError::LweDimTooLarge {
                got: MAX_LWE_DIM + 1,
                max: MAX_LWE_DIM
            }
        );
    }

    /// `delta_times_p_is_q`: for every supported `κ`, `Δ · p` is exactly
    /// `q = 2^32`. Checked in `u64` since `κ = 16` makes the `u32` product
    /// wrap.
    #[test]
    fn delta_times_p_is_q() {
        for kappa in 1..=MAX_PLAINTEXT_BITS {
            let p = LweParams::from_bits(64, kappa, Centering::Canonical).unwrap();
            let product = u64::from(p.delta()) * u64::from(p.plaintext_modulus());
            assert_eq!(product, 1u64 << Q_BITS, "kappa={kappa}");
        }
    }

    #[test]
    fn new_and_from_bits_agree() {
        let a = LweParams::new(1275, 512, Centering::Centered).unwrap();
        let b = LweParams::from_bits(1275, 9, Centering::Centered).unwrap();
        assert_eq!(a, b);
    }

    #[test]
    fn for_scheme_uses_scheme_defaults() {
        let p = LweParams::for_scheme::<crate::scheme::Simple>(9).unwrap();
        assert_eq!(p.lwe_dim(), crate::scheme::Simple::DEFAULT_LWE_DIM);
        assert_eq!(p.centering(), Centering::Centered);

        let f = LweParams::for_scheme::<crate::scheme::Frodo>(9).unwrap();
        assert_eq!(f.lwe_dim(), crate::scheme::Frodo::DEFAULT_LWE_DIM);
        assert_eq!(f.centering(), Centering::Centered);
    }

    #[test]
    fn shape_rejects_zero_dimension() {
        assert_eq!(
            Shape::new(0, 4).unwrap_err(),
            LweError::ZeroDimension { what: "rows" }
        );
        assert_eq!(
            Shape::new(4, 0).unwrap_err(),
            LweError::ZeroDimension { what: "cols" }
        );
    }

    #[test]
    fn shape_cells_does_not_overflow_u32() {
        let shape = Shape::new(u32::MAX, 2).unwrap();
        assert_eq!(shape.cells(), u64::from(u32::MAX) * 2);
    }

    #[test]
    fn check_limit_rejects_over_ceiling() {
        let limits = Limits {
            max_buffer_words: 100,
        };
        assert!(check_limit(&limits, "x", 100).is_ok());
        let err = check_limit(&limits, "database", 101).unwrap_err();
        assert_eq!(
            err,
            LweError::AllocationTooLarge {
                what: "database",
                words: 101,
                max: 100
            }
        );
    }

    /// The engine's `kappa` ceiling is the framework's.
    #[test]
    fn max_plaintext_bits_equals_core_max_kappa() {
        assert_eq!(MAX_PLAINTEXT_BITS, keyword_pir_core::PlainSpace::MAX_KAPPA);
    }
}

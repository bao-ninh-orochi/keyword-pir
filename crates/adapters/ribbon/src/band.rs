// PORTED-FROM: LanePIR crates/lanepir-ribbon/src/band.rs @ 13b6a5a4cc3f17970893baf998638be9bd0509ad (Apache-2.0)
// Changed: adds `Band::from_hash`, the infallible constructor of the band hash (its range and forced bit 0 make `Band::new`'s checks hold; the trivial band, row 0 and word 1, is the total fallback for an unsupported width); everything else is unchanged.

//! `Band<W>`: a validated band (start row plus coefficient word, `c_0 =
//! 1`), the input to placement (core's `Placer`) and to the solver
//! (`solve.rs`).
//!
//! # Purpose
//!
//! Every key contributes one band vector `a(k) ∈ F_2^ρ`
//! (the band vector of `fig:anylane`), represented compactly as a start row
//! `s(k)` plus a `β`-bit coefficient word `c(k)`: `a(k) = Σ_{j ∈ [β]}
//! c_j(k)·u_{s(k)+j}`. `Band<W>` is the validated form of that pair —
//! constructing one checks the two invariants placement and the solver
//! both rely on (`c_0 = 1`, and the band's rows all fit inside `[0, ρ)`)
//! once, at the boundary, rather than at every use site.
//!
//! # Design
//!
//! `Band::new`/`Band::from_le_bytes` (and the crate-private `Band::from_hash`, the band hash's infallible
//! constructor) are this crate's only band constructors, so every `Band<W>` that exists
//! satisfies both invariants for the rest of its life (there is no setter). `c_0 = 1`
//! is what makes the elimination walk (`lane::walk`) well founded: an
//! empty lane's row `s(k)` has no pivot, so a fresh band is always
//! accepted there, and `Setup` never fails
//! (`prop:anylane`: a new lane accepts every key).
//!
//! # Related files
//!
//! `word.rs` (the coefficient algebra), `lane.rs` (`walk`, the consumer
//! of `Band::start`/`Band::coeffs`), core's `Placer`.

use crate::error::RibbonError;
use crate::word::BandWord;

/// A validated band: a start row `s(k)` and a `β`-bit coefficient word
/// `c(k)` with `c_0(k) = 1`, satisfying `s(k) + β ≤ ρ` for the `ρ` it was
/// validated against.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Band<W> {
    start: u32,
    coeffs: W,
}

impl<W: BandWord> Band<W> {
    /// Validates and builds a band from an already-decoded coefficient
    /// word.
    ///
    /// # Errors
    /// - [`RibbonError::Bit0Unset`] if bit 0 of `coeffs` is clear.
    /// - [`RibbonError::InvalidBand`] if `start + β > rho` (checked in
    ///   `u64` so no `(start, rho)` pair can overflow this check).
    pub fn new(start: u32, coeffs: W, rho: u32) -> Result<Self, RibbonError> {
        if !coeffs.bit(0) {
            return Err(RibbonError::Bit0Unset);
        }
        let beta = W::BITS;
        if u64::from(start) + u64::from(beta) > u64::from(rho) {
            return Err(RibbonError::InvalidBand { start, rho, beta });
        }
        Ok(Self { start, coeffs })
    }

    /// Validates and builds a band from little-endian coefficient bytes
    /// (`W::from_le_bytes`'s encoding: bit `j` of `coeffs` is bit `j % 8`
    /// of byte `j / 8`).
    ///
    /// # Errors
    /// - [`RibbonError::ShapeMismatch`] if `coeff_bytes.len() != β / 8`.
    /// - Otherwise, whatever [`Band::new`] returns for the decoded word.
    pub fn from_le_bytes(start: u32, coeff_bytes: &[u8], rho: u32) -> Result<Self, RibbonError> {
        let expected = (W::BITS / 8) as usize;
        if coeff_bytes.len() != expected {
            return Err(RibbonError::ShapeMismatch {
                what: "band coefficient byte length must equal beta / 8",
            });
        }
        Self::new(start, W::from_le_bytes(coeff_bytes), rho)
    }

    /// The band the band hash draws: `start` below `max(rho, beta) - beta + 1` and the coefficient word the hash
    /// built with bit 0 forced to 1, so both conditions of [`Band::new`] hold and there is no error case. A band
    /// width the crate does not support (refused by `Ribbon::with_load`) can truncate that word to nothing; the
    /// total fallback is then the trivial band (row 0, word 1), never produced for a supported width.
    #[must_use]
    pub(crate) fn from_hash(start: u32, coeffs: W) -> Self {
        if coeffs.bit(0) {
            Self { start, coeffs }
        } else {
            Self {
                start: 0,
                coeffs: W::from_le_bytes(&[1]),
            }
        }
    }

    /// The band's start row `s(k)`.
    #[must_use]
    pub fn start(&self) -> u32 {
        self.start
    }

    /// The band's coefficient word `c(k)`.
    #[must_use]
    pub fn coeffs(&self) -> W {
        self.coeffs
    }

    /// The support of `a(k)`: the row indices `start + j` for every bit
    /// `j` set in `coeffs`, ascending.
    ///
    /// # Complexity
    /// `O(popcount(coeffs))`.
    pub fn rows(&self) -> impl Iterator<Item = u32> + '_ {
        self.coeffs.set_bits().map(move |j| self.start + j)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_rejects_bit0_unset() {
        let err = Band::<u32>::new(0, 0b10, 32).unwrap_err();
        assert_eq!(err, RibbonError::Bit0Unset);
    }

    #[test]
    fn new_rejects_start_plus_beta_over_rho() {
        // beta = 32 here (u32), rho = 32, so start must be 0.
        let err = Band::<u32>::new(1, 1, 32).unwrap_err();
        assert_eq!(
            err,
            RibbonError::InvalidBand {
                start: 1,
                rho: 32,
                beta: 32
            }
        );
        assert!(Band::<u32>::new(0, 1, 32).is_ok());
    }

    #[test]
    fn new_rejects_without_overflow_at_start_near_u32_max() {
        // start + beta would overflow a bare u32 add; the u64 check must
        // still reject this cleanly rather than panicking or wrapping.
        let err = Band::<u32>::new(u32::MAX, 1, 32).unwrap_err();
        assert_eq!(
            err,
            RibbonError::InvalidBand {
                start: u32::MAX,
                rho: 32,
                beta: 32
            }
        );
    }

    #[test]
    fn new_accepts_the_boundary_start_plus_beta_equals_rho() {
        assert!(Band::<u32>::new(0, 1, 32).is_ok()); // start + beta == rho
        assert!(Band::<u64>::new(100, 1, 164).is_ok());
    }

    #[test]
    fn from_le_bytes_rejects_wrong_length() {
        let err = Band::<u32>::from_le_bytes(0, &[1, 2, 3], 64).unwrap_err();
        assert_eq!(
            err,
            RibbonError::ShapeMismatch {
                what: "band coefficient byte length must equal beta / 8"
            }
        );
    }

    #[test]
    fn from_le_bytes_decodes_bit_j_from_byte_j_div_8() {
        let mut bytes = [0u8; 4];
        bytes[0] = 0b0000_0011; // bits 0 and 1 set.
        let band = Band::<u32>::from_le_bytes(0, &bytes, 32).unwrap();
        assert_eq!(band.coeffs(), 0b0000_0011);
    }

    #[test]
    fn rows_yields_start_plus_each_set_bit_index() {
        let band = Band::<u32>::new(10, 0b1011, 64).unwrap();
        let rows: Vec<u32> = band.rows().collect();
        assert_eq!(rows, vec![10, 11, 13]);
    }

    #[test]
    fn rows_of_bit0_only_band_is_a_single_row() {
        let band = Band::<u32>::new(5, 1, 64).unwrap();
        assert_eq!(band.rows().collect::<Vec<_>>(), vec![5]);
    }
}

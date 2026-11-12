// PORTED-FROM: LanePIR crates/lanepir-bff/src/geometry.rs @ 13b6a5a4cc3f17970893baf998638be9bd0509ad (Apache-2.0)
// Changed: `for_keys` takes the key count as `u64` (and rejects counts beyond `u32`); `from_parts` rebuilds and validates a geometry from the public `segment_len` and `segment_count` (D80 (5)), so the client never recomputes it with `f64::ln`; the module docs are shortened; the formulas, the capping and the unit tests are unchanged.

//! `BffGeometry`: segment length, size factor and array length, for arity 3 and 4.
//!
//! The formulas are Table 1 of Graf and Lemire, *Binary Fuse Filters: Fast and Smaller Than Xor
//! Filters* (arXiv:2201.01174): for a key count `m`, the segment length is
//! `2^floor(log_3.33 m + 2.25)` at arity 3 and `2^floor(log_2.91 m - 0.5)` at arity 4, capped at
//! `2^18`; the array size factor is `max(1.125, 0.875 + 0.25 ln(10^6) / ln m)` at arity 3 and
//! `max(1.075, 0.77 + 0.305 ln(6 * 10^5) / ln m)` at arity 4. Natural-log ratios give the same
//! base-`b` logarithm the paper writes, since the base cancels. Only the published formulas are
//! used.
//!
//! As a windowed adapter the filter has `S = segment_count + arity - 1` segments of
//! `tau = segment_len` cells and `d = arity` probes per key ([`BffGeometry::num_blocks`] is `S`).
//!
//! # Invariants
//!
//! - [`BffGeometry::for_keys`] and [`BffGeometry::from_parts`] are the only constructors; every
//!   value has `segment_len >= 1` a power of two, `segment_count >= 1`, and an
//!   `array_len = num_blocks * segment_len` that fits in a `u32`. [`crate::positions::positions`] relies on
//!   this to avoid ever drawing from an empty range.
//! - `segment_len` is at most `2^18` for geometries built from a key count.
use crate::error::BffError;
use std::num::{NonZeroU32, NonZeroU64};

/// The array geometry of a filter of a given arity for a fixed key count: how long each segment
/// is, how many segments a starting position may range over, and the total number of cells.
///
/// Every field is private, so the invariants in the module docs are enforced once at construction.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BffGeometry {
    arity: u32,
    segment_len: NonZeroU32,
    segment_count: NonZeroU32,
    array_len: u32,
}

impl BffGeometry {
    /// Computes the array geometry for `keys` keys at the given `arity` (Table 1 of Graf-Lemire).
    ///
    /// # Errors
    ///
    /// - [`BffError::ArityUnsupported`] if `arity` is not `3` or `4`.
    /// - [`BffError::TooManyKeys`] if the key count or the resulting array length does not fit a
    ///   `u32` (cells are addressed with `u32` indices).
    pub fn for_keys(arity: u32, keys: u64) -> Result<Self, BffError> {
        if !matches!(arity, 3 | 4) {
            return Err(BffError::ArityUnsupported { arity });
        }
        let keys32 = u32::try_from(keys).map_err(|_| BffError::TooManyKeys { m: keys })?;

        let segment_len = segment_len_for(arity, keys32);

        // `capacity = 0` for `keys <= 1`: Table 1's rounding is undefined at `log(0)` and
        // `log(1)`, and no meaningful array is needed for zero or one key.
        let capacity: u32 = if keys32 <= 1 {
            0
        } else {
            let factor = size_factor_for(arity, keys32);
            let capacity_f = (f64::from(keys32) * factor).round();
            if !capacity_f.is_finite() || capacity_f > f64::from(u32::MAX) {
                return Err(BffError::TooManyKeys { m: keys });
            }
            f64_to_u32_saturating(capacity_f)
        };

        let init = capacity.div_ceil(segment_len);
        let segment_count = if init < arity { 1 } else { init - (arity - 1) };
        Self::from_parts_unchecked_len(arity, segment_len, segment_count, keys)
    }

    /// Rebuilds a geometry from the values a `Public` stores (D80 (5)).
    ///
    /// # Errors
    ///
    /// - [`BffError::ArityUnsupported`] if `arity` is not `3` or `4`.
    /// - [`BffError::InvalidGeometry`] if `segment_len` is zero or not a power of two, or
    ///   `segment_count` is zero.
    /// - [`BffError::TooManyKeys`] if the array length does not fit a `u32`.
    pub fn from_parts(arity: u32, segment_len: u32, segment_count: u32) -> Result<Self, BffError> {
        if !matches!(arity, 3 | 4) {
            return Err(BffError::ArityUnsupported { arity });
        }
        if !segment_len.is_power_of_two() {
            return Err(BffError::InvalidGeometry {
                what: "segment length must be a power of two",
            });
        }
        if segment_count == 0 {
            return Err(BffError::InvalidGeometry {
                what: "segment count must be positive",
            });
        }
        Self::from_parts_unchecked_len(arity, segment_len, segment_count, 0)
    }

    fn from_parts_unchecked_len(
        arity: u32,
        segment_len: u32,
        segment_count: u32,
        keys: u64,
    ) -> Result<Self, BffError> {
        // Both are non-empty by type from here on, so the position range below cannot be empty.
        let (Some(segment_len), Some(segment_count)) =
            (NonZeroU32::new(segment_len), NonZeroU32::new(segment_count))
        else {
            return Err(BffError::InvalidGeometry {
                what: "segment length and count must be positive",
            });
        };
        let array_len =
            (u64::from(segment_count.get()) + u64::from(arity) - 1) * u64::from(segment_len.get());
        let array_len = u32::try_from(array_len).map_err(|_| BffError::TooManyKeys { m: keys })?;
        Ok(Self {
            arity,
            segment_len,
            segment_count,
            array_len,
        })
    }

    /// The filter's arity, `3` or `4`: how many consecutive segments each key has one cell in.
    pub fn arity(&self) -> u32 {
        self.arity
    }

    /// The length of one segment, in cells. Always a power of two.
    pub fn segment_len(&self) -> u32 {
        self.segment_len.get()
    }

    /// The number of positions a key's starting segment may take. A key's `h0` is drawn from
    /// `[0, segment_count() * segment_len())`, so its `arity` consecutive segments always fit.
    pub fn segment_count(&self) -> u32 {
        self.segment_count.get()
    }

    /// The size of the range a key's `h0` is drawn from, `segment_count() * segment_len()`: non-empty by type.
    pub(crate) fn start_range(&self) -> NonZeroU64 {
        NonZeroU64::from(self.segment_count).saturating_mul(NonZeroU64::from(self.segment_len))
    }

    /// The total number of cells, `(segment_count() + arity() - 1) * segment_len()`.
    pub fn array_len(&self) -> u32 {
        self.array_len
    }

    /// The number of segments the array is divided into, `segment_count() + arity() - 1`: the
    /// window's `S`.
    pub fn num_blocks(&self) -> u32 {
        self.segment_count.get() + self.arity - 1
    }
}

/// A non-negative finite `f64` as `u32`, saturating (the callers have range-checked it).
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn f64_to_u32_saturating(x: f64) -> u32 {
    x as u32
}

/// Table 1's segment-length formula, capped at `2^18`, or `4` for `m = 0` (there is no `log(0)`,
/// and a filter of zero keys still needs a non-empty segment).
fn segment_len_for(arity: u32, keys: u32) -> u32 {
    debug_assert!(
        matches!(arity, 3 | 4),
        "arity must be validated by the caller"
    );
    if keys == 0 {
        return 4;
    }
    let ln_m = f64::from(keys).ln();
    let exponent = if arity == 3 {
        ln_m / 3.33_f64.ln() + 2.25
    } else {
        ln_m / 2.91_f64.ln() - 0.5
    };
    // A float-to-int cast saturates: a very small or negative exponent (small `m`) saturates to a
    // shift of 0, giving `segment_len = 1`; the cap below applies to a very large one.
    let shift = f64_to_u32_saturating(exponent.floor());
    1u32 << shift.min(18)
}

/// Table 1's array-size-factor formula. Only called for `keys > 1`, so `ln_m > 0`.
fn size_factor_for(arity: u32, keys: u32) -> f64 {
    debug_assert!(
        matches!(arity, 3 | 4),
        "arity must be validated by the caller"
    );
    debug_assert!(keys > 1, "size_factor_for is undefined at m <= 1");
    let ln_m = f64::from(keys).ln();
    if arity == 3 {
        f64::max(1.125, 0.875 + 0.25 * 1_000_000_f64.ln() / ln_m)
    } else {
        f64::max(1.075, 0.77 + 0.305 * 600_000_f64.ln() / ln_m)
    }
}

#[cfg(test)]
mod tests {
    //! Unit-level checks on the geometry formulas; the published-table pin and the expansion
    //! claim live in `tests/geometry_pins.rs`.
    use super::*;

    #[test]
    fn rejects_unsupported_arity() {
        let err = BffGeometry::for_keys(5, 1000).unwrap_err();
        assert_eq!(err, BffError::ArityUnsupported { arity: 5 });
    }

    #[test]
    fn rejects_a_key_count_beyond_u32() {
        let m = u64::from(u32::MAX) + 1;
        assert_eq!(
            BffGeometry::for_keys(3, m).unwrap_err(),
            BffError::TooManyKeys { m }
        );
    }

    #[test]
    fn zero_keys_gives_a_well_defined_nonempty_geometry() {
        for arity in [3, 4] {
            let geometry = BffGeometry::for_keys(arity, 0).expect("m = 0 must not error");
            assert_eq!(geometry.segment_len(), 4);
            assert_eq!(geometry.segment_count(), 1);
            assert_eq!(
                geometry.array_len(),
                geometry.num_blocks() * geometry.segment_len()
            );
            assert!(geometry.array_len() > 0);
        }
    }

    #[test]
    fn segment_len_is_always_a_power_of_two_up_to_the_cap() {
        for arity in [3, 4] {
            for keys in [0, 1, 2, 10, 1_000, 1_000_000, 100_000_000] {
                let geometry = BffGeometry::for_keys(arity, keys).expect("valid arity, in-range m");
                assert!(geometry.segment_len().is_power_of_two());
                assert!(geometry.segment_len() <= 1 << 18);
            }
        }
    }

    #[test]
    fn array_len_always_covers_segment_count_plus_arity_minus_one_segments() {
        for arity in [3, 4] {
            for keys in [2, 64, 1_000, 20_000, 1_000_000] {
                let geometry = BffGeometry::for_keys(arity, keys).expect("valid arity, in-range m");
                assert_eq!(
                    geometry.array_len(),
                    geometry.num_blocks() * geometry.segment_len()
                );
                // A key's h0 ranges over [0, segment_count * segment_len), and its last of
                // `arity` consecutive segments starts at `segment_count - 1 + arity - 1`.
                assert!(geometry.segment_count() * geometry.segment_len() <= geometry.array_len());
            }
        }
    }

    #[test]
    fn matches_the_pinned_m_1e6_values_from_the_paper() {
        // Graf-Lemire Table 1 at m = 10^6: arity 3 gives 8192/136/1,130,496 and arity 4 gives
        // 4096/260/1,077,248.
        let g3 = BffGeometry::for_keys(3, 1_000_000).unwrap();
        assert_eq!(
            (g3.segment_len(), g3.segment_count(), g3.array_len()),
            (8192, 136, 1_130_496)
        );
        let g4 = BffGeometry::for_keys(4, 1_000_000).unwrap();
        assert_eq!(
            (g4.segment_len(), g4.segment_count(), g4.array_len()),
            (4096, 260, 1_077_248)
        );
    }

    #[test]
    fn from_parts_rebuilds_the_same_geometry_and_validates() {
        for arity in [3, 4] {
            for keys in [0, 1, 8, 1_000, 1_000_000] {
                let g = BffGeometry::for_keys(arity, keys).unwrap();
                let back =
                    BffGeometry::from_parts(arity, g.segment_len(), g.segment_count()).unwrap();
                assert_eq!(g, back);
            }
        }
        assert!(BffGeometry::from_parts(5, 8, 3).is_err());
        assert!(BffGeometry::from_parts(3, 0, 3).is_err());
        assert!(BffGeometry::from_parts(3, 6, 3).is_err());
        assert!(BffGeometry::from_parts(3, 8, 0).is_err());
        // The array length must fit u32: 2^31 * (3 + 2) overflows.
        assert!(BffGeometry::from_parts(3, 1 << 31, 3).is_err());
    }
}

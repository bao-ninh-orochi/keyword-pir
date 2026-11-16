//! Shared numeric helpers (D52): the conversions that the domain types leave to the callers, each defined once.
//!
//! D52 fixes the domain types (`u32` rows, lanes and width, `u64` positions and counts), but [`crate::KvSource`] and
//! the buffers are `usize`-indexed. These helpers are pure refactors of what every crate wrote by hand.
use crate::error::{Error, Result};

// `u64_of` is infallible only where a `usize` is at most 64 bits wide.
const _: () = assert!(
    usize::BITS <= 64,
    "the workspace supports targets with usize of at most 64 bits"
);

/// A `usize` count or length as a `u64`. Infallible: the build fails on a target whose `usize` is wider than 64 bits.
#[must_use]
#[allow(clippy::cast_possible_truncation)]
pub const fn u64_of(x: usize) -> u64 {
    x as u64
}

/// A `u64` as a `usize`, or [`Error::TooLarge`] naming `what` (a 32-bit target refuses a size above `u32::MAX`).
///
/// # Errors
/// [`Error::TooLarge`] when `x` does not fit in a `usize`.
pub fn usize_of(x: u64, what: &'static str) -> Result<usize> {
    usize::try_from(x).map_err(|_| Error::TooLarge {
        what,
        words: x,
        max: u64_of(usize::MAX),
    })
}

/// A `u64` narrowed to `u32` by saturation, never by truncation.
#[must_use]
pub fn sat_u32(x: u64) -> u32 {
    u32::try_from(x).unwrap_or(u32::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conversions_agree_with_try_from() {
        assert_eq!(u64_of(0), 0);
        assert_eq!(u64_of(usize::MAX), u64::try_from(usize::MAX).unwrap());
        assert_eq!(usize_of(7, "x").unwrap(), 7);
        assert_eq!(sat_u32(5), 5);
        assert_eq!(sat_u32(u64::from(u32::MAX) + 1), u32::MAX);
        assert_eq!(sat_u32(u64::MAX), u32::MAX);
    }

    #[cfg(target_pointer_width = "64")]
    #[test]
    fn usize_of_is_total_on_a_64_bit_target() {
        assert_eq!(usize_of(u64::MAX, "x").unwrap(), usize::MAX);
    }
}

// PORTED-FROM: LanePIR crates/lanepir-hash/src/error.rs @ 13b6a5a4cc3f17970893baf998638be9bd0509ad (Apache-2.0)
// Changed: module docs shortened; `UnsupportedBeta` and `RowsBelowBeta` removed (Ribbon-only, they move to the ribbon crate); the remaining variants, `Display` and tests are otherwise unchanged.

//! `HashError`, this crate's single error type.
//!
//! Every fallible entry point in `keyword-pir-hash` returns
//! `Result<_, HashError>` rather than panicking: a range size or a
//! fingerprint width may be caller-supplied configuration. The enum is
//! hand-rolled (no `thiserror`/`anyhow`) and `Copy`.

use std::fmt;

/// Errors returned by `keyword-pir-hash`'s fallible entry points.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum HashError {
    /// `Xof::below` was called with `n == 0`: there is no value in an
    /// empty range to draw.
    EmptyRange,
    /// A fingerprint bit-width `f` outside `1..=64` (fingerprints are
    /// drawn into a `u64`).
    FingerprintBitsOutOfRange {
        /// The value that was rejected.
        got: u32,
    },
}

impl fmt::Display for HashError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyRange => write!(f, "cannot draw a value from an empty range"),
            Self::FingerprintBitsOutOfRange { got } => {
                write!(f, "fingerprint bit-width must be in 1..=64, got {got}")
            }
        }
    }
}

impl std::error::Error for HashError {}

#[cfg(test)]
mod tests {
    //! `HashError` is a plain data type; the only behaviour worth pinning
    //! is that every variant has a non-empty, variant-specific `Display`
    //! message.

    use super::*;

    #[test]
    fn every_variant_displays_something_specific() {
        let variants = [
            HashError::EmptyRange,
            HashError::FingerprintBitsOutOfRange { got: 100 },
        ];
        let mut seen = std::collections::HashSet::new();
        for v in variants {
            let msg = v.to_string();
            assert!(!msg.is_empty());
            assert!(seen.insert(msg), "duplicate Display message for {v:?}");
        }
    }

    #[test]
    fn implements_std_error() {
        fn assert_error<E: std::error::Error>() {}
        assert_error::<HashError>();
    }
}

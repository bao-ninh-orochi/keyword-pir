// PORTED-FROM: LanePIR crates/lanepir-bff/src/error.rs @ 13b6a5a4cc3f17970893baf998638be9bd0509ad (Apache-2.0)
// Changed: the variants for record shapes, plaintext bits and cell range are removed (the codec and `PlainSpace` validate them in core); `InvalidGeometry` is added for a geometry rebuilt from a `Public`; `From<BffError> for Error` is added (D9); the Display text and the other variants are unchanged; `BffError` is `#[non_exhaustive]`.

//! `BffError`: this crate's private-style error enum (D9). The framework traits return
//! [`keyword_pir_core::Error`]; this `Copy` type keeps the geometry and peeling layers testable
//! with plain equality and converts into [`keyword_pir_core::Error`] at the trait boundary.
use std::fmt;

use keyword_pir_core::Error;
use keyword_pir_hash::HashError;

/// Errors returned by the geometry and peeling layers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum BffError {
    /// A filter arity outside the supported set (`3` or `4`).
    ArityUnsupported {
        /// The value that was rejected.
        arity: u32,
    },
    /// More keys were supplied than this crate's geometry formulas support.
    TooManyKeys {
        /// The key count that was rejected.
        m: u64,
    },
    /// Two distinct positions in the key list carry the same key. A binary fuse filter's
    /// construction assumes distinct keys.
    DuplicateKey {
        /// The earlier position at which this key appeared.
        first: usize,
        /// The later position at which it appeared again.
        second: usize,
    },
    /// Peeling failed at every attempt up to the configured ceiling. This is exponentially
    /// unlikely per attempt for a correctly sized filter.
    ConstructionFailed {
        /// The number of attempts made before giving up.
        attempts: u32,
    },
    /// A geometry rebuilt from public values is not a valid binary fuse geometry.
    InvalidGeometry {
        /// What is wrong.
        what: &'static str,
    },
    /// A key-to-slot hashing failure, wrapping the hash crate's error.
    Hash(HashError),
}

impl fmt::Display for BffError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ArityUnsupported { arity } => {
                write!(f, "unsupported filter arity {arity} (must be 3 or 4)")
            }
            Self::TooManyKeys { m } => write!(f, "too many keys: m = {m}"),
            Self::DuplicateKey { first, second } => {
                write!(f, "duplicate key at positions {first} and {second}")
            }
            Self::ConstructionFailed { attempts } => {
                write!(f, "filter construction failed after {attempts} attempts")
            }
            Self::InvalidGeometry { what } => write!(f, "invalid filter geometry: {what}"),
            Self::Hash(inner) => write!(f, "hashing error: {inner}"),
        }
    }
}

impl std::error::Error for BffError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Hash(inner) => Some(inner),
            _ => None,
        }
    }
}

impl From<HashError> for BffError {
    fn from(inner: HashError) -> Self {
        Self::Hash(inner)
    }
}

impl From<BffError> for Error {
    fn from(e: BffError) -> Error {
        match e {
            BffError::ConstructionFailed { attempts } => Error::Build {
                what: "bff peeling",
                attempts,
            },
            BffError::TooManyKeys { m } => Error::TooLarge {
                what: "bff keys",
                words: m,
                max: u64::from(u32::MAX),
            },
            BffError::ArityUnsupported { .. }
            | BffError::DuplicateKey { .. }
            | BffError::InvalidGeometry { .. } => Error::invalid(e.to_string()),
            BffError::Hash(_) => Error::plugin("bff", e),
        }
    }
}

#[cfg(test)]
mod tests {
    //! `BffError` is plain data; every variant has a non-empty, variant-specific `Display`
    //! message and a sensible core error kind, and wrapping `HashError` round-trips through `From`.
    use super::*;
    use keyword_pir_core::ErrorKind;

    fn variants() -> [BffError; 6] {
        [
            BffError::ArityUnsupported { arity: 5 },
            BffError::TooManyKeys { m: 1 << 40 },
            BffError::DuplicateKey {
                first: 1,
                second: 9,
            },
            BffError::ConstructionFailed { attempts: 100 },
            BffError::InvalidGeometry { what: "segment" },
            BffError::Hash(HashError::EmptyRange),
        ]
    }

    #[test]
    fn every_variant_displays_something_specific() {
        let mut seen = std::collections::HashSet::new();
        for v in variants() {
            let msg = v.to_string();
            assert!(!msg.is_empty());
            assert!(seen.insert(msg), "duplicate Display message for {v:?}");
        }
    }

    #[test]
    fn implements_std_error() {
        fn assert_error<E: std::error::Error>() {}
        assert_error::<BffError>();
    }

    #[test]
    fn hash_error_round_trips_through_from() {
        let err: BffError = HashError::EmptyRange.into();
        assert!(matches!(err, BffError::Hash(HashError::EmptyRange)));
        assert!(std::error::Error::source(&err).is_some());
    }

    #[test]
    fn converts_to_core_error_kinds() {
        let kinds: Vec<ErrorKind> = variants()
            .into_iter()
            .map(|v| Error::from(v).kind())
            .collect();
        assert_eq!(
            kinds,
            [
                ErrorKind::InvalidParams,
                ErrorKind::TooLarge,
                ErrorKind::InvalidParams,
                ErrorKind::Build,
                ErrorKind::InvalidParams,
                ErrorKind::Plugin,
            ]
        );
    }
}

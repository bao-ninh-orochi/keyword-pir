// PORTED-FROM: LanePIR crates/lanepir-lwe/src/error.rs @ 13b6a5a4cc3f17970893baf998638be9bd0509ad (Apache-2.0)
// Changed: `LweError` is `pub(crate)`; adds `From<LweError> for keyword_pir_core::Error` (design 04
// section 1; `QueryCoefficientOutOfRange` maps to `ValueOutOfRange`, D82 (5)) and one test that
// maps every variant to its `ErrorKind`. The variants and their `Display` are unchanged.

//! `LweError` — this crate's single error type.
//!
//! # Purpose
//!
//! Every fallible entry point in `keyword-pir-lwe` returns `Result<_, LweError>`
//! rather than panicking, because a query, a database, or a hint may cross a
//! trust boundary (chosen by a network peer, or loaded from untrusted
//! storage) before it reaches this crate. Internal invariants that a caller
//! cannot violate through the public API stay `debug_assert!`s instead.
//!
//! # Design
//!
//! A flat, hand-rolled enum (house style: no `thiserror`/`anyhow`). Every
//! variant's fields are `Copy`, so the whole type is `Copy` — cheap to
//! construct, match, and propagate. The variant set is exactly what the
//! validated call sites elsewhere in this crate need; it is intentionally
//! not a generic "anything can go wrong" bag.
//!
//! # Related files
//!
//! Every other module in this crate; this is the leaf dependency.

use std::borrow::Cow;
use std::fmt;

use keyword_pir_core::Error;

/// Errors returned by `keyword-pir-lwe`'s fallible entry points.
///
/// All variants are recoverable in the sense that they leave no partial
/// state: every function that can return an `LweError` validates its
/// inputs before mutating anything.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LweError {
    /// The LWE dimension `n` must be positive.
    ZeroLweDim,
    /// The LWE dimension `n` exceeds the workspace's allocation ceiling
    /// (`MAX_LWE_DIM`).
    LweDimTooLarge {
        /// The value that was rejected.
        got: u32,
        /// The largest value that would have been accepted.
        max: u32,
    },
    /// The plaintext modulus `p` must be a power of two, i.e. `p = 2^κ`:
    /// the LA-PIR correctness lemma needs `p | q`, and this workspace only
    /// ever selects `q = 2^32`.
    ///
    /// Constructed only by the test-only `LweParams::new`: `PlainSpace::pow2` makes a modulus
    /// that is not a power of two unrepresentable on the production path.
    #[cfg_attr(not(test), allow(dead_code))]
    PlaintextModulusNotPowerOfTwo {
        /// The value that was rejected.
        got: u32,
    },
    /// The plaintext bit-width `κ` must be in `1..=max` (`u16` records
    /// downstream cap the workspace-wide maximum at 16).
    PlaintextBitsOutOfRange {
        /// The value that was rejected.
        got: u32,
        /// The largest value that would have been accepted.
        max: u32,
    },
    /// A shape dimension (rows `ρ`, columns `ω`, or similar) must be
    /// positive.
    ZeroDimension {
        /// Which dimension was zero, e.g. `"rows"`, `"cols"`.
        what: &'static str,
    },
    /// A requested allocation would exceed the configured `Limits`.
    /// Checked before allocating, against the allocation's full word
    /// count, never against a single input field in isolation.
    AllocationTooLarge {
        /// Which buffer this was, e.g. `"database"`, `"hint"`.
        what: &'static str,
        /// The number of `u32` words the allocation would need.
        words: u64,
        /// The configured ceiling, in `u32` words.
        max: u64,
    },
    /// A query, answer, or hint vector has the wrong length for the
    /// public parameters or database it was matched against.
    VectorLengthMismatch {
        /// Which vector this was, e.g. `"query"`, `"answer"`, `"hint"`.
        what: &'static str,
        /// Expected length.
        expected: usize,
        /// Length actually supplied.
        got: usize,
    },
    /// An index-like value (a row or column index) exceeded its bound.
    IndexOutOfRange {
        /// What kind of index this was, e.g. `"row"`, `"column"`.
        what: &'static str,
        /// The rejected index.
        index: u32,
        /// The exclusive upper bound the index must stay below.
        bound: u32,
    },
    /// A database cell value is `>= p`, the plaintext modulus it must stay
    /// below.
    CellOutOfRange {
        /// The out-of-range value.
        value: u32,
        /// The plaintext modulus `p` the value must be below.
        modulus: u32,
    },
    /// A dense query coefficient is `>= p`. A dense query vector rejects
    /// an out-of-range entry rather than reducing it silently, since a
    /// different representative of the same residue class would change
    /// which value the caller thought they queried.
    QueryCoefficientOutOfRange {
        /// The out-of-range value.
        value: u32,
        /// The plaintext modulus `p` the value must be below.
        modulus: u32,
    },
    /// Two objects that must share one derived property (e.g. a query and
    /// the public parameters used to build it) do not.
    ParamsMismatch {
        /// A short, human-readable description of the mismatch.
        what: &'static str,
    },
}

impl fmt::Display for LweError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ZeroLweDim => write!(f, "LWE dimension n must be positive"),
            Self::LweDimTooLarge { got, max } => {
                write!(f, "LWE dimension n = {got} exceeds the maximum of {max}")
            }
            Self::PlaintextModulusNotPowerOfTwo { got } => write!(
                f,
                "plaintext modulus p = {got} is not a power of two (p | q requires p = 2^k)"
            ),
            Self::PlaintextBitsOutOfRange { got, max } => {
                write!(f, "plaintext_bits must be in 1..={max}, got {got}")
            }
            Self::ZeroDimension { what } => write!(f, "{what} must be positive"),
            Self::AllocationTooLarge { what, words, max } => write!(
                f,
                "{what} allocation of {words} u32 words exceeds the limit of {max}"
            ),
            Self::VectorLengthMismatch {
                what,
                expected,
                got,
            } => write!(
                f,
                "{what} has the wrong length: expected {expected}, got {got}"
            ),
            Self::IndexOutOfRange { what, index, bound } => {
                write!(f, "{what} index {index} out of range: must be < {bound}")
            }
            Self::CellOutOfRange { value, modulus } => write!(
                f,
                "cell value {value} is out of range: must be < p = {modulus}"
            ),
            Self::QueryCoefficientOutOfRange { value, modulus } => write!(
                f,
                "query coefficient {value} is out of range: must be < p = {modulus}"
            ),
            Self::ParamsMismatch { what } => write!(f, "parameter mismatch: {what}"),
        }
    }
}

impl std::error::Error for LweError {}

/// Maps the engine's private error onto the framework's typed variants (design 04 section 1, D82 (5)).
impl From<LweError> for Error {
    fn from(e: LweError) -> Self {
        match e {
            LweError::ZeroLweDim
            | LweError::LweDimTooLarge { .. }
            | LweError::PlaintextModulusNotPowerOfTwo { .. }
            | LweError::PlaintextBitsOutOfRange { .. }
            | LweError::ZeroDimension { .. } => Error::InvalidParams {
                what: Cow::Owned(e.to_string()),
            },
            LweError::AllocationTooLarge { what, words, max } => {
                Error::TooLarge { what, words, max }
            }
            LweError::VectorLengthMismatch {
                what,
                expected,
                got,
            } => Error::ShapeMismatch {
                what,
                expected: u64::try_from(expected).unwrap_or(u64::MAX),
                got: u64::try_from(got).unwrap_or(u64::MAX),
            },
            LweError::IndexOutOfRange { what, index, bound } => Error::IndexOutOfRange {
                what,
                index: u64::from(index),
                bound: u64::from(bound),
            },
            LweError::CellOutOfRange { value, modulus } => Error::ValueOutOfRange {
                what: "cell",
                value: u64::from(value),
                modulus: u64::from(modulus),
            },
            LweError::QueryCoefficientOutOfRange { value, modulus } => Error::ValueOutOfRange {
                what: "query coefficient",
                value: u64::from(value),
                modulus: u64::from(modulus),
            },
            LweError::ParamsMismatch { what } => Error::Mismatch { what },
        }
    }
}

#[cfg(test)]
mod tests {
    //! `LweError` is a plain data type; the only behaviour worth pinning is
    //! that every variant has a non-empty, variant-specific `Display`
    //! message (a future refactor that collapses two variants into the
    //! same wording would be a real regression in error clarity).

    use super::*;

    #[test]
    fn every_variant_displays_something_specific() {
        let variants = [
            LweError::ZeroLweDim,
            LweError::LweDimTooLarge {
                got: 9000,
                max: 8192,
            },
            LweError::PlaintextModulusNotPowerOfTwo { got: 100 },
            LweError::PlaintextBitsOutOfRange { got: 99, max: 16 },
            LweError::ZeroDimension { what: "rows" },
            LweError::AllocationTooLarge {
                what: "database",
                words: 1 << 33,
                max: 1 << 31,
            },
            LweError::VectorLengthMismatch {
                what: "query",
                expected: 4,
                got: 3,
            },
            LweError::IndexOutOfRange {
                what: "row",
                index: 9,
                bound: 4,
            },
            LweError::CellOutOfRange {
                value: 300,
                modulus: 256,
            },
            LweError::QueryCoefficientOutOfRange {
                value: 300,
                modulus: 256,
            },
            LweError::ParamsMismatch {
                what: "query length does not match public params",
            },
        ];
        let mut seen = std::collections::HashSet::new();
        for v in variants {
            let msg = v.to_string();
            assert!(!msg.is_empty());
            assert!(seen.insert(msg), "duplicate Display message for {v:?}");
        }
    }

    /// Every variant lands on its documented framework kind.
    #[test]
    fn every_variant_maps_to_its_error_kind() {
        use keyword_pir_core::ErrorKind as K;
        let cases = [
            (LweError::ZeroLweDim, K::InvalidParams),
            (
                LweError::LweDimTooLarge { got: 9, max: 8 },
                K::InvalidParams,
            ),
            (
                LweError::PlaintextModulusNotPowerOfTwo { got: 3 },
                K::InvalidParams,
            ),
            (
                LweError::PlaintextBitsOutOfRange { got: 0, max: 16 },
                K::InvalidParams,
            ),
            (LweError::ZeroDimension { what: "rows" }, K::InvalidParams),
            (
                LweError::AllocationTooLarge {
                    what: "x",
                    words: 2,
                    max: 1,
                },
                K::TooLarge,
            ),
            (
                LweError::VectorLengthMismatch {
                    what: "query",
                    expected: 4,
                    got: 3,
                },
                K::ShapeMismatch,
            ),
            (
                LweError::IndexOutOfRange {
                    what: "row",
                    index: 9,
                    bound: 4,
                },
                K::IndexOutOfRange,
            ),
            (
                LweError::CellOutOfRange {
                    value: 300,
                    modulus: 256,
                },
                K::ValueOutOfRange,
            ),
            (
                LweError::QueryCoefficientOutOfRange {
                    value: 300,
                    modulus: 256,
                },
                K::ValueOutOfRange,
            ),
            (LweError::ParamsMismatch { what: "m" }, K::Mismatch),
        ];
        for (e, kind) in cases {
            assert_eq!(Error::from(e).kind(), kind, "{e:?}");
        }
    }

    #[test]
    fn implements_std_error() {
        fn assert_error<E: std::error::Error>() {}
        assert_error::<LweError>();
    }
}

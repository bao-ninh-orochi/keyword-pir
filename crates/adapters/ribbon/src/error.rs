// PORTED-FROM: LanePIR crates/lanepir-ribbon/src/error.rs @ 13b6a5a4cc3f17970893baf998638be9bd0509ad (Apache-2.0)
// Changed: the placer variants (`InvalidPolicy`, `PublicLaneOutOfRange`, `LaneLimit`), `PlaintextBitsOutOfRange` and the never-constructed `Invariant` are removed (placement lives in core and the solver takes kappa from the records' `PlainSpace`); `From<RibbonError> for Error` is added (D9); `RowShapeMismatch` is added (a solution's row count, which `verify_lane` reported as a record-cell mismatch); the Display text and the other variants are unchanged; `RibbonError` is `#[non_exhaustive]`.

//! `RibbonError`: this crate's private-style error enum (D9). Every public entry point of the
//! framework traits returns [`keyword_pir_core::Error`]; this type stays `Copy` so the band, lane
//! and solver layers can be tested with plain equality, and converts into [`Error`] at the trait
//! boundary.
use std::fmt;

use keyword_pir_core::Error;

/// Errors returned by the band, lane and solver layers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum RibbonError {
    /// A Ribbon band width `beta` outside the supported set (`32`, `64`, `128` or `256`).
    UnsupportedBeta {
        /// The value that was rejected.
        beta: u32,
    },
    /// A lane's row count `rho` must be positive.
    ZeroRows,
    /// A lane's row count `rho` is smaller than the band width `beta`, so no band could fit.
    RowsBelowBeta {
        /// The row count that was rejected.
        rho: u32,
        /// The band width it was checked against.
        beta: u32,
    },
    /// A band's `start + beta` would exceed the lane's row count `rho`.
    InvalidBand {
        /// The band's start row.
        start: u32,
        /// The lane's row count.
        rho: u32,
        /// The band width.
        beta: u32,
    },
    /// A band's coefficient word has bit 0 unset. Every band's leading coefficient `c_0` must be 1
    /// (this is what makes elimination well-defined without pivoting on the coefficient itself).
    Bit0Unset,
    /// A shape mismatch not covered by a more specific variant.
    ShapeMismatch {
        /// A short, human-readable description of the mismatch.
        what: &'static str,
    },
    /// `solve_lane` found that the bands supplied, in insertion order, are not `F_2`-independent:
    /// elimination hit a band with no free pivot row.
    DependentBands {
        /// The insertion-order position of the offending band.
        position: usize,
    },
    /// A record buffer's shape (row count or cell count) does not match what the caller declared.
    RecordShapeMismatch {
        /// Expected record width, in cells.
        expected: u32,
        /// Record width actually supplied.
        got: u32,
    },
    /// A solution's row count does not match the lane's `rho`.
    RowShapeMismatch {
        /// Expected row count (`rho`).
        expected: u32,
        /// Row count actually supplied.
        got: u32,
    },
    /// `verify_lane`'s independent check `M D = R` failed at a specific record and cell.
    VerifyFailed {
        /// The insertion-order position of the failing record.
        position: usize,
        /// The column (cell) index within the record that mismatched.
        cell: u32,
    },
}

impl fmt::Display for RibbonError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnsupportedBeta { beta } => {
                write!(
                    f,
                    "unsupported band width beta = {beta} (must be 32, 64, 128, or 256)"
                )
            }
            Self::ZeroRows => write!(f, "row count rho must be positive"),
            Self::RowsBelowBeta { rho, beta } => write!(
                f,
                "row count rho = {rho} is smaller than band width beta = {beta}"
            ),
            Self::InvalidBand { start, rho, beta } => write!(
                f,
                "band start {start} + beta {beta} exceeds row count rho = {rho}"
            ),
            Self::Bit0Unset => write!(f, "band coefficient word has bit 0 unset (c_0 must be 1)"),
            Self::ShapeMismatch { what } => write!(f, "shape mismatch: {what}"),
            Self::DependentBands { position } => write!(
                f,
                "band at insertion position {position} is not independent of the earlier bands"
            ),
            Self::RecordShapeMismatch { expected, got } => write!(
                f,
                "record shape mismatch: expected {expected} cells, got {got}"
            ),
            Self::RowShapeMismatch { expected, got } => write!(
                f,
                "solution row count mismatch: expected {expected} rows, got {got}"
            ),
            Self::VerifyFailed { position, cell } => write!(
                f,
                "verification failed at record {position}, cell {cell}: M*D != R"
            ),
        }
    }
}

impl std::error::Error for RibbonError {}

impl From<RibbonError> for Error {
    fn from(e: RibbonError) -> Error {
        match e {
            RibbonError::UnsupportedBeta { .. }
            | RibbonError::ZeroRows
            | RibbonError::RowsBelowBeta { .. }
            | RibbonError::InvalidBand { .. }
            | RibbonError::Bit0Unset => Error::invalid(e.to_string()),
            RibbonError::ShapeMismatch { what } => Error::invalid(what),
            RibbonError::RecordShapeMismatch { expected, got } => Error::ShapeMismatch {
                what: "record cells",
                expected: u64::from(expected),
                got: u64::from(got),
            },
            RibbonError::RowShapeMismatch { expected, got } => Error::ShapeMismatch {
                what: "solution rows",
                expected: u64::from(expected),
                got: u64::from(got),
            },
            RibbonError::DependentBands { .. } | RibbonError::VerifyFailed { .. } => {
                Error::plugin("ribbon", e)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    //! `RibbonError` is plain data; the behaviour worth pinning is that every variant has a
    //! non-empty, variant-specific `Display` message and a sensible core error kind.
    use super::*;
    use keyword_pir_core::ErrorKind;

    fn variants() -> [RibbonError; 10] {
        [
            RibbonError::UnsupportedBeta { beta: 100 },
            RibbonError::ZeroRows,
            RibbonError::RowsBelowBeta { rho: 10, beta: 128 },
            RibbonError::InvalidBand {
                start: 100,
                rho: 128,
                beta: 128,
            },
            RibbonError::Bit0Unset,
            RibbonError::ShapeMismatch { what: "lane rows" },
            RibbonError::DependentBands { position: 42 },
            RibbonError::RecordShapeMismatch {
                expected: 235,
                got: 200,
            },
            RibbonError::RowShapeMismatch {
                expected: 128,
                got: 100,
            },
            RibbonError::VerifyFailed {
                position: 3,
                cell: 7,
            },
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
        assert_error::<RibbonError>();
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
                ErrorKind::InvalidParams,
                ErrorKind::InvalidParams,
                ErrorKind::InvalidParams,
                ErrorKind::InvalidParams,
                ErrorKind::InvalidParams,
                ErrorKind::Plugin,
                ErrorKind::ShapeMismatch,
                ErrorKind::ShapeMismatch,
                ErrorKind::Plugin,
            ]
        );
    }
}

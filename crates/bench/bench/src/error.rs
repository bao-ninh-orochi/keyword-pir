// PORTED-FROM: LanePIR crates/lanepir-bench/src/error.rs @ 13b6a5a4cc3f17970893baf998638be9bd0509ad (Apache-2.0)
// Changed: the config variants become recipe variants; added SizeMismatch, PinDrift (exit 3), Unpinned for recipes, ContractViolation, Schema, Recipe and CsvTruncated; `exit_code` maps an error to the process exit code of the subcommands (09, S4 section 4).

//! `BenchError`, this crate's hand-rolled error type: CSV I/O, recipe lookup, pins and pre-flight-guard failures.
//!
//! House style: a flat enum, no `thiserror`/`anyhow`, `Display` + [`std::error::Error`]. Every field is an owned
//! `String` or number, so lower-crate errors travel as their `Display` text ([`BenchError::Core`]).

use std::fmt;

/// Errors returned by this crate. Every fallible public function returns `Result<_, BenchError>` rather than
/// panicking on caller-supplied input.
#[derive(Debug, Clone, PartialEq)]
pub enum BenchError {
    /// The CSV file at `path` exists with a different header: refusing to interleave two row schemas.
    CsvHeaderMismatch {
        /// The CSV file that was rejected.
        path: String,
        /// The header this run wanted to write (or append under).
        expected: String,
        /// The header already on disk.
        found: String,
    },
    /// The CSV file at `path` does not end in a newline: a writer was killed in the middle of a row, and the next
    /// row would be glued to it.
    CsvTruncated {
        /// The CSV file that was rejected.
        path: String,
    },
    /// A field contains a newline, or (for a raw field) a comma, which would corrupt the unquoted format.
    CsvField {
        /// What the offending field was.
        what: String,
    },
    /// A row does not fit its schema: a missing, unknown or doubly set column.
    Schema {
        /// What is wrong.
        what: String,
    },
    /// A filesystem failure.
    Io {
        /// What was being attempted.
        what: String,
        /// The underlying error's message.
        message: String,
    },
    /// Invalid flags or values.
    InvalidArgs {
        /// What was invalid.
        what: String,
    },
    /// No recipe or variant has this name.
    UnknownRecipe {
        /// The name that was looked up.
        name: String,
    },
    /// A recipe failed to parse or resolve (the text of the recipe error).
    Recipe {
        /// The recipe error's text.
        message: String,
    },
    /// A paper-scale recipe has no pins; pass `--allow-unpinned` (the row is then non-contract).
    Unpinned {
        /// The variant that is not pinned.
        variant: String,
    },
    /// The built instance differs from the recipe's pins (exit code 3).
    PinDrift {
        /// The variant.
        variant: String,
        /// One line per differing pin.
        details: Vec<String>,
    },
    /// A present or absent key failed the self-check before any timer started.
    SelfCheckFailed {
        /// Expected versus found.
        what: String,
    },
    /// The payload bytes of a message differ from the analytic column (D51).
    SizeMismatch {
        /// Which column.
        column: String,
        /// The planned or analytic value.
        planned: u64,
        /// The measured payload length.
        measured: u64,
    },
    /// The estimated peak memory exceeds the ceiling.
    MemoryPreflight {
        /// The estimated peak, in GiB.
        estimate_gb: f64,
        /// The ceiling, in GiB.
        limit_gb: f64,
    },
    /// The binary was built without `--release`; pass `--allow-debug` to measure it anyway.
    DebugBuild,
    /// A framework crate reported an error (its `Display` text).
    Core {
        /// What was being attempted.
        what: String,
        /// The error's text.
        message: String,
    },
    /// A row without a contract proof was offered to the paper sink, or its flag disagrees with the proof.
    ContractViolation {
        /// What disagreed.
        what: String,
    },
    /// The recipe is expected to fail construction (`expect_failure`) and did; carries the error text.
    ExpectedFailure {
        /// The recipe's error code.
        code: String,
        /// The construction error's text.
        message: String,
    },
    /// A manual gate (`kernel_parity`) ran to the end and failed; carries its report line.
    GateFailed {
        /// The gate's report line, verdict included.
        what: String,
    },
    /// An internal invariant did not hold; a bug, never caused by input.
    Invariant {
        /// The invariant that was violated.
        what: String,
    },
}

impl BenchError {
    /// Build an [`BenchError::Io`] from what was attempted and the underlying error.
    #[must_use]
    pub fn io(what: impl Into<String>, err: &std::io::Error) -> Self {
        Self::Io {
            what: what.into(),
            message: err.to_string(),
        }
    }

    /// Wrap a framework error, tagged with what was being attempted.
    #[must_use]
    pub fn core(what: impl Into<String>, err: &dyn fmt::Display) -> Self {
        Self::Core {
            what: what.into(),
            message: err.to_string(),
        }
    }

    /// The process exit code: 3 for pin drift, 1 for everything else (2 is clap's usage error).
    #[must_use]
    pub fn exit_code(&self) -> i32 {
        match self {
            Self::PinDrift { .. } => 3,
            _ => 1,
        }
    }
}

impl From<keyword_pir_recipe::RecipeError> for BenchError {
    fn from(e: keyword_pir_recipe::RecipeError) -> Self {
        Self::Recipe {
            message: e.to_string(),
        }
    }
}

impl From<keyword_pir_core::Error> for BenchError {
    fn from(e: keyword_pir_core::Error) -> Self {
        Self::Core {
            what: "framework".to_string(),
            message: e.to_string(),
        }
    }
}

impl fmt::Display for BenchError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::CsvHeaderMismatch {
                path,
                expected,
                found,
            } => write!(
                f,
                "{path}: existing header does not match (expected \"{expected}\", found \"{found}\")"
            ),
            Self::CsvTruncated { path } => write!(
                f,
                "{path}: the file does not end in a newline (a run was killed in the middle of a row); inspect it \
                 and cut the incomplete last line before appending"
            ),
            Self::CsvField { what } => write!(f, "invalid CSV field ({what})"),
            Self::Schema { what } => write!(f, "row does not fit its schema: {what}"),
            Self::Io { what, message } => write!(f, "{what}: {message}"),
            Self::InvalidArgs { what } => write!(f, "invalid arguments: {what}"),
            Self::UnknownRecipe { name } => write!(f, "unknown recipe or variant \"{name}\""),
            Self::Recipe { message } => write!(f, "recipe: {message}"),
            Self::Unpinned { variant } => write!(
                f,
                "\"{variant}\" has no pins yet; run `cargo run --release --locked -p keyword-pir-bench -- pins` first, or pass --allow-unpinned (the row is then non-contract)"
            ),
            Self::PinDrift { variant, details } => {
                write!(f, "pin drift for \"{variant}\": {}", details.join("; "))
            }
            Self::SelfCheckFailed { what } => write!(f, "self-check failed: {what}"),
            Self::SizeMismatch {
                column,
                planned,
                measured,
            } => write!(
                f,
                "size mismatch in {column}: analytic {planned} bytes, measured payload {measured} bytes"
            ),
            Self::MemoryPreflight {
                estimate_gb,
                limit_gb,
            } => write!(
                f,
                "estimated peak memory {estimate_gb:.2} GiB exceeds the {limit_gb:.2} GiB limit"
            ),
            Self::DebugBuild => write!(
                f,
                "refusing to measure a debug build; pass --allow-debug to override"
            ),
            Self::Core { what, message } => write!(f, "{what}: {message}"),
            Self::ContractViolation { what } => write!(f, "contract violation: {what}"),
            Self::ExpectedFailure { code, message } => {
                write!(f, "expected failure {code}: {message}")
            }
            Self::GateFailed { what } => write!(f, "{what}"),
            Self::Invariant { what } => write!(f, "internal invariant violated: {what}"),
        }
    }
}

impl std::error::Error for BenchError {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pin_drift_exits_with_three_and_the_rest_with_one() {
        let drift = BenchError::PinDrift {
            variant: "lanepir-s@256".into(),
            details: vec!["rho: pinned 1, built 2".into()],
        };
        assert_eq!(drift.exit_code(), 3);
        assert_eq!(BenchError::DebugBuild.exit_code(), 1);
        assert!(drift.to_string().contains("rho: pinned 1, built 2"));
    }

    #[test]
    fn display_names_the_failure() {
        let e = BenchError::SizeMismatch {
            column: "query_bytes".into(),
            planned: 8,
            measured: 9,
        };
        assert!(e.to_string().contains("query_bytes"));
        let e = BenchError::CsvTruncated {
            path: "answer.csv".into(),
        };
        assert!(e.to_string().contains("does not end in a newline"));
    }
}

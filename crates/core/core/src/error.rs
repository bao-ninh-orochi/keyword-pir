//! The single error type of every trait method (D9, D54).
use std::borrow::Cow;
use std::error::Error as StdError;
use std::fmt;

/// Result alias used by every fallible method; the error defaults to [`Error`].
pub type Result<T, E = Error> = core::result::Result<T, E>;

/// All failures of the framework. `non_exhaustive`: variants can be added in a minor release.
///
/// There is no `EncodeFailed` (use [`Error::Build`]), no `Config` (use [`Error::InvalidParams`]) and no
/// `MissingCapability` (use [`Error::Unsupported`]).
#[derive(Debug)]
#[non_exhaustive]
pub enum Error {
    /// Invalid parameters, including configuration errors.
    InvalidParams {
        /// What is wrong.
        what: Cow<'static, str>,
    },
    /// A length or shape differs from the expected one.
    ShapeMismatch {
        /// The object whose shape is wrong.
        what: &'static str,
        /// Expected value.
        expected: u64,
        /// Value found.
        got: u64,
    },
    /// An index is at or beyond its bound.
    IndexOutOfRange {
        /// The indexed object.
        what: &'static str,
        /// The offending index.
        index: u64,
        /// Exclusive upper bound.
        bound: u64,
    },
    /// An element is not below the modulus.
    ValueOutOfRange {
        /// The object holding the element.
        what: &'static str,
        /// The offending value.
        value: u64,
        /// The modulus it must stay below.
        modulus: u64,
    },
    /// A size or count would exceed its ceiling; raised before allocating.
    TooLarge {
        /// The buffer or count, with its unit when that is not `u32` words (e.g. `"lane count"`).
        what: &'static str,
        /// The requested amount, in the unit `what` names (`u32` words for a [`crate::Limits`] check).
        words: u64,
        /// The ceiling, in the same unit.
        max: u64,
    },
    /// A capability is missing; always names the capability.
    Unsupported {
        /// The missing capability.
        capability: &'static str,
    },
    /// Sigma_hom: the probes of one key sit in different merge slots.
    Misaligned {
        /// The merge slot of each probe (empty when raised before any key exists).
        slots: Vec<u32>,
    },
    /// Client-preprocessing PIR: the hints are used up.
    Exhausted {
        /// What ran out.
        what: &'static str,
    },
    /// Malformed or truncated wire bytes.
    Wire {
        /// What failed to parse.
        what: &'static str,
    },
    /// An object of another PIR, instance or parameter set.
    Mismatch {
        /// What does not match.
        what: &'static str,
    },
    /// An internal invariant broke: a bug, not bad input.
    Invariant {
        /// The broken invariant.
        what: &'static str,
    },
    /// Encoding or placement failed after `attempts` tries. The shape is fixed (D54, D132): it carries no target or last
    /// `rho` of a failed fit; those numbers are in the `Display` of the plugin's own fit error.
    Build {
        /// What could not be built.
        what: &'static str,
        /// Attempts made.
        attempts: u32,
    },
    /// A plugin-specific error. An external [`KvSource`](crate::KvSource) or a stateful PIR reports its own
    /// failures through it as well.
    Plugin {
        /// Plugin name.
        plugin: &'static str,
        /// The plugin's own error.
        source: Box<dyn StdError + Send + Sync>,
    },
}

/// Payload-free discriminant of [`Error`], for matching in tests and tables.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
#[allow(missing_docs)] // variant names mirror `Error`
pub enum ErrorKind {
    InvalidParams,
    ShapeMismatch,
    IndexOutOfRange,
    ValueOutOfRange,
    TooLarge,
    Unsupported,
    Misaligned,
    Exhausted,
    Wire,
    Mismatch,
    Invariant,
    Build,
    Plugin,
}

/// The one text of the alignment error: shown by every layer, golden-tested in compose.
pub const MISALIGNED_TEXT: &str = "Misaligned: the PIR returns several cells per answer record and Sigma_hom sums the d answers slot by slot, so the d probes of a key must share a slot. The adapter does not guarantee it (a key aligns with probability about L^-(d-1) for L cells per answer). Use a one-record-per-answer PIR (frodo), or a slot-aligned adapter (hashedslots, deferred).";

impl Error {
    /// The discriminant of this error.
    #[must_use]
    pub fn kind(&self) -> ErrorKind {
        match self {
            Error::InvalidParams { .. } => ErrorKind::InvalidParams,
            Error::ShapeMismatch { .. } => ErrorKind::ShapeMismatch,
            Error::IndexOutOfRange { .. } => ErrorKind::IndexOutOfRange,
            Error::ValueOutOfRange { .. } => ErrorKind::ValueOutOfRange,
            Error::TooLarge { .. } => ErrorKind::TooLarge,
            Error::Unsupported { .. } => ErrorKind::Unsupported,
            Error::Misaligned { .. } => ErrorKind::Misaligned,
            Error::Exhausted { .. } => ErrorKind::Exhausted,
            Error::Wire { .. } => ErrorKind::Wire,
            Error::Mismatch { .. } => ErrorKind::Mismatch,
            Error::Invariant { .. } => ErrorKind::Invariant,
            Error::Build { .. } => ErrorKind::Build,
            Error::Plugin { .. } => ErrorKind::Plugin,
        }
    }

    /// Wrap a plugin's own error.
    pub fn plugin<E: StdError + Send + Sync + 'static>(plugin: &'static str, e: E) -> Self {
        Error::Plugin {
            plugin,
            source: Box::new(e),
        }
    }

    /// A missing capability; `capability` names it.
    #[must_use]
    pub fn unsupported(capability: &'static str) -> Self {
        Error::Unsupported { capability }
    }

    /// Invalid parameters or configuration.
    pub fn invalid(what: impl Into<Cow<'static, str>>) -> Self {
        Error::InvalidParams { what: what.into() }
    }

    /// A broken internal invariant.
    #[must_use]
    pub fn invariant(what: &'static str) -> Self {
        Error::Invariant { what }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::InvalidParams { what } => write!(f, "invalid parameters: {what}"),
            Error::ShapeMismatch {
                what,
                expected,
                got,
            } => write!(f, "{what}: expected {expected}, got {got}"),
            Error::IndexOutOfRange { what, index, bound } => {
                write!(f, "{what} {index} out of range (must be < {bound})")
            }
            Error::ValueOutOfRange {
                what,
                value,
                modulus,
            } => {
                write!(f, "{what}: value {value} is not below {modulus}")
            }
            Error::TooLarge { what, words, max } => {
                write!(f, "{what}: {words} exceeds the limit of {max}")
            }
            Error::Unsupported { capability } => write!(f, "unsupported capability: {capability}"),
            Error::Misaligned { slots } => {
                f.write_str(MISALIGNED_TEXT)?;
                if slots.is_empty() {
                    Ok(())
                } else {
                    write!(f, " [probe slots: {slots:?}]")
                }
            }
            Error::Exhausted { what } => write!(f, "exhausted: {what}"),
            Error::Wire { what } => write!(f, "wire format: {what}"),
            Error::Mismatch { what } => write!(f, "mismatch: {what}"),
            Error::Invariant { what } => write!(f, "internal invariant broken: {what}"),
            Error::Build { what, attempts } => {
                write!(f, "could not build {what} after {attempts} attempts")
            }
            Error::Plugin { plugin, source } => write!(f, "{plugin}: {source}"),
        }
    }
}

/// `source()` is `None` for every variant. [`Error::Plugin`] prints its inner error in `Display`, so also
/// returning it from `source()` would make a chain reporter print it twice; the inner error stays reachable
/// through the public `source` field.
impl StdError for Error {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds_and_display() {
        assert_eq!(
            Error::unsupported("additive").kind(),
            ErrorKind::Unsupported
        );
        assert_eq!(Error::invariant("x").kind(), ErrorKind::Invariant);
        assert!(
            Error::Build {
                what: "ribbon",
                attempts: 3
            }
            .to_string()
            .contains("3 attempts")
        );
        assert!(
            Error::Misaligned { slots: vec![] }
                .to_string()
                .starts_with("Misaligned: the PIR returns several cells")
        );
        assert!(
            Error::Misaligned { slots: vec![1, 2] }
                .to_string()
                .ends_with("[probe slots: [1, 2]]")
        );
        let e = Error::plugin("lwe", std::fmt::Error);
        assert_eq!(e.kind(), ErrorKind::Plugin);
    }

    /// The inner error appears in `Display` or in `source()`, never in both (a chain reporter would print it
    /// twice).
    #[test]
    fn plugin_source_is_not_printed_twice() {
        let e = Error::plugin("lwe", fmt::Error);
        let inner = fmt::Error.to_string();
        assert_eq!(e.to_string(), format!("lwe: {inner}"));
        assert!(StdError::source(&e).is_none());
        let Error::Plugin { source, .. } = &e else {
            unreachable!()
        };
        assert_eq!(source.to_string(), inner);
    }

    /// #124: walking the `source()` chain of an error (as an anyhow- or eyre-style reporter does) yields the inner
    /// text once, not once in `Display` and again as the next link.
    #[test]
    fn an_error_chain_has_no_repeated_text() {
        let e = Error::plugin("lwe", fmt::Error);
        let chain: Vec<String> =
            std::iter::successors(Some(&e as &dyn StdError), |e| (*e).source())
                .map(ToString::to_string)
                .collect();
        let inner = fmt::Error.to_string();
        assert_eq!(chain.len(), 1, "{chain:?}");
        assert_eq!(chain.iter().filter(|t| t.contains(&inner)).count(), 1);
    }

    /// One distinct, non-empty `Display` per variant, and units that match the payload.
    #[test]
    fn every_variant_has_its_own_display() {
        let all = [
            Error::invalid("x"),
            Error::ShapeMismatch {
                what: "a",
                expected: 1,
                got: 2,
            },
            Error::IndexOutOfRange {
                what: "a",
                index: 5,
                bound: 4,
            },
            Error::ValueOutOfRange {
                what: "a",
                value: 9,
                modulus: 8,
            },
            Error::TooLarge {
                what: "a",
                words: 9,
                max: 8,
            },
            Error::unsupported("cap"),
            Error::Misaligned { slots: vec![] },
            Error::Exhausted { what: "a" },
            Error::Wire { what: "a" },
            Error::Mismatch { what: "a" },
            Error::invariant("a"),
            Error::Build {
                what: "a",
                attempts: 3,
            },
            Error::plugin("p", fmt::Error),
        ];
        let texts: Vec<String> = all.iter().map(ToString::to_string).collect();
        for (i, t) in texts.iter().enumerate() {
            assert!(!t.is_empty());
            for u in &texts[i + 1..] {
                assert_ne!(t, u);
            }
        }
        let kinds: Vec<_> = all.iter().map(Error::kind).collect();
        for (i, k) in kinds.iter().enumerate() {
            assert!(!kinds[i + 1..].contains(k), "{k:?} repeated");
        }
    }
}

//! The comparisons behind the generated layer-2 tests, as functions, so that both directions (an under-claim and
//! an over-claim) can be tested against the probes without writing a failing `#[test]`.
use crate::entry::{AdapterShape, CompilerSig};
use keyword_pir_core::Caps;
use keyword_pir_erased::AdapterCaps;
use std::fmt;

/// Which side of a witness pair a [`CheckError::Shape`] is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    /// The witness input of a compiler.
    Input,
    /// The witness output of a compiler.
    Output,
}

/// A declaration that disagrees with what the type does. The `Display` text names the entry id.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum CheckError {
    /// A PIR declares a capability its type lacks.
    PirOverClaim {
        /// The entry id.
        id: String,
        /// The capability name.
        flag: &'static str,
    },
    /// A PIR's type has a capability that the entry does not declare.
    PirUnderClaim {
        /// The entry id.
        id: String,
        /// The capability name.
        flag: &'static str,
    },
    /// An adapter's declared and probed capability sets differ.
    AdapterCaps {
        /// The entry id.
        id: String,
        /// Declared and not probed.
        over: Vec<&'static str>,
        /// Probed and not declared.
        under: Vec<&'static str>,
    },
    /// A witness has another shape than the signature says.
    Shape {
        /// The entry id.
        id: String,
        /// Input or output witness.
        side: Side,
        /// The probed shape.
        probed: Option<AdapterShape>,
        /// The declared shape.
        declared: AdapterShape,
    },
    /// The functor rule fails on the witness pair.
    Functor {
        /// The entry id.
        id: String,
        /// What `(in & preserves) | provides` gives.
        want: Vec<&'static str>,
        /// The capabilities of the witness output.
        got: Vec<&'static str>,
    },
}

impl fmt::Display for CheckError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CheckError::PirOverClaim { id, flag } => write!(f, "{id}: over-claims `{flag}`"),
            CheckError::PirUnderClaim { id, flag } => {
                write!(f, "{id}: under-claims `{flag}` (the type implements it)")
            }
            CheckError::AdapterCaps { id, over, under } => {
                write!(f, "{id}: over-claims {over:?}, under-claims {under:?}")
            }
            CheckError::Shape {
                id,
                side,
                probed,
                declared,
            } => {
                let word = match side {
                    Side::Input => "input",
                    Side::Output => "output",
                };
                write!(
                    f,
                    "{id}: the witness {word} has shape {probed:?}, declared {declared:?}"
                )
            }
            CheckError::Functor { id, want, got } => write!(
                f,
                "{id}: out = (in & preserves) | provides gives {want:?}, the witness has {got:?}"
            ),
        }
    }
}

impl std::error::Error for CheckError {}

/// Declared and probed PIR capabilities (`ADDITIVE`, `LINEAR_ANSWER`) must agree. Other flags are metadata.
///
/// # Errors
/// [`CheckError::PirOverClaim`] or [`CheckError::PirUnderClaim`] for the first flag that differs.
pub fn pir_caps_agree(id: &str, declared: Caps, probed: Caps) -> Result<(), CheckError> {
    for (c, name) in [
        (Caps::ADDITIVE, "additive"),
        (Caps::LINEAR_ANSWER, "linear-answer"),
    ] {
        match (declared.contains(c), probed.contains(c)) {
            (true, false) => {
                return Err(CheckError::PirOverClaim {
                    id: id.into(),
                    flag: name,
                });
            }
            (false, true) => {
                return Err(CheckError::PirUnderClaim {
                    id: id.into(),
                    flag: name,
                });
            }
            _ => {}
        }
    }
    Ok(())
}

/// Declared and probed adapter capabilities must agree (`NEEDS_MAP` is metadata and ignored).
///
/// # Errors
/// [`CheckError::AdapterCaps`] with the flags declared but not probed and the other way round.
pub fn adapter_caps_agree(
    id: &str,
    declared: AdapterCaps,
    probed: AdapterCaps,
) -> Result<(), CheckError> {
    let declared = declared.difference(AdapterCaps::NEEDS_MAP);
    if declared == probed {
        return Ok(());
    }
    Err(CheckError::AdapterCaps {
        id: id.into(),
        over: declared.difference(probed).names(),
        under: probed.difference(declared).names(),
    })
}

/// The functor rule on one witness pair: `probed(out) == (probed(in) & preserves) | provides`, and the shapes
/// agree with the signature.
///
/// # Errors
/// [`CheckError::Shape`] when a witness has another shape than the signature, [`CheckError::Functor`] when the
/// capabilities of the output differ from the rule.
pub fn compiler_agrees(
    id: &str,
    sig: &CompilerSig,
    probed_in: (Option<AdapterShape>, AdapterCaps),
    probed_out: (Option<AdapterShape>, AdapterCaps),
) -> Result<(), CheckError> {
    if probed_in.0 != Some(sig.input) {
        return Err(CheckError::Shape {
            id: id.into(),
            side: Side::Input,
            probed: probed_in.0,
            declared: sig.input,
        });
    }
    if probed_out.0 != Some(sig.output) {
        return Err(CheckError::Shape {
            id: id.into(),
            side: Side::Output,
            probed: probed_out.0,
            declared: sig.output,
        });
    }
    let want = sig.out_caps(probed_in.1);
    if want == probed_out.1 {
        return Ok(());
    }
    Err(CheckError::Functor {
        id: id.into(),
        want: want.names(),
        got: probed_out.1.names(),
    })
}

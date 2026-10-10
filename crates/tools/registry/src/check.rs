//! The comparisons behind the generated layer-2 tests, as functions, so that both directions (an under-claim and
//! an over-claim) can be tested against the probes without writing a failing `#[test]`.
use crate::entry::{AdapterShape, CompilerSig};
use keyword_pir_core::Caps;
use keyword_pir_erased::AdapterCaps;

/// Declared and probed PIR capabilities (`ADDITIVE`, `LINEAR_ANSWER`) must agree. Other flags are metadata.
pub fn pir_caps_agree(id: &str, declared: Caps, probed: Caps) -> Result<(), String> {
    for (c, name) in [
        (Caps::ADDITIVE, "additive"),
        (Caps::LINEAR_ANSWER, "linear-answer"),
    ] {
        match (declared.contains(c), probed.contains(c)) {
            (true, false) => return Err(format!("{id}: over-claims `{name}`")),
            (false, true) => {
                return Err(format!(
                    "{id}: under-claims `{name}` (the type implements it)"
                ));
            }
            _ => {}
        }
    }
    Ok(())
}

/// Declared and probed adapter capabilities must agree (`NEEDS_MAP` is metadata and ignored).
pub fn adapter_caps_agree(
    id: &str,
    declared: AdapterCaps,
    probed: AdapterCaps,
) -> Result<(), String> {
    let declared = declared.difference(AdapterCaps::NEEDS_MAP);
    if declared == probed {
        return Ok(());
    }
    let over = declared.difference(probed).names();
    let under = probed.difference(declared).names();
    Err(format!(
        "{id}: over-claims {over:?}, under-claims {under:?}"
    ))
}

/// The functor rule on one witness pair: `probed(out) == (probed(in) & preserves) | provides`, and the shapes
/// agree with the signature.
pub fn compiler_agrees(
    id: &str,
    sig: &CompilerSig,
    probed_in: (Option<AdapterShape>, AdapterCaps),
    probed_out: (Option<AdapterShape>, AdapterCaps),
) -> Result<(), String> {
    if probed_in.0 != Some(sig.input) {
        return Err(format!(
            "{id}: the witness input has shape {:?}, declared {:?}",
            probed_in.0, sig.input
        ));
    }
    if probed_out.0 != Some(sig.output) {
        return Err(format!(
            "{id}: the witness output has shape {:?}, declared {:?}",
            probed_out.0, sig.output
        ));
    }
    let want = sig.out_caps(probed_in.1);
    if want == probed_out.1 {
        return Ok(());
    }
    Err(format!(
        "{id}: out = (in & preserves) | provides gives {:?}, the witness has {:?}",
        want.names(),
        probed_out.1.names()
    ))
}

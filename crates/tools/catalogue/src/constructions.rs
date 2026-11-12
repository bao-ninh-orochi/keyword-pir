//! The four reductions (`ConstructionEntry`): `Sigma_gen`, `Sigma_part`, `Sigma_hom` and `Sigma_lane`. They are framework
//! entries, not plugins, so the registry supplies the values and the catalogue only lists them.
use keyword_pir_core::Result;
use keyword_pir_registry::{Registry, standard_constructions};

/// Add the four constructions.
///
/// # Errors
/// [`keyword_pir_core::Error::InvalidParams`] when one is already registered.
pub fn register(r: &mut Registry) -> Result<()> {
    for c in standard_constructions() {
        r.register_construction(c)?;
    }
    Ok(())
}

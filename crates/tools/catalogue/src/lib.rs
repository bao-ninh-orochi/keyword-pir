//! # keyword-pir-catalogue
//!
//! The explicit plugin list of the framework (milestone F2, D32, D64):
//!
//! - [`builtin`]: a [`Registry`] with every v1 plugin, in one deterministic order. The `register` wrappers are
//!   `declare_*!` blocks in [`pirs`], [`adapters`] and [`compilers`]; each one generates the compile-time bound
//!   checks, the autoref-probe test and the conformance hook of its declared capabilities (layers 1 to 3 of D33).
//! - [`models`]: the plan-only PIRs `model-sqrt` and `model-linear` and the plan-only adapter `index`.
//! - [`assemble()`]: build a keyword PIR from a construction, an erased PIR and an adapter expression at run
//!   time, through the compiler functors and the checked erased newtypes (`07` section 2.3).
//! - [`register_recipes`]: add the zoo triples of resolved recipes, so the matrix can tell `ok` from `ok*`.
//!
//! The crate never produces contract numbers: it depends on no Criterion (D37).
//!
//! A researcher outside the repository ships their own `register` and a three-line `main`:
//!
//! ```ignore
//! let mut r = keyword_pir_catalogue::builtin();
//! my_pir::register(&mut r)?;
//! keyword_pir_cli::main(r)
//! ```
//!
//! Feature `mock` adds the INSECURE `mock`, `toy-bff` and `toy-ribbon-lane` entries of the `tiny-*` smoke recipes.

pub mod adapters;
pub mod assemble;
pub mod compilers;
pub mod constructions;
pub mod convert;
pub mod matrix;
#[cfg(feature = "mock")]
pub mod mock;
pub mod models;
pub mod pirs;

pub use assemble::{
    AdapterValue, AssembleError, FIXED_LANE_RHO, assemble, assemble_adapter, assemble_recipe,
    build_pir, pir_params,
};
pub use convert::{parse_resolved, to_registry_expr};

use keyword_pir_core::{ConstructionKind, Error, Result};
use keyword_pir_recipe::{Construction, Recipe};
use keyword_pir_registry::Registry;

/// The registry of every plugin of the workspace: the PIRs, the leaf adapters, the compilers, the four
/// constructions and the plan-only models. Feature `mock` adds the insecure smoke entries.
///
/// # Panics
/// Never for the shipped entries: registration fails only on a duplicate id, which `catalogue_ids_are_unique`
/// rules out.
#[must_use]
pub fn builtin() -> Registry {
    let mut r = Registry::new();
    let steps: [fn(&mut Registry) -> Result<()>; 5] = [
        pirs::register,
        adapters::register,
        compilers::register,
        constructions::register,
        models::register,
    ];
    for step in steps {
        step(&mut r).expect("the catalogue has no duplicate ids");
    }
    #[cfg(feature = "mock")]
    mock::register(&mut r).expect("the catalogue has no duplicate ids");
    r
}

/// The construction a recipe names, in the registry's terms.
#[must_use]
pub fn construction_kind(c: Construction) -> ConstructionKind {
    match c {
        Construction::Generic => ConstructionKind::Generic,
        Construction::Partite => ConstructionKind::Partite,
        Construction::Homomorphic => ConstructionKind::Homomorphic,
        Construction::Linear => ConstructionKind::Linear,
    }
}

/// Register the zoo triples of `recipes`: for every variant of every keyword recipe that is not a documented
/// why-not (`expect_failure`), one `(construction, PIR, canonical expression)` triple under the base id. Equal
/// triples (the two sizes of one recipe) are registered once. Sweeps are skipped, and so are the smoke recipes
/// tagged `dev` or `mock` (aliases of a named recipe at a small scale).
///
/// # Errors
/// [`Error::InvalidParams`] when a variant does not resolve or its expression has a hole.
pub fn register_recipes(r: &mut Registry, recipes: &[Recipe]) -> Result<()> {
    for recipe in recipes {
        for v in recipe.variants() {
            let res = recipe
                .resolve(v)
                .map_err(|e| Error::invalid(e.to_string()))?;
            let (Some(c), Some(p), Some(a)) =
                (res.construction, res.pir.as_ref(), res.adapter.as_ref())
            else {
                continue;
            };
            if res.expect_failure.is_some() || res.tags.iter().any(|t| t == "dev" || t == "mock") {
                continue;
            }
            let expr = to_registry_expr(a)?.to_string();
            let kind = construction_kind(c);
            let pir = p.kind.as_str();
            let known = r
                .zoo()
                .iter()
                .any(|z| z.construction == kind && z.pir == pir && z.expr == expr);
            if !known {
                r.register_zoo(res.base_id(), kind, pir, &expr)?;
            }
        }
    }
    Ok(())
}

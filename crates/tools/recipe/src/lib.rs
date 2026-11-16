//! Recipe TOML schema, adapter-expression grammar and result schema.
//!
//! This crate is the recipe layer of the keyword-PIR framework (decisions D35, D36, D65, D66, D69, D74, D81, D83). It knows
//! no plugin type: it depends on `keyword-pir-core` (for [`Seed`]), `serde`,
//! `toml` and `sha2` only. The typed dispatcher and the bench consume it.
//!
//! - [`expr`]: the adapter-expression grammar, its parser, canonical printer,
//!   the static table of known ids and parameters, and the D66 function values.
//! - [`recipe`]: the TOML schema, variant expansion, resolution, `recipe_hash`.
//! - [`pins`]: reading and text-preserving writing of `[expect."<variant>"]`.
//! - [`result`]: the JSON sidecar, the CSV column definitions and the comma
//!   mapping of D81 (1).
//!
//! [`Seed`]: keyword_pir_core::Seed

pub mod error;
pub mod expr;
pub mod pins;
pub mod recipe;
pub mod result;

pub use error::{RecipeError, Result, ValueError};
pub use expr::{
    AdapterExpr, ExprError, FIXED_LANE_RHO, Flavor, Param, RhoPolicy, SegmentRule, Span, Value,
};
pub use pins::{PinTable, PinValue};
pub use recipe::{
    Construction, DeltaTarget, FAST_PROFILE_REFUSAL, PirKind, Profile, Recipe, RecipeHash,
    ResolvedRecipe, ShapePolicy, Sweep, VariantId, Workload,
};

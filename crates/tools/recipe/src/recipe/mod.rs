//! The recipe schema `keyword-pir/recipe/v1` (D36, D65, D69, D74).
//!
//! [`Recipe::parse`] reads a recipe file, [`Recipe::variants`] lists its variant ids
//! (`<base>@<value_bytes>[,d<arity>]`), and [`Recipe::resolve`] turns one variant into
//! a [`ResolvedRecipe`]: `${..}` substituted, overrides applied, `auto` resolved,
//! the adapter expression in canonical form, and a `recipe_hash`.
//!
//! Sweeps (`kind = "sweep"`) carry a `[sweep]` table whose `driver` is one of
//! `expand`, `setup`, `appb`, `plan`; each driver has its own strict field set.

use crate::error::RecipeError;
use serde::Deserialize;
use std::fmt;

/// The only schema string of recipe files.
pub const SCHEMA: &str = "keyword-pir/recipe/v1";

/// The store size of the paper (pins and `n_cells` pins apply only here).
pub const PAPER_SCALE_M: u64 = 1_000_000;

/// The range of `pir.kappa`, the bits per matrix element (D50). `catalogue/tests/ranges.rs` checks that the
/// registry states the same range.
pub const PIR_KAPPA_RANGE: (u32, u32) = (1, 16);

/// The largest `pir.n`, the LWE dimension (the smallest is 1; `"auto"` is the scheme default): the limit of the LWE
/// crate (`MAX_LWE_DIM`, which `LwePir` enforces). The registry takes the same bound, so a recipe that parses also
/// builds on the erased path.
pub const PIR_N_MAX: u32 = 8192;

fn schema_err(base: &str, msg: impl fmt::Display) -> RecipeError {
    RecipeError::Schema(format!("{base}: {msg}"))
}
mod ids;
mod parse;
mod resolve;
mod schema;
mod sweep;

pub use ids::{VariantId, valid_base_id};
pub use parse::Recipe;
pub use resolve::{ResolvedChecks, ResolvedPir, ResolvedRecipe, ResolvedStore, parse_master_seed};
pub use schema::{
    Construction, DeltaTarget, FAST_PROFILE_REFUSAL, PirKind, Profile, RecipeHash, ShapePolicy,
    Workload,
};
pub use sweep::{AppbSweep, ExpandSweep, PlanSweep, SetupSweep, Sweep};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawFile {
    schema: String,
    recipe: RawMeta,
    pir: Option<RawPir>,
    adapter: Option<RawAdapter>,
    store: RawStore,
    sweep: Option<toml::Table>,
    seeds: RawSeeds,
    profile: Option<RawProfile>,
    checks: RawChecks,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawMeta {
    id: String,
    title: String,
    construction: Option<String>,
    kind: Option<String>,
    tables: Vec<String>,
    paper: String,
    tags: Vec<String>,
    expect_failure: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawPir {
    id: String,
    kappa: u32,
    /// A number or `"auto"`; read by hand so a wrong type names the field.
    n: Option<toml::Value>,
    shape: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawAdapter {
    expr: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawStore {
    m: u64,
    /// `"synthetic"`, or the refused `{ file = ".." }` table; read by hand so unknown keys are rejected.
    workload: toml::Value,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawSeeds {
    master: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawProfile {
    name: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawChecks {
    present: Option<u32>,
    absent: Option<u32>,
    /// A negative integer or `"none"`; read by hand so a wrong type names the field.
    delta_target: toml::Value,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawVariants {
    value_bytes: Vec<u32>,
    arity: Option<Vec<u32>>,
    #[serde(default)]
    exclude: Vec<toml::Table>,
    #[serde(default, rename = "override")]
    overrides: Vec<RawOverride>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawOverride {
    when: toml::Table,
    set: toml::Table,
}

//! # keyword-pir-registry
//!
//! The catalogue's data model and logic (`07` section 1): entry types, the explicit [`Registry`] aggregator, the
//! `declare_*!` macros that keep capability flags honest, the compatibility matrix and the why-not suggestions.
//!
//! The registry knows no concrete plugin. The v1 `register` wrappers live in `keyword-pir-catalogue`; the
//! tests here register `MockPir` and the testkit toys.
//!
//! - [`Registry`]: `register_pir`, `register_adapter`, `register_compiler`, `register_construction`,
//!   `register_zoo`, lookups.
//! - [`AdapterExpr`], [`Registry::resolve`], [`Registry::evaluate`]: the matrix (`ok`, `ok*`, `cond(code)`,
//!   `no(code)`, stable [`Code`]s).
//! - [`Registry::why_not`]: single-slot edits ranked by distance, then cost.
//! - [`declare_index_pir!`], [`declare_adapter!`], [`declare_compiler!`].

pub mod check;
mod declare;
mod entry;
mod matrix;
mod params;
pub mod probe;
mod registry;
mod whynot;

pub use entry::{
    AdapterEntry, AdapterRequirement, AdapterShape, Cite, CompilerEntry, CompilerSig,
    ConstructionEntry, DecodeKind, EntryKind, EntryMeta, ExpansionInfo, Maturity, PirEntry,
    PpRClass, Predicate, ProbeRule, ShapeHint, ShapeSupport, TauRule, standard_constructions,
};
pub use keyword_pir_erased::AdapterCaps;
pub use matrix::{AdapterDesc, AdapterExpr, Cell, Code, Verdict, code_for_missing, shape_code};
pub use params::{ParamChoice, ParamDefault, ParamMap, ParamSpec, ParamTy, ParamValue};
pub use registry::{Registry, ZooEntry};
pub use whynot::{Edit, Suggestion, WhyNot};

#[doc(hidden)]
pub use keyword_pir_core as kp_core;
#[doc(hidden)]
pub use keyword_pir_erased as kp_erased;

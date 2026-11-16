//! # keyword-pir-compose
//!
//! The compilers (`Interleave`, `Stack`, `OneLane`, `WholeRows`, `LanePlacement`), the four reductions
//! (`GenericReduction`, `PartiteReduction`, `HomomorphicReduction`, `LinearReduction`) and the composition of
//! Theorems 1-4 into a [`Bounds`](keyword_pir_core::Bounds) and of the cost columns into a [`CostReport`](keyword_pir_core::CostReport).
//! Depends on `keyword-pir-core` (and the hash crate for fingerprints) only.
//!
//! Server work is described as "Answer runs k times, each on a database of N cells".
#![warn(missing_debug_implementations)]
pub mod bounds;
pub mod costs;
pub mod inputs;
pub mod interleave;
pub mod laneplace;
pub mod onelane;
pub mod reduction;
pub mod stack;
pub mod wholerows;

pub use bounds::compose_bounds;
pub use costs::compose_costs;
pub use inputs::{AdapterInputs, ComponentInputs, SumInputs};
pub use interleave::{Interleave, InterleaveMap};
pub use laneplace::{LanePlacement, LanePublic, LaneRule};
pub use onelane::{OneLane, OneLanePublic};
pub use reduction::{
    GenericPublic, GenericReduction, GenericServerDb, GenericState, HomomorphicPublic,
    HomomorphicReduction, HomomorphicState, LinearPublic, LinearReduction, LinearServerDb,
    LinearState, PartitePublic, PartiteReduction, PartiteServerDb, PartiteState,
};
pub use stack::{Stack, StackPublic};
pub use wholerows::{RowShape, WholeRows, WholeRowsPublic};

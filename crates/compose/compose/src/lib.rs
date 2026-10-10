//! # keyword-pir-compose
//!
//! The compilers (`Interleave`, `Stack`, `OneLane`, `WholeRows`, `LanePlacement`), the four reductions
//! (`GenericReduction`, `PartiteReduction`, `HomomorphicReduction`, `LinearReduction`) and the composition of
//! Theorems 1-4 into a [`Bounds`] and of the cost columns into a [`CostReport`] (design `05` section 2 and `06`).
//! Depends on `keyword-pir-core` (and the hash crate for fingerprints) only.
//!
//! Server work is described as "Answer runs k times, each on a database of N cells".
pub mod interleave;
pub mod laneplace;
pub mod onelane;
pub mod stack;
pub mod wholerows;

pub use interleave::{Interleave, InterleaveMap};
pub use laneplace::{LanePlacement, LanePublic, LaneRule};
pub use onelane::{OneLane, OneLanePublic};
pub use stack::{Stack, StackPublic};
pub use wholerows::{RowShape, WholeRows, WholeRowsPublic};

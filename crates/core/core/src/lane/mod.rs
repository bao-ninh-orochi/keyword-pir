//! Lane placement in core (`04` section 8, D61): the generic [`Placer`] over a [`LaneStructure`], the placement and
//! rho policies, and the rho-fit utilities [`fit_square`] and [`target_load_no_bump`].
//!
//! Placement and rho fitting are generic over the lane structure, so the plain Ribbon adapter (policy
//! [`PlacementPolicy::Single`]) and compose's `LanePlacement<S>` both use them without depending on each other.
//! The prototype's minimal placer (inline in `kp-compilers::lane`) is replaced by this module; the real
//! `lanepir-ribbon` `placement.rs` / `fit.rs` port fills in the exact statistics.
mod fit;
mod placer;
mod structure;

pub use fit::{FitCandidate, FitError, FitResult, fit_square, target_load_no_bump};
pub use placer::{Offer, Placement, PlacementPolicy, PlacementStats, Placer, RhoPolicy};
pub use structure::{Insertion, LaneRecords, LaneStructure};

#![warn(missing_docs)]
#![doc = include_str!("../README.md")]

// Phase 1 (math only): nothing here is public API yet. The modules are `pub` and hidden from the
// docs so that the integration tests can reach them; the `IndexPir` wrapper (phase 2) is the user
// of these modules and will decide what stays visible. `db`, `noise` and `params` document themselves
// (inner docs); an outer doc here would resolve their intra-doc links from the crate root.

#[doc(hidden)]
pub mod db;
#[doc(hidden)]
pub mod noise;
#[doc(hidden)]
pub mod params;
/// The vendored Spiral (`blyssprivacy/sdk` `lib/spiral-rs`), revised.
#[doc(hidden)]
pub mod spiral;

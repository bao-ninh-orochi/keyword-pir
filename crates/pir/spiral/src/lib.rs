#![warn(missing_docs)]
#![doc = include_str!("../README.md")]

#[doc(hidden)]
pub mod db;
#[doc(hidden)]
pub mod layout;
#[doc(hidden)]
pub mod noise;
#[doc(hidden)]
pub mod params;
mod pir;
pub mod presets;
/// The vendored Spiral (`blyssprivacy/sdk` `lib/spiral-rs`), revised.
#[doc(hidden)]
pub mod spiral;
pub mod wire;
/// YPIR+SP, phase 1: the scalar port at the reference parameters (no `IndexPir` yet).
#[doc(hidden)]
pub mod ypir;

pub use params::SpiralConfig;
pub use pir::{
    PAPER_BOUND_LABEL, RUST_BOUND_LABEL, SALT_LABEL, SpiralClient, SpiralPir, SpiralServerDb,
    SpiralState,
};
pub use wire::{SpiralAnswer, SpiralPublic, SpiralQuery};

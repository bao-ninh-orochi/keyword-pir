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
pub use ypir::pir::{
    BOUND_LABEL as YPIR_BOUND_LABEL, SEED_A_LABEL as YPIR_SEED_A_LABEL,
    SEED_K_LABEL as YPIR_SEED_K_LABEL, YpirSp, YpirSpServerDb, YpirSpState,
};
pub use ypir::wire::{YpirSpAnswer, YpirSpPublic, YpirSpQuery};

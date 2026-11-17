//! # keyword-pir-respire
//!
//! Respire (Burton, Menon, Wu, CCS 2024) as a client-keyed index PIR ([`RespirePir`]), ported from
//! `AMACB/respire` through the author's scalar, safe port in `interleaved-bff-pir`. The crate holds the vendored
//! scheme (`respire::scheme`, `respire::math`), the noise estimator ([`noise`]), the database preprocessing
//! ([`db`]), the parameter sets ([`presets`]) and the wrapper ([`pir`]).
//!
//! Every shape is a Rust type: the parameter set and the database shape `(DIM1, nu2)` are `const` generic parameters
//! of `RespireImpl`, built with the `respire!` macro. `RespirePir<S>` is generic over such a type.

#![warn(missing_docs)]

mod bits;
pub mod db;
pub mod noise;
pub mod params;
pub mod pir;
pub mod presets;
mod secret;
pub mod shape;
// the vendored scheme is hidden from the docs; tests/ drive it directly, and the IndexPir wrapper is its user
#[doc(hidden)]
pub mod respire;

pub use pir::{
    RespireAnswer, RespireClient, RespirePir, RespirePublic, RespireQuery, RespireServer,
    RespireState,
};
pub use presets::{DevShape, ToyShape};
pub use shape::RespireShape;

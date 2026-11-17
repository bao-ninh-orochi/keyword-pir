//! # keyword-pir-respire
//!
//! Respire (Burton, Menon, Wu, CCS 2024) as an index PIR, ported from `AMACB/respire` through
//! the author's scalar, safe port in `interleaved-bff-pir`. **Phase 1: the math only.** This crate
//! holds the vendored scheme (`respire::scheme`, `respire::math`), the noise estimator, the
//! database preprocessing and the shape checks; the `IndexPir` wrapper is phase 2.
//!
//! Every shape is a Rust type: the parameter set and the database shape `(DIM1, nu2)` are `const`
//! generic parameters of `RespireImpl`, built with the `respire!` macro.

#![warn(missing_docs)]

pub mod db;
pub mod noise;
pub mod params;
// phase 1: the vendored scheme is hidden from the docs; tests/ drive it directly, and the
// IndexPir wrapper (phase 2) is its user
#[doc(hidden)]
pub mod respire;

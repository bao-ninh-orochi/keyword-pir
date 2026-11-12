#![doc = include_str!("../README.md")]

// `Limits::DEFAULT` admits 2^31-word (8 GiB) buffers and the allocation and shape arithmetic assumes
// a 64-bit `usize`: on a 32-bit target `vec![0u32; len]` with `len > 2^29` would panic with a
// capacity overflow instead of returning `TooLarge`, so fail at compile time (F-LWEB-13).
#[cfg(not(target_pointer_width = "64"))]
compile_error!("keyword-pir-lwe needs a 64-bit target (usize is used for 2^31-word buffers)");

// The ported modules keep their full, tested API (accessors, test-oracle entry points, error
// variants of the original crate); items only the tests call are not dead code.
#[cfg_attr(not(test), allow(dead_code))]
mod arith;
mod bounds;
#[allow(dead_code)]
mod engine;
#[cfg_attr(not(test), allow(dead_code))]
mod error;
mod kernel;
mod lwe;
#[cfg_attr(not(test), allow(dead_code))]
mod matrix;
mod parallel;
#[cfg_attr(not(test), allow(dead_code))]
mod params;
mod sampler;
mod scheme;
mod size;
mod wire;

#[cfg(test)]
mod engine_tests;
#[cfg(test)]
mod lwe_tests;

pub use engine::answer_rows_per_pass;
pub use lwe::{
    AExpansion, FrodoPir, KernelProfile, LweAnswer, LweClient, LweConfig, LweDb, LwePir,
    LwePrepared, LwePreparedState, LwePublic, LweQuery, LweState, ShapePolicy, SimplePir,
};
pub use params::Centering;
pub use scheme::{ErrorDist, Frodo, LweScheme, Simple};

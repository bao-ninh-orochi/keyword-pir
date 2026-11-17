#![doc = include_str!("../README.md")]

// `Limits::DEFAULT` admits 2^31-word (8 GiB) buffers and the allocation and shape arithmetic assumes
// a 64-bit `usize`: on a 32-bit target `vec![0u32; len]` with `len > 2^29` would panic with a
// capacity overflow instead of returning `TooLarge`, so fail at compile time (F-LWEB-13).
#[cfg(not(target_pointer_width = "64"))]
compile_error!("keyword-pir-lwe needs a 64-bit target (usize is used for 2^31-word buffers)");

// `arith.rs` is verbatim (`ported.lock`) and so cannot carry an item-level allow: `to_canonical` is
// called only by test-only code (`Database::zp_cell`, `into_zp`).
#[cfg_attr(not(test), allow(dead_code))]
mod arith;
mod bounds;
mod double;
mod engine;
mod error;
mod kernel;
mod lwe;
mod matrix;
mod parallel;
mod params;
mod sampler;
mod scheme;
mod size;
mod wire;

#[cfg(test)]
mod engine_tests;
#[cfg(test)]
mod lwe_tests;

pub use double::{
    DoubleAnswer, DoubleClient, DoubleDb, DoublePir, DoublePublic, DoubleQuery, DoubleState,
    MAX_KAPPA as DOUBLE_MAX_KAPPA,
};
pub use engine::answer_rows_per_pass;
pub use lwe::{
    AExpansion, FrodoPir, KernelProfile, LweAnswer, LweClient, LweConfig, LweDb, LwePir,
    LwePrepared, LwePreparedState, LwePublic, LweQuery, LweState, ShapePolicy, SimplePir,
};
pub use params::Centering;
pub use scheme::{ErrorDist, Frodo, LweScheme, Simple};

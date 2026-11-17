#![doc = include_str!("../README.md")]

// Sizes and indices are `usize` arithmetic over buffers of up to `Limits::DEFAULT` words (8 GiB).
#[cfg(not(target_pointer_width = "64"))]
compile_error!(
    "keyword-pir-rms24 needs a 64-bit target (usize is used for buffers of up to 8 GiB)"
);

mod client;
mod messages;
mod pack;
mod params;
mod pir;
mod server;
mod utils;

#[cfg(test)]
mod protocol_tests;

pub use client::{Client as Rms24Client, QueryState as Rms24State};
pub use messages::{Query as Rms24Query, Response as Rms24Answer};
pub use params::{MAX_BLOCK_SIZE, Params as Rms24Params};
pub use pir::{Rms24Pir, Rms24Public, SALT_LABEL};
pub use server::Server as Rms24Db;

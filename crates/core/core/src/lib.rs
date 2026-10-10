//! # keyword-pir-core
//!
//! The leaf crate of the keyword-PIR trait graph (design `04-core-and-index-pir.md`). This part defines the
//! vocabulary: cells, matrices, seeds, the build context, the wire format, errors, sizes, the payload codec and the
//! key-value source.
//!
//! Terminology: a **cell** is one element of `C = Z_p^w`; an **element** is one scalar of `Z_p`. Server work is
//! "Answer runs k times, each on a database of N cells".
//!
//! Core depends only on `keyword-pir-hash` and `rand_core` 0.10. Randomness is `R: CryptoRng + ?Sized`
//! ([`rand_core::CryptoRng`]); there is no `RngCore` anywhere (deprecated in `rand_core` 0.10).

pub mod cells;
pub mod codec;
pub mod ct;
pub mod ctx;
pub mod error;
pub mod kv;
pub mod prob;
pub mod report;
pub mod rng;
pub mod seed;
pub mod wire;

pub use cells::{
    CellArray, CellMatrix, DbShape, Geometry, LaneView, LaneViewMut, Limits, MatrixShape,
    PlainSpace, Probe, QueryVector, RelaxedDb,
};
pub use codec::PayloadCodec;
pub use ctx::{BuildCtx, PhaseRecord, Stopwatch};
pub use error::{Error, ErrorKind, Result};
pub use kv::{KvSource, VecKv};
pub use prob::Log2Prob;
pub use rand_core;
pub use report::{EncodeReport, SetupReport};
pub use rng::RngRef;
pub use seed::Seed;
pub use wire::Wire;

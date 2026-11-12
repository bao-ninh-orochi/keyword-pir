//! # keyword-pir-zoo
//!
//! The typed visitor dispatcher (D34, D65): every zoo recipe becomes a monomorphic `KeywordPir` value, so the
//! paper's rows and the CLI zoo share machine code and the timed call is the typed `K::answer`.
//!
//! - [`recipes`]: the `recipes/*.toml` files, embedded at compile time.
//! - [`params`]: recipe values mapped onto plugin constructors.
//! - [`arms`]: [`dispatch`], the arm table [`ARMS`], the [`KeywordVisitor`] and [`BenchKeyword`] traits.
//! - [`workload`]: the one synthetic store (`workload = "synthetic"`) of the bench and the CLI.
//! - [`pins`]: the pinned facts of a built shape and the one drift check of the bench and the CLI.
//!
//! Feature `mock` adds the four MockPir arms of the `tiny-*` recipes; they are INSECURE and their rows carry
//! `insecure = 1` (D68).
//!
//! Server work is described as "Answer runs k times, each on a database of N cells".

pub mod arms;
pub mod params;
pub mod pins;
pub mod recipes;
pub mod workload;

pub use arms::{
    ARMS, AggProbe, ArmInfo, ArmKey, BenchKeyword, KeywordVisitor, ShapeProbe, arm_key_of,
    dispatch, has_arm,
};
pub use pins::{PIN_KEYS, PinFacts};
pub use recipes::{EMBEDDED, embedded_text, load_embedded};
pub use workload::{MaterializedKv, SyntheticKv, absent_key_bytes, key_bytes};

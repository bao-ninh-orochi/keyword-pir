//! # keyword-pir-testkit
//!
//! Test kit: `MockPir`, toy adapters, conformance macros, statistics and negative controls. A
//! dev-dependency of every plugin crate; it depends on `keyword-pir-core` and `keyword-pir-hash` only.
//!
//! - [`mock`], [`rlwe`], [`wrappers`]: the insecure exact PIR, an RLWE-like additive PIR, `Counting<P>` and the
//!   keyword-PIR mutants.
//! - [`toys`]: the toy adapters and lane structures, and their deliberate bugs.
//! - [`checks`]: one generic function per property; the macros ([`index_pir_conformance!`] and the others) are
//!   one-line wrappers around them.
//! - [`stats`]: Clopper-Pearson intervals at alpha = 1e-6 and the two assertions built on them.
//! - [`knobs`]: tiers (`KWPIR_TESTKIT_PROFILE`), seeds (`KWPIR_TESTKIT_SEED`) and [`Failure`].
#![warn(missing_debug_implementations)]
pub mod checks;
pub mod data;
pub mod knobs;
pub mod kv;
mod macros;
pub mod mock;
pub mod rlwe;
pub mod smoke;
pub mod stats;
pub mod toys;
pub mod wrappers;

pub use knobs::{Check, Failure, FailureKind, Knobs, Tier};
pub use kv::SyntheticKv;
pub use mock::{FailureModel, MockIndexOnly, MockPir, SizeModel};

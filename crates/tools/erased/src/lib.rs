//! # keyword-pir-erased
//!
//! The erased layer (milestone F2): run-time composition of PIRs and adapters that the typed core cannot
//! express because the combination is only known at run time (the CLI, `assemble`, the matrix test).
//!
//! - [`DynPir`]: one erased PIR that implements `IndexPir`, `AdditivePir` and `LinearAnswerPir` (D62).
//! - [`Msg`], [`DynPublic`]: erased wire values; a `Public` is decoded, validated and cached once.
//! - Erased adapters: [`DynAdapter`] and the checked newtypes (`DynPartite`, `DynMergeable`, ...) with `try_new`
//!   (D33a, D63), plus [`DynLinearAdapter`] and [`DynLaneStructure`].
//! - [`ErasedKeywordPir`] and [`Erase`]: the keyword-level object.
//!
//! The typed path stays the one that is timed; rows with `path = dyn` never enter paper tables (D34).
//!
//! # Compile-fail controls
//!
//! A capability can be declared only by a type that has it. The control compiles; the next block must not.
//!
//! ```
//! use keyword_pir_core::AdditivePir;
//! use keyword_pir_erased::erase;
//! fn control<P: AdditivePir + Send + Sync + 'static>(p: P) {
//!     let _ = erase(p).additive().finish();
//! }
//! ```
//!
//! ```compile_fail
//! use keyword_pir_core::IndexPir;
//! use keyword_pir_erased::erase;
//! fn over_claim<P: IndexPir + Send + Sync + 'static>(p: P) {
//!     let _ = erase(p).additive().finish();
//! }
//! ```
//!
//! The checked newtypes implement exactly the markers they name: `DynMergeable` is `Mergeable`, `DynPartite` is
//! not.
//!
//! ```
//! use keyword_pir_core::Mergeable;
//! fn needs<A: Mergeable>() {}
//! needs::<keyword_pir_erased::DynMergeable>();
//! ```
//!
//! ```compile_fail
//! use keyword_pir_core::Mergeable;
//! fn needs<A: Mergeable>() {}
//! needs::<keyword_pir_erased::DynPartite>();
//! ```

pub mod adapter;
pub mod keyword;
pub mod linear;
pub mod pir;
mod wire;

pub use adapter::{
    AdapterBuilder, AdapterCaps, AsDynAdapter, DynAdapter, DynMergeable, DynPartite,
    DynPartiteMergeable, DynPartitePick, DynSum, DynUnitWindowedPick, DynUnitWindowedSum,
    DynWindowed, DynWindowedMergeable, DynWindowedPick, DynWindowedSum, ErasedAdapter,
    ErasedEncoded, PrivateBox, erase_adapter,
};
pub use keyword::{Erase, ErasedKeywordPir, ErasedKeywordSetup, TraceTree};
pub use linear::{
    DynAdapterAny, DynItem, DynLaneStructure, DynLinearAdapter, ErasedLaneStructure,
    ErasedLinearAdapter, ErasedLinearEncoded, LaneBox,
};
pub use pir::{
    Builder, ClientBox, DynPir, ErasedAdditive, ErasedCore, ErasedLinear, ErasedSetup, PartialBox,
    ServerBox, StateBox, erase,
};
pub use wire::{DynPublic, ErasedWire, FRAMING_BYTES, Msg};

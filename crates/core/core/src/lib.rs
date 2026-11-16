//! # keyword-pir-core
//!
//! The leaf crate of the keyword-PIR trait graph (the design is `docs/design.md`, the binding log
//! `docs/decisions.md`). It defines the vocabulary (cells, matrices, seeds, build context, wire format,
//! errors, sizes, bounds, plans, capability flags, report types), the generic lane-placement machinery
//! ([`lane`]), the adapter-family traits ([`adapter`]), three index-PIR traits ([`IndexPir`], [`AdditivePir`]
//! and [`LinearAnswerPir`]) and the keyword-PIR trait [`KeywordPir`].
//!
//! Terminology: a **cell** is one element of `C = Z_p^w`; an **element** is one scalar of `Z_p`. Server work is
//! "Answer runs k times, each on a database of N cells".
//!
//! Core depends only on `keyword-pir-hash` and `rand_core` 0.10. Randomness is `R: CryptoRng + ?Sized` ([`rand_core::CryptoRng`]); there is
//! no `RngCore` anywhere (deprecated in `rand_core` 0.10).
//!
//! # Compile-fail controls
//!
//! A capability bound that is not met names the fix. The control below compiles; the next block must not.
//!
//! ```
//! use keyword_pir_core::{Adapter, Partite};
//! fn needs_partite<A: Partite>() {}
//! fn control<A: Partite>() { needs_partite::<A>() }
//! ```
//!
//! ```compile_fail
//! use keyword_pir_core::{Adapter, Partite};
//! fn needs_partite<A: Partite>() {}
//! fn not_partite<A: Adapter>() { needs_partite::<A>() }
//! ```
#![warn(missing_debug_implementations)]

pub mod adapter;
pub mod bounds;
pub mod cells;
pub mod codec;
pub mod cost;
pub mod ct;
pub mod ctx;
pub mod error;
pub mod keyword;
pub mod kv;
pub mod lane;
pub mod num;
pub mod pir;
pub mod plan;
pub mod prob;
pub mod report;
pub mod rng;
pub mod seed;
pub mod wire;

pub use adapter::{
    Adapter, Encoded, FixedGeometry, LinearAdapter, LinearEncoded, LinearGeometry, Mergeable,
    Partite, PickDecode, SumDecode, UnitWindowed, Window, Windowed, sum_decode,
};
pub use bounds::{BoundLabel, BoundSum, BoundTerm, Bounds, BudgetRule, EpsRule, ReductionOverhead};
pub use cells::{
    CellArray, CellMatrix, DbShape, Geometry, LaneView, LaneViewMut, Limits, MatrixShape,
    PlainSpace, Probe, QueryVector, RelaxedDb,
};
pub use codec::PayloadCodec;
pub use cost::{CostOrigin, CostReport, Drift, DriftClass, Table2Row};
pub use ctx::{BuildCtx, PhaseRecord, Stopwatch};
pub use error::{Error, ErrorKind, MISALIGNED_TEXT, Result};
pub use keyword::{KeywordPir, KeywordPlan, KeywordSetup, Note, NoteLevel};
pub use kv::{KeySet, KvSource, VecKv, check_distinct, duplicate_key, first_duplicate};
pub use pir::{AdditivePir, Alignment, IndexPir, LinearAnswerPir, PirSetup};
pub use plan::{
    AdapterBounds, AdapterPlan, AlignmentHint, Basis, BoundForm, Caps, ConstructionKind,
    LinearPlan, PirBounds, PirInfo, Plan, PlanBasis, Profile, SecurityClaim, Sizes, StoreShape,
    Work,
};
pub use prob::Log2Prob;
pub use rand_core;
pub use report::{EncodeReport, SetupReport};
pub use rng::RngRef;
pub use seed::Seed;
pub use wire::Wire;

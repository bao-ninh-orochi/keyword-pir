//! # keyword-pir
//!
//! The facade crate: one dependency and one `use` for the user-facing API of the keyword-PIR framework.
//!
//! A keyword PIR is a triple (construction, index PIR, adapter). [`prelude`] re-exports the core types and traits,
//! the compilers and the four reductions of `keyword-pir-compose`, the two LWE index PIRs, the six adapters and the
//! recipe parser. Feature `testkit` also re-exports the testkit as `keyword_pir::testkit`.
//!
//! # Query randomness must be fresh and secret
//!
//! `Seed` makes the *public* part of a scheme reproducible: the same `(config, db, seed)` gives the same `Setup`.
//! The generator you pass to `query` is the opposite. It supplies the client's LWE secrets and errors, so it must
//! be a cryptographic generator seeded from the operating system for every client, and never a constant or
//! anything the server can guess: anyone who can recompute that generator recomputes the secrets and reads the
//! queried index off the query. The examples below use a fixed seed only because a doc test must be
//! reproducible. In real code, seed it from the OS:
//!
//! ```ignore
//! // rand_chacha with its `os_rng` feature (or `rand::rng()`):
//! let mut rng = ChaCha20Rng::from_os_rng();
//! ```
//!
//! # Example
//!
//! A tiny scheme end to end: FrodoPIR at a toy LWE dimension over hash-to-bins, built by the generic reduction.
//!
//! ```
//! use keyword_pir::prelude::*;
//! use keyword_pir::rand_core::SeedableRng;
//! use rand_chacha::ChaCha20Rng;
//!
//! # fn main() -> Result<()> {
//! // 32 keys with 4-byte values.
//! let pairs: Vec<(Vec<u8>, Vec<u8>)> = (0u32..32)
//!     .map(|i| (format!("key{i}").into_bytes(), i.to_le_bytes().to_vec()))
//!     .collect();
//! let kv = VecKv::new(4, pairs)?;
//!
//! // Toy dimension for speed; the paper rows use the defaults (`n = 1566` for FrodoPIR).
//! let pir = FrodoPir::new(PlainSpace::pow2(8)?)?.with_lwe_dim(64);
//! let scheme = GenericReduction::new(pir, HashBins::new(4.0, 64)?);
//!
//! // TOY ONLY: a fixed seed keeps this doc test reproducible. A real client seeds this generator from the OS
//! // (see "Query randomness" above): a query generator that anyone can recompute reveals the queried key.
//! let mut rng = ChaCha20Rng::seed_from_u64(1);
//! let mut ctx = BuildCtx::new(Seed::from_u64(7));
//! let KeywordSetup { public, mut client, server, .. } = scheme.setup(&kv, &mut ctx, &mut rng)?;
//!
//! let (query, state) = scheme.query(&public, &mut client, b"key5", &mut rng)?;
//! let answer = scheme.answer(&public, &server, &query)?;
//! let value = scheme.recover(&public, &mut client, state, &answer)?;
//! assert_eq!(value, Some(5u32.to_le_bytes().to_vec()));
//!
//! // An absent key gives the paper's bottom.
//! let (query, state) = scheme.query(&public, &mut client, b"absent", &mut rng)?;
//! let answer = scheme.answer(&public, &server, &query)?;
//! assert_eq!(scheme.recover(&public, &mut client, state, &answer)?, None);
//! # Ok(())
//! # }
//! ```
//!
//! # LanePIR
//!
//! The paper's headline scheme, any-lane Ribbon under the linear reduction (`Sigma_lane`), needs only this crate:
//! the row policy, the lane structure and the types of the adapter traits are in the prelude.
//!
//! ```
//! use keyword_pir::prelude::*;
//! use keyword_pir::rand_core::SeedableRng;
//! use rand_chacha::ChaCha20Rng;
//!
//! # fn main() -> Result<()> {
//! let pairs: Vec<(Vec<u8>, Vec<u8>)> = (0u32..300)
//!     .map(|i| (format!("key{i}").into_bytes(), i.to_le_bytes().to_vec()))
//!     .collect();
//! let kv = VecKv::new(4, pairs)?;
//!
//! // SimplePIR at a toy dimension; the paper rows use `n = 1275`.
//! let pir = SimplePir::new(PlainSpace::pow2(8)?)?.with_lwe_dim(64);
//! // Any-lane Ribbon: window eta = 4, L0 = 0, the row count by the square fit at fill 0.99.
//! let adapter =
//!     LanePlacement::any_lane(RibbonLanes::<u128>::new(), 4, 0, RhoPolicy::FitSquare { fill: 0.99 })?;
//! let scheme = LinearReduction::new(pir, adapter)?;
//!
//! // TOY ONLY: see "Query randomness must be fresh and secret".
//! let mut rng = ChaCha20Rng::seed_from_u64(1);
//! let mut ctx = BuildCtx::new(Seed::from_u64(7));
//! let KeywordSetup { public, mut client, server, .. } = scheme.setup(&kv, &mut ctx, &mut rng)?;
//!
//! let (query, state) = scheme.query(&public, &mut client, b"key5", &mut rng)?;
//! let answer = scheme.answer(&public, &server, &query)?;
//! assert_eq!(scheme.recover(&public, &mut client, state, &answer)?, Some(5u32.to_le_bytes().to_vec()));
//!
//! let (query, state) = scheme.query(&public, &mut client, b"absent", &mut rng)?;
//! let answer = scheme.answer(&public, &server, &query)?;
//! assert_eq!(scheme.recover(&public, &mut client, state, &answer)?, None);
//! # Ok(())
//! # }
//! ```
#![warn(missing_docs)]

/// The `rand_core` of the framework (0.10), for the generator that `query` takes. It is exported at the root, not in
/// the prelude: a glob import of the prelude would otherwise shadow the `rand_core` of your own dependencies.
pub use keyword_pir_core::rand_core;

/// The user-facing API: `use keyword_pir::prelude::*;`.
pub mod prelude {
    pub use keyword_pir_core::{
        Adapter, AdapterBounds, AdapterPlan, AdditivePir, Alignment, BuildCtx, CellArray,
        CostReport, EncodeReport, Encoded, Error, ErrorKind, IndexPir, KeywordPir, KeywordPlan,
        KeywordSetup, KvSource, LinearAdapter, LinearAnswerPir, Log2Prob, Mergeable, Partite,
        PayloadCodec, PickDecode, PirSetup, PlainSpace, Plan, Result, Seed, StoreShape, SumDecode,
        UnitWindowed, VecKv, Window, Windowed, Wire, sum_decode,
    };
    pub use keyword_pir_core::{Bounds, ConstructionKind, RngRef};
    // What the adapter, PIR and linear traits above name in their signatures, and the lane policies the
    // placement compilers take, so a facade-only user can implement and call them (LanePIR needs `RhoPolicy`).
    pub use keyword_pir_core::lane::{LaneStructure, PlacementPolicy, RhoPolicy};
    pub use keyword_pir_core::{
        Caps, CellMatrix, DbShape, Geometry, Limits, LinearEncoded, LinearGeometry, LinearPlan,
        MatrixShape, PirInfo, Probe, QueryVector, RelaxedDb, Sizes,
    };

    pub use keyword_pir_compose::{
        GenericReduction, HomomorphicReduction, Interleave, LanePlacement, LaneRule,
        LinearReduction, OneLane, PartiteReduction, RowShape, Stack, WholeRows, compose_bounds,
        compose_costs,
    };

    pub use keyword_pir_lwe::{Centering, FrodoPir, KernelProfile, LwePir, ShapePolicy, SimplePir};

    pub use keyword_pir_bff::Bff;
    pub use keyword_pir_bins::HashBins;
    pub use keyword_pir_mphf::{Mphf, MphfAlgo};
    pub use keyword_pir_pla::Pla;
    pub use keyword_pir_ribbon::{Ribbon, RibbonLanes, U256};
    pub use keyword_pir_scf::{Scf, SegmentRule};

    pub use keyword_pir_recipe::{AdapterExpr, Recipe, ResolvedRecipe};
}

/// The test kit: `MockPir`, toy adapters, conformance macros (feature `testkit`).
#[cfg(feature = "testkit")]
pub use keyword_pir_testkit as testkit;

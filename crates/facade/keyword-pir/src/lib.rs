//! # keyword-pir
//!
//! The facade crate: one dependency and one `use` for the user-facing API of the keyword-PIR framework.
//!
//! A keyword PIR is a triple (construction, index PIR, adapter). [`prelude`] re-exports the core types and traits,
//! the compilers and the four reductions of `keyword-pir-compose`, the two LWE index PIRs, the six adapters and the
//! recipe parser. Feature `testkit` also re-exports the testkit as `keyword_pir::testkit`.
//!
//! # Example
//!
//! A tiny scheme end to end: FrodoPIR at a toy LWE dimension over hash-to-bins, built by the generic reduction.
//!
//! ```
//! use keyword_pir::prelude::*;
//! use rand_chacha::ChaCha20Rng;
//! use rand_chacha::rand_core::SeedableRng;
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
#![warn(missing_docs)]

/// The user-facing API: `use keyword_pir::prelude::*;`.
pub mod prelude {
    pub use keyword_pir_core::{
        Adapter, AdapterBounds, AdapterPlan, AdditivePir, Alignment, BuildCtx, CellArray,
        CostReport, EncodeReport, Encoded, Error, ErrorKind, IndexPir, KeywordPir, KeywordPlan,
        KeywordSetup, KvSource, LinearAdapter, LinearAnswerPir, Log2Prob, Mergeable, Partite,
        PayloadCodec, PickDecode, PirSetup, PlainSpace, Plan, Result, Seed, StoreShape, SumDecode,
        UnitWindowed, VecKv, Window, Windowed, Wire, sum_decode,
    };
    pub use keyword_pir_core::{Bounds, ConstructionKind, RngRef, rand_core};

    pub use keyword_pir_compose::{
        GenericReduction, HomomorphicReduction, Interleave, LanePlacement, LaneRule,
        LinearReduction, OneLane, PartiteReduction, RowShape, Stack, WholeRows, compose_bounds,
        compose_costs,
    };

    pub use keyword_pir_lwe::{FrodoPir, LwePir, ShapePolicy, SimplePir};

    pub use keyword_pir_bff::Bff;
    pub use keyword_pir_bins::HashBins;
    pub use keyword_pir_mphf::{Mphf, MphfAlgo};
    pub use keyword_pir_pla::Pla;
    pub use keyword_pir_ribbon::{Ribbon, RibbonLanes};
    pub use keyword_pir_scf::{Scf, SegmentRule};

    pub use keyword_pir_recipe::{AdapterExpr, Recipe, ResolvedRecipe};
}

/// The test kit: `MockPir`, toy adapters, conformance macros (feature `testkit`).
#[cfg(feature = "testkit")]
pub use keyword_pir_testkit as testkit;

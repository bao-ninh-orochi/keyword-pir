//! `index_pir_conformance!`: the laws of `IndexPir`.
use super::*;
use crate::data::const_cells;

/// The three databases of a size: random, all-zero and all-max cells. Kind `0` draws from `rng`.
fn db_of<R: CryptoRng + ?Sized>(
    space: PlainSpace,
    kind: u32,
    n: u64,
    rng: &mut R,
) -> Result<CellArray> {
    match kind {
        0 => random_cells(space, W, n, rng),
        1 => const_cells(space, W, n, 0),
        _ => const_cells(space, W, n, space.mask()),
    }
}

mod metadata;
mod purity;
mod roundtrip;
mod wire_state;

pub use metadata::{client_init_ok, metadata_total, plan_matches_pp, upload_matches_caps};
pub use purity::{
    client_secrets_from_rng_only, query_shape_independent, server_pure, setup_is_pure,
};
pub use roundtrip::{edge_errors, roundtrip};
pub use wire_state::{state_single_use, stateful_budget, wire};

//! `adapter_conformance!`: the invariants A1-A9 (prefixed `ADP-`).
use super::*;
use crate::kv::SyntheticKv;

/// A built store: the source, the codec and the adapter's output.
pub(crate) struct Built<A: Adapter> {
    pub kv: SyntheticKv,
    pub codec: PayloadCodec,
    pub enc: Encoded<A>,
}

/// Encode a synthetic store of `m` pairs.
pub(crate) fn build<A: Adapter>(
    a: &A,
    k: &Knobs,
    m: usize,
    seed: u64,
    threads: usize,
) -> Result<Built<A>> {
    let kv = SyntheticKv::new(m, k.value_len, &k.suite);
    let codec = PayloadCodec::new(
        a.fingerprint_bits(),
        u32::try_from(k.value_len).map_err(|_| Error::invalid("value length"))?,
        k.space(),
    )?;
    let mut ctx = BuildCtx::new(Seed::from_u64(seed)).with_threads(threads);
    let enc = a.encode(&kv, &codec, &mut ctx)?;
    Ok(Built { kv, codec, enc })
}

/// The cells `probes` name in `db`, or `None` if one is out of range.
pub(crate) fn cells_of<'a>(db: &'a RelaxedDb, probes: &[Probe]) -> Option<Vec<&'a [u16]>> {
    probes.iter().map(|p| db.cell(p)).collect()
}

/// Locate, fetch the cells from the relaxed database and decode.
pub(crate) fn lookup<A: Adapter>(
    a: &A,
    pp: &A::Public,
    db: &RelaxedDb,
    key: &[u8],
) -> Option<Vec<u8>> {
    let mut probes = Vec::new();
    a.locate(pp, key, &mut probes);
    let cells = cells_of(db, &probes)?;
    a.decode(pp, key, &cells)
}

/// Independent setups of the statistical branch of `present_decode` (D84 (7)): failures of keys of one build
/// are not independent, so a `delta_R` above `2^-30` is tested over this many builds with fresh seeds.
pub const STAT_SETUPS: u32 = 16;

mod decode;
mod edge;
mod purity;

pub use decode::{absent_fp_rate, present_decode};
pub use edge::{config_mismatch, edge_stores, no_panic_lite};
pub use purity::{deterministic, locate_total, plan_matches_build, public_only};

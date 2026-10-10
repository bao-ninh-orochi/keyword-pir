//! The four reductions, one wrapper type per construction (D2): a blanket `impl KeywordPir for (P, A)` per
//! capability would be E0119, and a combination compiles exactly when the capability bounds hold. Step tags in
//! comments are `[F2.S1]` = Figure 2, Setup step 1, and so on.
use keyword_pir_core::*;

mod generic;
mod hom;
mod linear;
mod partite;

pub use generic::{GenericPublic, GenericReduction, GenericServerDb, GenericState};
pub use hom::{HomomorphicPublic, HomomorphicReduction, HomomorphicState};
pub use linear::{LinearPublic, LinearReduction, LinearServerDb, LinearState};
pub use partite::{PartitePublic, PartiteReduction, PartiteServerDb, PartiteState};

/// An internal invariant check: `Error::Invariant` rather than indexing (ONR-005).
pub(crate) fn require(ok: bool, what: &'static str) -> Result<()> {
    if ok {
        Ok(())
    } else {
        Err(Error::invariant(what))
    }
}

/// The codec of a store (D56): `PayloadCodec::new(f, value bytes, pir.plain_space())`.
pub(crate) fn codec_for(f: u32, space: PlainSpace, kv: &dyn KvSource) -> Result<PayloadCodec> {
    PayloadCodec::new(
        f,
        u32::try_from(kv.value_len()).map_err(|_| Error::invalid("value length"))?,
        space,
    )
}

/// Encode with the adapter's own child context and absorb its phase log.
pub(crate) fn encode_probe<A: Adapter>(
    a: &A,
    kv: &dyn KvSource,
    codec: &PayloadCodec,
    ctx: &mut BuildCtx,
) -> Result<Encoded<A>> {
    let mut c = ctx.child("adapter");
    let e = a.encode(kv, codec, &mut c)?;
    ctx.absorb(c, None);
    Ok(e)
}

/// The adapter plan rebuilt from a built `pp_R` (parts from the built geometry, bounds from `bounds(pp)`).
pub(crate) fn built_probe_plan<A: Adapter>(a: &A, pp: &A::Public, m: u64) -> AdapterPlan {
    let codec = a.codec(pp);
    let geo = a.geometry(pp);
    let base = a.plan(
        StoreShape {
            m,
            value_bytes: codec.value_bytes(),
        },
        &codec,
    );
    let slots = u64::from(geo.cell_width / codec.width().max(1)).max(1);
    AdapterPlan {
        d: u32::try_from(a.probes()).unwrap_or(u32::MAX),
        expansion: geo.total_cells().saturating_mul(slots) as f64 / m.max(1) as f64,
        cell_width: geo.cell_width,
        parts: geo.part_lens,
        bounds: a.bounds(pp),
        seed_bytes: (pp.payload_len() as u64).saturating_sub(base.map_bytes),
        map_bytes: base.map_bytes,
        aux_bytes: base.aux_bytes,
        basis: PlanBasis::Model,
        window: None,
    }
}

/// The linear plan rebuilt from a built `pp_R`.
pub(crate) fn built_linear_plan<L: LinearAdapter>(l: &L, pp: &L::Public, m: u64) -> LinearPlan {
    let codec = l.codec(pp);
    let g = l.geometry(pp);
    let base = l.plan(
        StoreShape {
            m,
            value_bytes: codec.value_bytes(),
        },
        &codec,
    );
    LinearPlan {
        rows: g.rows,
        lanes: g.lanes,
        cell_width: g.cell_width,
        expansion: f64::from(g.rows) * f64::from(g.lanes) / m.max(1) as f64,
        bounds: l.bounds(pp),
        seed_bytes: (pp.payload_len() as u64).saturating_sub(base.map_bytes),
        map_bytes: base.map_bytes,
        aux_bytes: base.aux_bytes,
        basis: PlanBasis::Model,
    }
}

/// Append zero cells so that every part has as many cells as the longest (`requires_equal_parts`, D28). The
/// padding is counted in the costs.
pub(crate) fn pad_zero_cells(parts: Vec<CellArray>) -> Result<Vec<CellArray>> {
    let max = parts.iter().map(CellArray::len).max().unwrap_or(0);
    parts
        .into_iter()
        .map(|p| {
            let (space, w, missing) = (p.space(), p.width(), max - p.len());
            let mut data = p.into_data();
            let extra = usize::try_from(missing * u64::from(w))
                .map_err(|_| Error::invalid("padding too large"))?;
            data.resize(data.len() + extra, 0);
            CellArray::new(space, w, data)
        })
        .collect()
}

/// Zero cells the equal-part padding adds for these part lengths.
pub(crate) fn padding_of(part_lens: &[u64]) -> u64 {
    let max = part_lens.iter().copied().max().unwrap_or(0);
    part_lens.iter().map(|&l| max - l).sum()
}

/// The part lengths after the optional padding, as the PIR instances see them.
pub(crate) fn padded_lens(part_lens: &[u64], equal: bool) -> Vec<u64> {
    let max = part_lens.iter().copied().max().unwrap_or(0);
    part_lens
        .iter()
        .map(|&l| if equal { max } else { l })
        .collect()
}

pub(crate) fn refs(v: &[Vec<u16>]) -> Vec<&[u16]> {
    v.iter().map(Vec::as_slice).collect()
}

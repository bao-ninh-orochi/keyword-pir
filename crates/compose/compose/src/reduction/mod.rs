//! The four reductions, one wrapper type per construction (D2): a blanket `impl KeywordPir for (P, A)` per
//! capability would be E0119, and a combination compiles exactly when the capability bounds hold. Step tags in
//! comments are `[F2.S1]` = Figure 2, Setup step 1, and so on (`[F3h.*]` are the shaded Sigma_hom lines of Figure 3, which has no figure of its own).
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
    let mut c = ctx.child(keyword_pir_core::seed::labels::ADAPTER);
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

/// R1/P4, checked once in `client_init` and independent of any key: the cells of the adapter's array, `part_len`
/// of `cell_width` elements each, fit the `shape` the PIR's `Public` declares. Without it a `pp` that lies about
/// the shape would make `query` fail for some keys only, and the failure would tell the server about the key.
pub(crate) fn check_fits(part_len: u64, cell_width: u32, shape: &MatrixShape) -> Result<()> {
    if shape.width == cell_width && shape.cells() >= part_len {
        Ok(())
    } else {
        Err(Error::Mismatch {
            what: "adapter geometry and PIR shape",
        })
    }
}

/// Slots a linear matrix holds: `rows * lanes` cells, each of `max(1, cell_width / w)` payload slots (a bucket
/// adapter packs several), as the probe path counts them (D92).
pub(crate) fn slots(rows: u32, lanes: u32, cell_width: u32, codec: &PayloadCodec) -> f64 {
    let per_cell = (cell_width / codec.width().max(1)).max(1);
    f64::from(rows) * f64::from(lanes) * f64::from(per_cell)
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
        expansion: slots(g.rows, g.lanes, g.cell_width, &codec) / m.max(1) as f64,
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
            CellArray::new_trusted(space, w, data)
        })
        .collect()
}

/// Zero cells the equal-part padding adds for these part lengths.
pub(crate) fn padding_of(part_lens: &[u64]) -> u64 {
    let max = part_lens.iter().copied().max().unwrap_or(0);
    part_lens
        .iter()
        .fold(0u64, |a, &l| a.saturating_add(max - l))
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

#[cfg(test)]
mod tests {
    use super::*;

    /// A linear adapter whose cell holds three payload slots (what a bucket adapter such as HashBins has).
    struct Packed;

    impl Packed {
        fn codec() -> PayloadCodec {
            PayloadCodec::new(16, 4, PlainSpace::pow2(8).unwrap()).unwrap()
        }
    }

    impl LinearAdapter for Packed {
        type Public = u64;
        type Private = ();
        fn name(&self) -> String {
            "packed".into()
        }
        fn fingerprint_bits(&self) -> u32 {
            16
        }
        fn cell_width(&self, codec: &PayloadCodec) -> u32 {
            3 * codec.width()
        }
        fn encode(
            &self,
            _: &dyn KvSource,
            _: &PayloadCodec,
            _: &mut BuildCtx,
        ) -> Result<LinearEncoded<Self>> {
            Err(Error::unsupported("not built"))
        }
        fn codec(&self, _: &u64) -> PayloadCodec {
            Self::codec()
        }
        fn geometry(&self, _: &u64) -> LinearGeometry {
            LinearGeometry {
                rows: 10,
                lanes: 4,
                cell_width: 3 * Self::codec().width(),
            }
        }
        fn locate(&self, _: &u64, _: &[u8]) -> QueryVector {
            QueryVector::Unit(0)
        }
        fn decode(&self, _: &u64, _: &[u8], _: &[u16]) -> Option<Vec<u8>> {
            None
        }
        fn bounds(&self, _: &u64) -> AdapterBounds {
            AdapterBounds {
                log2_delta: Log2Prob::ZERO,
                log2_xi: Log2Prob::ZERO,
                basis: Basis::Derived,
            }
        }
        fn plan(&self, shape: StoreShape, codec: &PayloadCodec) -> LinearPlan {
            LinearPlan {
                rows: 10,
                lanes: 4,
                cell_width: 3 * codec.width(),
                // slots per key, as the probe path counts them
                expansion: 10.0 * 4.0 * 3.0 / shape.m as f64,
                bounds: self.bounds(&0),
                seed_bytes: 8,
                map_bytes: 0,
                aux_bytes: 0,
                basis: PlanBasis::Model,
            }
        }
    }

    /// D92: a bucket adapter's expansion counts slots, planned and built alike.
    #[test]
    fn built_linear_expansion_counts_slots_like_the_plan() {
        let a = Packed;
        let m = 100;
        let planned = a.plan(StoreShape { m, value_bytes: 4 }, &Packed::codec());
        let built = built_linear_plan(&a, &0, m);
        assert_eq!(built.expansion, planned.expansion);
        assert_eq!(built.expansion, 10.0 * 4.0 * 3.0 / 100.0);
        // One slot per cell is unchanged: rows * lanes / m.
        assert_eq!(
            slots(
                10,
                4,
                5,
                &PayloadCodec::new(16, 4, PlainSpace::pow2(8).unwrap()).unwrap()
            ),
            40.0
        );
    }
}

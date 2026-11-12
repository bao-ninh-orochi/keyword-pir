//! `OneLane<A: SumDecode>` (ChalametPIR layout, App. B "BFF on Frodo"): the inner array as a `N x 1` matrix; the
//! query vector is `x = sum_j coef_j u_{i_j}` and the answer `y = x . DB` is the merged cell.
use keyword_pir_core::*;

/// `Public` of [`OneLane`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OneLanePublic<P> {
    /// Cells of each inner part (the stacking order).
    pub part_lens: Vec<u64>,
    /// The inner `Public`.
    pub inner: P,
}

impl<P: Wire> Wire for OneLanePublic<P> {
    fn payload_len(&self) -> usize {
        self.part_lens.payload_len() + self.inner.payload_len()
    }
    fn encoded_len(&self) -> usize {
        self.part_lens.encoded_len() + self.inner.encoded_len()
    }
    fn encode_into(&self, out: &mut Vec<u8>) {
        self.part_lens.encode_into(out);
        self.inner.encode_into(out);
    }
    fn decode(input: &mut &[u8]) -> Result<Self> {
        Ok(OneLanePublic {
            part_lens: Vec::<u64>::decode(input)?,
            inner: P::decode(input)?,
        })
    }
}

/// The compiler `OneLane`.
#[derive(Clone, Debug)]
pub struct OneLane<A> {
    inner: A,
}

impl<A: SumDecode> OneLane<A> {
    /// Wrap a sum-decoding adapter. `OneLane::new(pick_adapter)` does not compile.
    #[must_use]
    pub fn new(inner: A) -> Self {
        OneLane { inner }
    }

    /// The wrapped adapter.
    pub fn inner(&self) -> &A {
        &self.inner
    }

    fn rows(pp: &OneLanePublic<A::Public>) -> u32 {
        let n = pp.part_lens.iter().fold(0u64, |a, &l| a.saturating_add(l));
        u32::try_from(n).unwrap_or(u32::MAX)
    }

    /// R1/P8: `part_lens` on the wire must be the lengths the inner parameters give; else the stacked rows
    /// `locate` computes are not the rows the server stored.
    fn consistent(&self, pp: &OneLanePublic<A::Public>) -> bool {
        self.inner.geometry(&pp.inner).part_lens == pp.part_lens
    }
}

impl<A: SumDecode> LinearAdapter for OneLane<A> {
    type Public = OneLanePublic<A::Public>;
    type Private = A::Private;

    fn name(&self) -> String {
        format!("onelane({})", self.inner.name())
    }

    fn fingerprint_bits(&self) -> u32 {
        self.inner.fingerprint_bits()
    }

    fn cell_width(&self, codec: &PayloadCodec) -> u32 {
        self.inner.cell_width(codec)
    }

    fn encode(
        &self,
        kv: &dyn KvSource,
        codec: &PayloadCodec,
        ctx: &mut BuildCtx,
    ) -> Result<LinearEncoded<Self>> {
        let e = self.inner.encode(kv, codec, ctx)?;
        let part_lens: Vec<u64> = e.db.parts().iter().map(CellArray::len).collect();
        let n = part_lens.iter().try_fold(0u64, |a, &l| a.checked_add(l));
        if n.and_then(|n| u32::try_from(n).ok()).is_none() {
            return Err(Error::invalid("OneLane needs N < 2^32 rows"));
        }
        Ok(LinearEncoded {
            db: e.db.flatten()?.into_matrix(1)?,
            public: OneLanePublic {
                part_lens,
                inner: e.public,
            },
            private: e.private,
            report: e.report,
        })
    }

    fn codec(&self, pp: &Self::Public) -> PayloadCodec {
        self.inner.codec(&pp.inner)
    }

    fn geometry(&self, pp: &Self::Public) -> LinearGeometry {
        LinearGeometry {
            rows: Self::rows(pp),
            lanes: 1,
            cell_width: self.inner.geometry(&pp.inner).cell_width,
        }
    }

    fn locate(&self, pp: &Self::Public, key: &[u8]) -> QueryVector {
        if !self.consistent(pp) {
            return QueryVector::Unit(u32::MAX);
        }
        let geo = Geometry {
            part_lens: pp.part_lens.clone(),
            cell_width: 0,
        };
        let mask = u32::from(self.inner.codec(&pp.inner).space().mask());
        let (mut probes, mut coef) = (Vec::new(), vec![0u16; self.inner.probes()]);
        self.inner.locate(&pp.inner, key, &mut probes);
        self.inner.coefficients(&pp.inner, key, &mut coef);
        let mut e: Vec<(u32, u16)> = probes
            .iter()
            .zip(&coef)
            .map(|(p, &c)| {
                let row = geo
                    .flat_index(p)
                    .and_then(|i| u32::try_from(i).ok())
                    .unwrap_or(u32::MAX);
                (row, c)
            })
            .collect();
        e.sort_unstable_by_key(|x| x.0);
        // Coinciding rows add their coefficients mod p; zero coefficients are dropped (canonical sparse form).
        let mut out: Vec<(u32, u16)> = Vec::with_capacity(e.len());
        for (row, c) in e {
            match out.last_mut() {
                Some((r, v)) if *r == row => {
                    *v = u16::try_from((u32::from(*v) + u32::from(c)) & mask).unwrap_or(0);
                }
                _ => out.push((row, c)),
            }
        }
        out.retain(|&(_, c)| c != 0);
        QueryVector::Sparse(out)
    }

    fn decode(&self, pp: &Self::Public, key: &[u8], y: &[u16]) -> Option<Vec<u8>> {
        let w = self.inner.geometry(&pp.inner).cell_width as usize;
        if y.len() != w || !self.consistent(pp) {
            return None;
        }
        self.inner.check(&pp.inner, key, y)
    }

    fn bounds(&self, pp: &Self::Public) -> AdapterBounds {
        self.inner.bounds(&pp.inner)
    }

    fn plan(&self, shape: StoreShape, codec: &PayloadCodec) -> LinearPlan {
        let p = self.inner.plan(shape, codec);
        // N >= 2^32 (or an empty inner shape) cannot be built: an empty shape, which every PIR's `plan_matrix`
        // refuses, so the keyword-level plan fails where `encode` does (D107).
        let n = p.parts.iter().try_fold(0u64, |a, &l| a.checked_add(l));
        let rows = n.and_then(|n| u32::try_from(n).ok()).unwrap_or(0);
        LinearPlan {
            rows,
            lanes: u32::from(rows != 0),
            cell_width: p.cell_width,
            expansion: p.expansion,
            bounds: p.bounds,
            seed_bytes: p.seed_bytes + 8 * p.parts.len() as u64,
            map_bytes: p.map_bytes,
            aux_bytes: p.aux_bytes,
            basis: p.basis,
        }
    }
}

//! `Stack<A: Adapter>`: the adapter-level view of the flattened array (D27). Constructions flatten through
//! `Geometry::flat_index` themselves; `Stack` exists for the catalogue and for tests. For a single-part adapter
//! it is the identity.
use keyword_pir_core::*;

/// `Public` of [`Stack`]: the part lengths travel in `pp` (prototype C10) and are re-validated against the
/// inner geometry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StackPublic<P> {
    /// Cells of each inner part, before stacking.
    pub part_lens: Vec<u64>,
    /// The inner `Public`.
    pub inner: P,
}

impl<P: Wire> Wire for StackPublic<P> {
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
        Ok(StackPublic {
            part_lens: Vec::<u64>::decode(input)?,
            inner: P::decode(input)?,
        })
    }
}

/// The compiler `Stack`.
#[derive(Clone, Debug)]
pub struct Stack<A> {
    inner: A,
}

impl<A: Adapter> Stack<A> {
    /// Wrap an adapter. `Stack::new(OneLane::new(..))` does not compile: a linear adapter is not an `Adapter`.
    #[must_use]
    pub fn new(inner: A) -> Self {
        Stack { inner }
    }

    /// The wrapped adapter.
    pub fn inner(&self) -> &A {
        &self.inner
    }

    /// The inner geometry, if `pp.part_lens` agrees with it (rule R1).
    fn checked(&self, pp: &StackPublic<A::Public>) -> Option<Geometry> {
        let g = self.inner.geometry(&pp.inner);
        (g.part_lens == pp.part_lens).then_some(g)
    }
}

impl<A: Adapter> Adapter for Stack<A> {
    type Public = StackPublic<A::Public>;
    type Private = A::Private;

    fn name(&self) -> String {
        format!("stack({})", self.inner.name())
    }

    fn probes(&self) -> usize {
        self.inner.probes()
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
    ) -> Result<Encoded<Self>> {
        let e = self.inner.encode(kv, codec, ctx)?;
        let part_lens = e.db.parts().iter().map(CellArray::len).collect();
        Ok(Encoded {
            db: RelaxedDb::single(e.db.flatten()?),
            public: StackPublic {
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

    fn geometry(&self, pp: &Self::Public) -> Geometry {
        match self.checked(pp) {
            Some(g) => Geometry {
                part_lens: vec![g.total_cells()],
                cell_width: g.cell_width,
            },
            None => Geometry {
                part_lens: vec![0],
                cell_width: self.inner.geometry(&pp.inner).cell_width,
            },
        }
    }

    fn locate(&self, pp: &Self::Public, key: &[u8], out: &mut Vec<Probe>) {
        let mut raw = Vec::with_capacity(self.probes());
        self.inner.locate(&pp.inner, key, &mut raw);
        let g = self.checked(pp);
        out.clear();
        out.extend(raw.iter().map(|p| Probe {
            part: 0,
            pos: g.as_ref().and_then(|g| g.flat_index(p)).unwrap_or(u64::MAX),
        }));
    }

    fn decode(&self, pp: &Self::Public, key: &[u8], cells: &[&[u16]]) -> Option<Vec<u8>> {
        self.checked(pp)?;
        self.inner.decode(&pp.inner, key, cells)
    }

    fn bounds(&self, pp: &Self::Public) -> AdapterBounds {
        self.inner.bounds(&pp.inner)
    }

    fn plan(&self, shape: StoreShape, codec: &PayloadCodec) -> AdapterPlan {
        let mut p = self.inner.plan(shape, codec);
        p.seed_bytes += 8 * p.parts.len() as u64;
        p.parts = vec![p.parts.iter().fold(0u64, |a, &x| a.saturating_add(x))];
        p.window = None;
        p
    }
}

impl<A: PickDecode> PickDecode for Stack<A> {
    fn candidate_slots(&self, pp: &Self::Public) -> usize {
        self.inner.candidate_slots(&pp.inner)
    }
}

impl<A: SumDecode> SumDecode for Stack<A> {
    fn coefficients(&self, pp: &Self::Public, key: &[u8], out: &mut [u16]) {
        self.inner.coefficients(&pp.inner, key, out)
    }

    fn check(&self, pp: &Self::Public, key: &[u8], merged: &[u16]) -> Option<Vec<u8>> {
        self.inner.check(&pp.inner, key, merged)
    }
}

impl<A: Mergeable> Mergeable for Stack<A> {
    fn slot_aligned(&self) -> bool {
        self.inner.slot_aligned()
    }
}

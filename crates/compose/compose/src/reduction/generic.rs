use super::*;
use crate::bounds::compose_bounds;
use crate::costs::compose_costs;
use crate::inputs::{AdapterInputs, ComponentInputs};
use keyword_pir_core::rand_core::CryptoRng;
use zeroize::Zeroizing;

/// Sigma_gen (paper Fig. 2, Theorem 1): `d` queries to one PIR instance on the flattened array.
///
/// A multi-part relaxed database is flattened (`RelaxedDb::flatten`); a probe `(part, pos)` maps to the flat
/// array through `Geometry::flat_index`, which is `None` for an out-of-range probe (ONR-005).
#[derive(Clone, Debug)]
pub struct GenericReduction<P, A> {
    pir: P,
    adapter: A,
}

impl<P: IndexPir, A: Adapter> GenericReduction<P, A> {
    /// Combine a PIR and any adapter.
    #[must_use]
    pub fn new(pir: P, adapter: A) -> Self {
        GenericReduction { pir, adapter }
    }

    /// The PIR.
    pub fn pir(&self) -> &P {
        &self.pir
    }

    /// The adapter.
    pub fn adapter(&self) -> &A {
        &self.adapter
    }
}

/// `Public` of [`GenericReduction`]: the store size `m` (for the cost columns), `pp_R` and `pp_Pi`. Part lengths
/// come from `adapter.geometry(&pp.adapter)`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GenericPublic<AP, PP> {
    /// Pairs `m`.
    pub m: u64,
    /// `pp_R`.
    pub adapter: AP,
    /// `pp_Pi`.
    pub pir: PP,
}

impl<AP: Wire, PP: Wire> Wire for GenericPublic<AP, PP> {
    fn payload_len(&self) -> usize {
        8 + self.adapter.payload_len() + self.pir.payload_len()
    }
    fn encoded_len(&self) -> usize {
        8 + self.adapter.encoded_len() + self.pir.encoded_len()
    }
    fn encode_into(&self, out: &mut Vec<u8>) {
        self.m.encode_into(out);
        self.adapter.encode_into(out);
        self.pir.encode_into(out);
    }
    fn decode(input: &mut &[u8]) -> Result<Self> {
        Ok(GenericPublic {
            m: u64::decode(input)?,
            adapter: AP::decode(input)?,
            pir: PP::decode(input)?,
        })
    }
}

/// `DB~` of [`GenericReduction`] and the adapter's server data (used only by tracers).
pub struct GenericServerDb<S, V> {
    /// The PIR's database.
    pub pir: S,
    /// The adapter's `Private`.
    pub aux: V,
}

/// Prints the type name only: the databases and the adapter's server data are never printed.
impl<S, V> std::fmt::Debug for GenericServerDb<S, V> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GenericServerDb").finish_non_exhaustive()
    }
}

/// Client state: the key (Decode needs it: "st keeps k") and one PIR state per probe.
///
/// The key is wiped on drop; each PIR state wipes itself with its own `Drop` (the PIR's policy).
pub struct GenericState<Q> {
    /// The key.
    pub key: Zeroizing<Vec<u8>>,
    /// One state per probe.
    pub states: Vec<Q>,
}

/// Redacted: the key, the PIR states and the position stay out of the output; only the number of states is printed.
impl<Q> std::fmt::Debug for GenericState<Q> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GenericState")
            .field("states", &self.states.len())
            .finish_non_exhaustive()
    }
}

impl<P: IndexPir, A: Adapter> GenericReduction<P, A> {
    fn inputs(
        &self,
        origin: CostOrigin,
        store: StoreShape,
        ap: AdapterPlan,
        pir: Plan,
        w: u32,
    ) -> ComponentInputs {
        ComponentInputs {
            kind: ConstructionKind::Generic,
            origin,
            store,
            kappa: self.pir.plain_space().kappa(),
            w,
            pir: self.pir.info().id.to_string(),
            adapter_name: self.adapter.name(),
            adapter: AdapterInputs::Probe(ap),
            instances: vec![pir],
            sum: None,
            padding_cells: 0,
        }
    }

    fn built_inputs(&self, pp: &<Self as KeywordPir>::Public) -> Result<ComponentInputs> {
        let ap = built_probe_plan(&self.adapter, &pp.adapter, pp.m);
        let codec = self.adapter.codec(&pp.adapter);
        let store = StoreShape {
            m: pp.m,
            value_bytes: codec.value_bytes(),
        };
        Ok(self.inputs(
            CostOrigin::Built,
            store,
            ap,
            self.pir.plan_for(&pp.pir)?,
            codec.width(),
        ))
    }
}

impl<P: IndexPir, A: Adapter> KeywordPir for GenericReduction<P, A> {
    type Public = GenericPublic<A::Public, P::Public>;
    type ClientPriv = P::ClientPriv;
    type ServerDb = GenericServerDb<P::ServerDb, A::Private>;
    type Query = Vec<P::Query>;
    type QueryState = GenericState<P::QueryState>;
    type Answer = Vec<P::Answer>;

    fn name(&self) -> String {
        format!("generic({},{})", self.pir.info().id, self.adapter.name())
    }

    fn kind(&self) -> ConstructionKind {
        ConstructionKind::Generic
    }

    fn index_caps(&self) -> Caps {
        self.pir.info().caps
    }

    fn plan(&self, store: &StoreShape) -> Result<KeywordPlan> {
        let space = self.pir.plain_space();
        let codec = PayloadCodec::new(self.adapter.fingerprint_bits(), store.value_bytes, space)?;
        let ap = self.adapter.plan(*store, &codec);
        let n = ap.parts.iter().fold(0u64, |a, &x| a.saturating_add(x));
        let pir = self.pir.plan(&DbShape {
            cells: n,
            width: ap.cell_width,
            space,
        })?;
        let basis = ap.basis;
        let i = self.inputs(
            CostOrigin::Planned { shape_basis: basis },
            *store,
            ap,
            pir,
            codec.width(),
        );
        Ok(KeywordPlan {
            cost: compose_costs(&i)?,
            bounds: compose_bounds(&i)?,
            notes: Vec::new(),
        })
    }

    fn setup<R: CryptoRng + ?Sized>(
        &self,
        kv: &dyn KvSource,
        ctx: &mut BuildCtx,
        rng: &mut R,
    ) -> Result<KeywordSetup<Self>> {
        let codec = codec_for(self.adapter.fingerprint_bits(), self.pir.plain_space(), kv)?;
        let enc = encode_probe(&self.adapter, kv, &codec, ctx)?; // [F2.S1] (DB, pp_R)
        let db = enc.db.flatten()?; // N = sum_j N_j
        let mut c = ctx.child(keyword_pir_core::seed::labels::PIR);
        let s = self.pir.setup(db, &mut c, rng)?; // [F2.S2] (pp_Pi, cpriv, DB~)
        ctx.absorb(c, None);
        Ok(KeywordSetup {
            public: GenericPublic {
                m: kv.len() as u64,
                adapter: enc.public,
                pir: s.public,
            }, // [F2.S3]
            client: s.client,
            server: GenericServerDb {
                pir: s.server,
                aux: enc.private,
            },
            report: SetupReport::new(ctx.take_phases(), enc.report),
        })
    }

    fn client_init(&self, pp: &Self::Public) -> Result<Self::ClientPriv> {
        let geo = self.adapter.geometry(&pp.adapter);
        let shape = self.pir.plan_for(&pp.pir)?.arrangement;
        check_fits(geo.total_cells(), geo.cell_width, &shape)?;
        self.pir.client_init(&pp.pir)
    }

    fn query<R: CryptoRng + ?Sized>(
        &self,
        pp: &Self::Public,
        cpriv: &mut Self::ClientPriv,
        key: &[u8],
        rng: &mut R,
    ) -> Result<(Self::Query, Self::QueryState)> {
        let mut probes = Vec::new();
        self.adapter.locate(&pp.adapter, key, &mut probes); // [F2.Q1] (i_j)
        require(
            probes.len() == self.adapter.probes(),
            "Locate returned the wrong number of probes",
        )?;
        let geo = self.adapter.geometry(&pp.adapter);
        let (mut qs, mut sts) = (
            Vec::with_capacity(probes.len()),
            Vec::with_capacity(probes.len()),
        );
        for p in &probes {
            // [F2.Q2] Pi.Query at the flat position
            let i = geo.flat_index(p).ok_or(Error::Mismatch {
                what: "probe outside the database",
            })?;
            let (q, st) = self.pir.query(&pp.pir, cpriv, i, rng)?;
            qs.push(q);
            sts.push(st);
        }
        Ok((
            qs,
            GenericState {
                key: Zeroizing::new(key.to_vec()),
                states: sts,
            },
        )) // [F2.Q3]
    }

    fn answer(
        &self,
        pp: &Self::Public,
        db: &Self::ServerDb,
        qs: &Self::Query,
    ) -> Result<Self::Answer> {
        require(
            qs.len() == self.adapter.probes(),
            "the query must hold d PIR queries",
        )?;
        // [F2.A1-A2] d runs of Answer, each on a database of N cells
        qs.iter()
            .map(|q| self.pir.answer(&pp.pir, &db.pir, q))
            .collect()
    }

    fn recover(
        &self,
        pp: &Self::Public,
        cpriv: &mut Self::ClientPriv,
        st: Self::QueryState,
        ans: &Self::Answer,
    ) -> Result<Option<Vec<u8>>> {
        require(
            ans.len() == st.states.len(),
            "answers and states differ in number",
        )?;
        let mut cells = Vec::with_capacity(ans.len());
        for (s, a) in st.states.into_iter().zip(ans) {
            cells.push(self.pir.recover(&pp.pir, cpriv, s, a)?); // [F2.R1]
        }
        Ok(self.adapter.decode(&pp.adapter, &st.key, &refs(&cells))) // [F2.R2] Decode
    }

    fn bounds(&self, pp: &Self::Public) -> Result<Bounds> {
        compose_bounds(&self.built_inputs(pp)?)
    }

    fn cost(&self, pp: &Self::Public) -> Result<CostReport> {
        compose_costs(&self.built_inputs(pp)?)
    }
}

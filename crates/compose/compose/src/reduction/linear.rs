use super::*;
use crate::bounds::compose_bounds;
use crate::costs::compose_costs;
use crate::inputs::{AdapterInputs, ComponentInputs};
use keyword_pir_core::rand_core::CryptoRng;
use zeroize::Zeroizing;

/// Sigma_lane (paper Fig. 5, Theorem 4): one query vector, one answer, one run of `Answer` on `rho * L` cells.
/// `Locate(k)` is forwarded unchanged to `Pi.query_vector`, and `y = x . DB` is read on all `omega` columns.
#[derive(Clone, Debug)]
pub struct LinearReduction<P, A> {
    pir: P,
    adapter: A,
}

impl<P: LinearAnswerPir, A: LinearAdapter> LinearReduction<P, A> {
    /// Combine a linear-answer PIR and a linear adapter. `LinearReduction::new(pir, bff)` does not compile: wrap
    /// the BFF in `OneLane`.
    pub fn new(pir: P, adapter: A) -> Result<Self> {
        pir.linear_available()?;
        Ok(LinearReduction { pir, adapter })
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

/// `Public` of [`LinearReduction`]: `m`, `pp_R` and `pp_Pi`; `N = rho * L` is implied by the adapter geometry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinearPublic<AP, PP> {
    /// Pairs `m`.
    pub m: u64,
    /// `pp_R`.
    pub adapter: AP,
    /// `pp_Pi`.
    pub pir: PP,
}

impl<AP: Wire, PP: Wire> Wire for LinearPublic<AP, PP> {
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
        Ok(LinearPublic {
            m: u64::decode(input)?,
            adapter: AP::decode(input)?,
            pir: PP::decode(input)?,
        })
    }
}

/// `DB~` of [`LinearReduction`] and the adapter's server data (the key-to-lane map, never sent).
pub struct LinearServerDb<S, V> {
    /// The PIR's database.
    pub pir: S,
    /// The adapter's `Private`.
    pub aux: V,
}

/// Prints the type name only: the databases and the adapter's server data are never printed.
impl<S, V> std::fmt::Debug for LinearServerDb<S, V> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LinearServerDb").finish_non_exhaustive()
    }
}

/// Client state: the key and the PIR state.
///
/// The key is wiped on drop; each PIR state wipes itself with its own `Drop` (the PIR's policy).
pub struct LinearState<Q> {
    /// The key.
    pub key: Zeroizing<Vec<u8>>,
    /// The PIR state.
    pub state: Q,
}

/// Redacted: the key, the PIR states and the position stay out of the output; only the number of states is printed.
impl<Q> std::fmt::Debug for LinearState<Q> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LinearState").finish_non_exhaustive()
    }
}

impl<P: LinearAnswerPir, A: LinearAdapter> LinearReduction<P, A> {
    fn inputs(
        &self,
        origin: CostOrigin,
        store: StoreShape,
        lp: LinearPlan,
        pir: Plan,
        w: u32,
    ) -> ComponentInputs {
        ComponentInputs {
            kind: ConstructionKind::Linear,
            origin,
            store,
            kappa: self.pir.plain_space().kappa(),
            w,
            pir: self.pir.info().id.to_string(),
            adapter_name: self.adapter.name(),
            adapter: AdapterInputs::Linear(lp),
            instances: vec![pir],
            sum: None,
            padding_cells: 0,
        }
    }

    fn built_inputs(&self, pp: &<Self as KeywordPir>::Public) -> Result<ComponentInputs> {
        let lp = built_linear_plan(&self.adapter, &pp.adapter, pp.m);
        let codec = self.adapter.codec(&pp.adapter);
        let store = StoreShape {
            m: pp.m,
            value_bytes: codec.value_bytes(),
        };
        Ok(self.inputs(
            CostOrigin::Built,
            store,
            lp,
            self.pir.plan_for(&pp.pir)?,
            codec.width(),
        ))
    }
}

impl<P: LinearAnswerPir, A: LinearAdapter> KeywordPir for LinearReduction<P, A> {
    type Public = LinearPublic<A::Public, P::Public>;
    type ClientPriv = P::ClientPriv;
    type ServerDb = LinearServerDb<P::ServerDb, A::Private>;
    type Query = P::Query;
    type QueryState = LinearState<P::QueryState>;
    type Answer = P::Answer;

    fn name(&self) -> String {
        format!("linear({},{})", self.pir.info().id, self.adapter.name())
    }

    fn kind(&self) -> ConstructionKind {
        ConstructionKind::Linear
    }

    fn index_caps(&self) -> Caps {
        self.pir.info().caps
    }

    fn plan(&self, store: &StoreShape) -> Result<KeywordPlan> {
        let space = self.pir.plain_space();
        let codec = PayloadCodec::new(self.adapter.fingerprint_bits(), store.value_bytes, space)?;
        let lp = self.adapter.plan(*store, &codec);
        let shape = MatrixShape {
            rows: lp.rows,
            lanes: lp.lanes,
            width: lp.cell_width,
            space,
        };
        let pir = self.pir.plan_matrix(&shape)?;
        let basis = lp.basis;
        let i = self.inputs(
            CostOrigin::Planned { shape_basis: basis },
            *store,
            lp,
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
        self.pir.linear_available()?;
        let codec = codec_for(self.adapter.fingerprint_bits(), self.pir.plain_space(), kv)?;
        let mut c = ctx.child(keyword_pir_core::seed::labels::ADAPTER);
        let enc = self.adapter.encode(kv, &codec, &mut c)?; // [F5.S1] DB in Z_p^{rho x L w}
        ctx.absorb(c, None);
        let g = self.adapter.geometry(&enc.public);
        require(
            enc.db.lanes() == g.lanes && enc.db.width() == g.cell_width && enc.db.rows() == g.rows,
            "the matrix does not have the geometry the adapter reports",
        )?;
        let mut c = ctx.child(keyword_pir_core::seed::labels::PIR);
        let s = self.pir.setup_matrix(enc.db, &mut c, rng)?; // [F5.S2] DB~ = DB
        ctx.absorb(c, None);
        Ok(KeywordSetup {
            public: LinearPublic {
                m: kv.len() as u64,
                adapter: enc.public,
                pir: s.public,
            },
            client: s.client,
            server: LinearServerDb {
                pir: s.server,
                aux: enc.private,
            },
            report: SetupReport::new(ctx.take_phases(), enc.report),
        })
    }

    fn client_init(&self, pp: &Self::Public) -> Result<Self::ClientPriv> {
        let g = self.adapter.geometry(&pp.adapter);
        let s = self.pir.matrix_shape(&pp.pir)?;
        if (s.rows, s.lanes, s.width) != (g.rows, g.lanes, g.cell_width) {
            return Err(Error::Mismatch {
                what: "adapter geometry and PIR shape",
            });
        }
        self.pir.client_init(&pp.pir)
    }

    fn query<R: CryptoRng + ?Sized>(
        &self,
        pp: &Self::Public,
        cpriv: &mut Self::ClientPriv,
        key: &[u8],
        rng: &mut R,
    ) -> Result<(Self::Query, Self::QueryState)> {
        let x = self.adapter.locate(&pp.adapter, key); // [F5.Q1] one vector, not d probes
        let (q, st) = self.pir.query_vector(&pp.pir, cpriv, &x, rng)?; // [F5.Q2]
        Ok((
            q,
            LinearState {
                key: Zeroizing::new(key.to_vec()),
                state: st,
            },
        ))
    }

    fn answer(
        &self,
        pp: &Self::Public,
        db: &Self::ServerDb,
        q: &Self::Query,
    ) -> Result<Self::Answer> {
        self.pir.answer(&pp.pir, &db.pir, q) // [F5.A1] one run on rho * L cells
    }

    fn recover(
        &self,
        pp: &Self::Public,
        cpriv: &mut Self::ClientPriv,
        st: Self::QueryState,
        ans: &Self::Answer,
    ) -> Result<Option<Vec<u8>>> {
        let y = self.pir.recover_vector(&pp.pir, cpriv, st.state, ans)?; // [F5.R1] y = x . DB, all omega columns
        Ok(self.adapter.decode(&pp.adapter, &st.key, &y)) // [F5.R2]
    }

    fn bounds(&self, pp: &Self::Public) -> Result<Bounds> {
        compose_bounds(&self.built_inputs(pp)?)
    }

    fn cost(&self, pp: &Self::Public) -> Result<CostReport> {
        compose_costs(&self.built_inputs(pp)?)
    }
}

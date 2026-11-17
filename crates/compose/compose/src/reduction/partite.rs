use super::*;
use crate::bounds::compose_bounds;
use crate::costs::compose_costs;
use crate::inputs::{AdapterInputs, ComponentInputs};
use keyword_pir_core::rand_core::CryptoRng;
use zeroize::Zeroizing;

/// Sigma_part (paper Fig. 3, Theorem 2): one PIR instance per partition, probe `j` to instance `j`.
///
/// Unequal partitions need no special code: instance `j` is built on its own `N_j` cells and the bounds sum the
/// `delta_j`. A PIR that `requires_equal_parts` gets zero cells appended (D28); the padding is counted in costs.
#[derive(Clone, Debug)]
pub struct PartiteReduction<P, A> {
    pir: P,
    adapter: A,
}

impl<P: IndexPir, A: Adapter + Partite> PartiteReduction<P, A> {
    /// Combine a PIR and a partite adapter. `PartiteReduction::new(pir, bff)` does not compile: wrap the BFF in
    /// `Interleave`.
    #[must_use]
    pub fn new(pir: P, adapter: A) -> Self {
        PartiteReduction { pir, adapter }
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

/// `Public` of [`PartiteReduction`]: `m`, `pp_R` and one `pp_Pi` per partition.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PartitePublic<AP, PP> {
    /// Pairs `m`.
    pub m: u64,
    /// `pp_R`.
    pub adapter: AP,
    /// `pp_Pi` of each instance.
    pub pirs: Vec<PP>,
}

impl<AP: Wire, PP: Wire> Wire for PartitePublic<AP, PP> {
    fn payload_len(&self) -> usize {
        8 + self.adapter.payload_len() + self.pirs.payload_len()
    }
    fn encoded_len(&self) -> usize {
        8 + self.adapter.encoded_len() + self.pirs.encoded_len()
    }
    fn encode_into(&self, out: &mut Vec<u8>) {
        self.m.encode_into(out);
        self.adapter.encode_into(out);
        self.pirs.encode_into(out);
    }
    fn decode(input: &mut &[u8]) -> Result<Self> {
        Ok(PartitePublic {
            m: u64::decode(input)?,
            adapter: AP::decode(input)?,
            pirs: Vec::<PP>::decode(input)?,
        })
    }
}

/// `DB~` of [`PartiteReduction`].
pub struct PartiteServerDb<S, V> {
    /// One database per instance.
    pub pirs: Vec<S>,
    /// The adapter's `Private`.
    pub aux: V,
}

/// Prints the type name only: the databases and the adapter's server data are never printed.
impl<S, V> std::fmt::Debug for PartiteServerDb<S, V> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PartiteServerDb").finish_non_exhaustive()
    }
}

/// Client state: the key and one PIR state per partition.
///
/// The key is wiped on drop; each PIR state wipes itself with its own `Drop` (the PIR's policy).
pub struct PartiteState<Q> {
    /// The key.
    pub key: Zeroizing<Vec<u8>>,
    /// One state per partition.
    pub states: Vec<Q>,
}

/// Redacted: the key, the PIR states and the position stay out of the output; only the number of states is printed.
impl<Q> std::fmt::Debug for PartiteState<Q> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PartiteState")
            .field("states", &self.states.len())
            .finish_non_exhaustive()
    }
}

impl<P: IndexPir, A: Adapter + Partite> PartiteReduction<P, A> {
    fn inputs(
        &self,
        origin: CostOrigin,
        store: StoreShape,
        ap: AdapterPlan,
        instances: Vec<Plan>,
        padding: u64,
        w: u32,
    ) -> ComponentInputs {
        ComponentInputs {
            kind: ConstructionKind::Partite,
            origin,
            store,
            kappa: self.pir.plain_space().kappa(),
            w,
            pir: self.pir.info().id.to_string(),
            adapter_name: self.adapter.name(),
            adapter: AdapterInputs::Probe(ap),
            instances,
            sum: None,
            padding_cells: padding,
        }
    }

    fn built_inputs(&self, pp: &<Self as KeywordPir>::Public) -> Result<ComponentInputs> {
        let ap = built_probe_plan(&self.adapter, &pp.adapter, pp.m);
        let codec = self.adapter.codec(&pp.adapter);
        let store = StoreShape {
            m: pp.m,
            value_bytes: codec.value_bytes(),
        };
        let instances = pp
            .pirs
            .iter()
            .map(|p| self.pir.plan_for(p))
            .collect::<Result<Vec<_>>>()?;
        let padding = if self.pir.requires_equal_parts() {
            padding_of(&ap.parts)
        } else {
            0
        };
        Ok(self.inputs(
            CostOrigin::Built,
            store,
            ap,
            instances,
            padding,
            codec.width(),
        ))
    }
}

impl<P: IndexPir, A: Adapter + Partite> KeywordPir for PartiteReduction<P, A> {
    type Public = PartitePublic<A::Public, P::Public>;
    type ClientPriv = Vec<P::ClientPriv>;
    type ServerDb = PartiteServerDb<P::ServerDb, A::Private>;
    type Query = Vec<P::Query>;
    type QueryState = PartiteState<P::QueryState>;
    type Answer = Vec<P::Answer>;

    fn name(&self) -> String {
        format!("partite({},{})", self.pir.info().id, self.adapter.name())
    }

    fn kind(&self) -> ConstructionKind {
        ConstructionKind::Partite
    }

    fn index_caps(&self) -> Caps {
        self.pir.info().caps
    }

    fn plan(&self, store: &StoreShape) -> Result<KeywordPlan> {
        let space = self.pir.plain_space();
        let codec = PayloadCodec::new(self.adapter.fingerprint_bits(), store.value_bytes, space)?;
        let ap = self.adapter.plan(*store, &codec);
        let lens = padded_lens(&ap.parts, self.pir.requires_equal_parts());
        let padding = if self.pir.requires_equal_parts() {
            padding_of(&ap.parts)
        } else {
            0
        };
        let instances = lens
            .iter()
            .map(|&n| {
                self.pir.plan(&DbShape {
                    cells: n,
                    width: ap.cell_width,
                    space,
                })
            })
            .collect::<Result<Vec<_>>>()?;
        let basis = ap.basis;
        let i = self.inputs(
            CostOrigin::Planned { shape_basis: basis },
            *store,
            ap,
            instances,
            padding,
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
        let enc = encode_probe(&self.adapter, kv, &codec, ctx)?; // [F3.S1]
        let mut parts = enc.db.into_parts();
        require(
            parts.len() == self.adapter.probes(),
            "a partite adapter must produce d partitions",
        )?;
        if self.pir.requires_equal_parts() {
            parts = pad_zero_cells(parts)?; // D28; counted in costs
        }
        let (mut pirs, mut cprivs, mut dbs) = (Vec::new(), Vec::new(), Vec::new());
        for (j, part) in parts.into_iter().enumerate() {
            // [F3.S2] Pi.Setup((1^{N_j}), DB_j) on instance j
            let j32 = u32::try_from(j).map_err(|_| Error::invariant("partition index"))?;
            let mut c = ctx.child_indexed(keyword_pir_core::seed::labels::PART, j32);
            let s = self.pir.setup(part, &mut c, rng)?;
            ctx.absorb(c, Some(j32));
            pirs.push(s.public);
            cprivs.push(s.client);
            dbs.push(s.server);
        }
        Ok(KeywordSetup {
            public: PartitePublic {
                m: kv.len() as u64,
                adapter: enc.public,
                pirs,
            }, // [F3.S3]
            client: cprivs,
            server: PartiteServerDb {
                pirs: dbs,
                aux: enc.private,
            },
            report: SetupReport::new(ctx.take_phases(), enc.report),
        })
    }

    fn client_init(&self, pp: &Self::Public) -> Result<Self::ClientPriv> {
        let geo = self.adapter.geometry(&pp.adapter);
        require(
            geo.part_lens.len() == pp.pirs.len() && pp.pirs.len() == self.adapter.probes(),
            "d parts, d instances and d probes are required",
        )?;
        for (len, p) in geo.part_lens.iter().zip(&pp.pirs) {
            check_fits(*len, geo.cell_width, &self.pir.plan_for(p)?.arrangement)?;
        }
        pp.pirs.iter().map(|p| self.pir.client_init(p)).collect()
    }

    fn query<R: CryptoRng + ?Sized>(
        &self,
        pp: &Self::Public,
        cprivs: &mut Self::ClientPriv,
        key: &[u8],
        rng: &mut R,
    ) -> Result<(Self::Query, Self::QueryState)> {
        let mut probes = Vec::new();
        self.adapter.locate(&pp.adapter, key, &mut probes); // [F3.Q1] i_j in DB_j
        require(
            probes.len() == pp.pirs.len() && cprivs.len() == pp.pirs.len(),
            "d probes, d instances and d clients are required",
        )?;
        let (mut qs, mut sts) = (Vec::new(), Vec::new());
        for (j, ((p, pir_pp), cp)) in probes
            .iter()
            .zip(&pp.pirs)
            .zip(cprivs.iter_mut())
            .enumerate()
        {
            require(p.part as usize == j, "probe j must lie in partition j")?;
            let (q, st) = self.pir.query(pir_pp, cp, p.pos, rng)?; // [F3.Q2] on instance j
            qs.push(q);
            sts.push(st);
        }
        Ok((
            qs,
            PartiteState {
                key: Zeroizing::new(key.to_vec()),
                states: sts,
            },
        )) // [F3.Q3]
    }

    fn answer(
        &self,
        pp: &Self::Public,
        db: &Self::ServerDb,
        qs: &Self::Query,
    ) -> Result<Self::Answer> {
        require(
            qs.len() == pp.pirs.len() && db.pirs.len() == pp.pirs.len(),
            "d queries, d instances and d databases are required",
        )?;
        // [F3.A1-A2] instance j runs Answer on a database of N_j cells
        pp.pirs
            .iter()
            .zip(&db.pirs)
            .zip(qs)
            .map(|((p, d), q)| self.pir.answer(p, d, q))
            .collect()
    }

    fn recover(
        &self,
        pp: &Self::Public,
        cprivs: &mut Self::ClientPriv,
        st: Self::QueryState,
        ans: &Self::Answer,
    ) -> Result<Option<Vec<u8>>> {
        require(
            ans.len() == pp.pirs.len()
                && st.states.len() == pp.pirs.len()
                && cprivs.len() == pp.pirs.len(),
            "d answers, d states and d clients are required",
        )?;
        let mut cells = Vec::with_capacity(ans.len());
        for (((p, cp), s), a) in pp
            .pirs
            .iter()
            .zip(cprivs.iter_mut())
            .zip(st.states)
            .zip(ans)
        {
            cells.push(self.pir.recover(p, cp, s, a)?); // [F3.R1]
        }
        Ok(self.adapter.decode(&pp.adapter, &st.key, &refs(&cells))) // [F3.R2]
    }

    fn bounds(&self, pp: &Self::Public) -> Result<Bounds> {
        compose_bounds(&self.built_inputs(pp)?)
    }

    fn cost(&self, pp: &Self::Public) -> Result<CostReport> {
        compose_costs(&self.built_inputs(pp)?)
    }
}

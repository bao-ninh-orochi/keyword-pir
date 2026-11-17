use super::*;
use crate::bounds::compose_bounds;
use crate::costs::compose_costs;
use crate::inputs::{AdapterInputs, ComponentInputs, SumInputs};
use keyword_pir_core::rand_core::CryptoRng;
use zeroize::Zeroizing;

/// Sigma_hom (the shaded lines of paper Fig. 3, Theorem 3; step tags `[F3h.*]`): `d` instances answer `d` probes and the server returns **one** answer,
/// the aggregate of the partial answers; the client recovers the merged cell with `Recover*` and runs `Chk`.
///
/// Independent per-instance secrets, one hint per instance, is the only v1 mode (the shared-secret variant is
/// the deferred `SharedHom`, D17). `aggregate` accepts only `Partial`s, so for a PIR whose `Partial` is a type of its
/// own (an RLWE PIR) Rust enforces "sum before the final switch"; for a PIR with `Partial = Answer` (FrodoPir, by
/// design) there is no final switch to misplace and the guarantee is the PIR's own. The alignment rules A1-A3 are in [`HomomorphicReduction::new`], `setup` and `query`.
#[derive(Clone, Debug)]
pub struct HomomorphicReduction<P, A> {
    pir: P,
    adapter: A,
}

impl<P: AdditivePir, A: Adapter + Partite + Mergeable> HomomorphicReduction<P, A> {
    /// Combine an additive PIR and a partite, mergeable adapter. Rule A1: `additive_available()` and, if the
    /// PIR may pack several records per answer, a slot-aligned adapter. `HomomorphicReduction::new(pir,
    /// Interleave::new(ribbon))` does not compile: the Ribbon is not `Mergeable` (D26).
    pub fn new(pir: P, adapter: A) -> Result<Self> {
        pir.additive_available()?;
        if pir.alignment_hint() == AlignmentHint::MayPack && !adapter.slot_aligned() {
            return Err(Error::Misaligned { slots: Vec::new() });
        }
        Ok(HomomorphicReduction { pir, adapter })
    }

    /// The PIR.
    pub fn pir(&self) -> &P {
        &self.pir
    }

    /// The adapter.
    pub fn adapter(&self) -> &A {
        &self.adapter
    }

    /// Rule A2: the built instance must be `Any`, or `SameSlot` with one slot, or the adapter slot-aligned.
    fn check_alignment_built(&self, pp: &P::Public) -> Result<()> {
        match self.pir.alignment(pp)? {
            Alignment::SameSlot
                if self.pir.plan_for(pp)?.arrangement.lanes > 1 && !self.adapter.slot_aligned() =>
            {
                Err(Error::Misaligned { slots: Vec::new() })
            }
            _ => Ok(()),
        }
    }
}

/// `Public` of [`HomomorphicReduction`]: `m`, `pp_R` and one `pp_Pi` per instance.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HomomorphicPublic<AP, PP> {
    /// Pairs `m`.
    pub m: u64,
    /// `pp_R`.
    pub adapter: AP,
    /// `pp_Pi` of each instance.
    pub pirs: Vec<PP>,
}

impl<AP: Wire, PP: Wire> Wire for HomomorphicPublic<AP, PP> {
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
        Ok(HomomorphicPublic {
            m: u64::decode(input)?,
            adapter: AP::decode(input)?,
            pirs: Vec::<PP>::decode(input)?,
        })
    }
}

/// Client state: the key, one PIR state per instance, and the first probe position (for the merge slot).
///
/// The key and the position are wiped on drop; each PIR state wipes itself with its own `Drop` (the PIR's policy).
pub struct HomomorphicState<Q> {
    /// The key.
    pub key: Zeroizing<Vec<u8>>,
    /// One state per instance.
    pub states: Vec<Q>,
    /// Position of probe 0 in instance 0.
    pub first_pos: Zeroizing<u64>,
}

/// Redacted: the key, the PIR states and the position stay out of the output; only the number of states is printed.
impl<Q> std::fmt::Debug for HomomorphicState<Q> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HomomorphicState")
            .field("states", &self.states.len())
            .finish_non_exhaustive()
    }
}

/// What [`HomomorphicReduction::inputs`] assembles into the component inputs of the cost and bound models.
struct InputParts {
    origin: CostOrigin,
    store: StoreShape,
    ap: AdapterPlan,
    instances: Vec<Plan>,
    sum: SumInputs,
    padding: u64,
    w: u32,
}

impl<P: AdditivePir, A: Adapter + Partite + Mergeable> HomomorphicReduction<P, A> {
    fn inputs(&self, parts: InputParts) -> ComponentInputs {
        let InputParts {
            origin,
            store,
            ap,
            instances,
            sum,
            padding,
            w,
        } = parts;
        ComponentInputs {
            kind: ConstructionKind::Homomorphic,
            origin,
            store,
            kappa: self.pir.plain_space().kappa(),
            w,
            pir: self.pir.info().id.to_string(),
            adapter_name: self.adapter.name(),
            adapter: AdapterInputs::Probe(ap),
            instances,
            sum: Some(sum),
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
        let pps: Vec<&P::Public> = pp.pirs.iter().collect();
        let sum = SumInputs {
            delta_hom: self.pir.log2_correctness_sum(&pps)?,
            alt: self.pir.log2_correctness_sum_alt(&pps)?,
        };
        let padding = if self.pir.requires_equal_parts() {
            padding_of(&ap.parts)
        } else {
            0
        };
        Ok(self.inputs(InputParts {
            origin: CostOrigin::Built,
            store,
            ap,
            instances,
            sum,
            padding,
            w: codec.width(),
        }))
    }
}

impl<P: AdditivePir, A: Adapter + Partite + Mergeable> KeywordPir for HomomorphicReduction<P, A> {
    type Public = HomomorphicPublic<A::Public, P::Public>;
    type ClientPriv = Vec<P::ClientPriv>;
    type ServerDb = super::partite::PartiteServerDb<P::ServerDb, A::Private>;
    type Query = Vec<P::Query>;
    type QueryState = HomomorphicState<P::QueryState>;
    type Answer = P::Answer;

    fn name(&self) -> String {
        format!(
            "homomorphic({},{})",
            self.pir.info().id,
            self.adapter.name()
        )
    }

    fn kind(&self) -> ConstructionKind {
        ConstructionKind::Homomorphic
    }

    fn index_caps(&self) -> Caps {
        self.pir.info().caps
    }

    fn plan(&self, store: &StoreShape) -> Result<KeywordPlan> {
        let space = self.pir.plain_space();
        let codec = PayloadCodec::new(self.adapter.fingerprint_bits(), store.value_bytes, space)?;
        let ap = self.adapter.plan(*store, &codec);
        let equal = self.pir.requires_equal_parts();
        let lens = padded_lens(&ap.parts, equal);
        let padding = if equal { padding_of(&ap.parts) } else { 0 };
        let shapes: Vec<DbShape> = lens
            .iter()
            .map(|&n| DbShape {
                cells: n,
                width: ap.cell_width,
                space,
            })
            .collect();
        let instances = shapes
            .iter()
            .map(|s| self.pir.plan(s))
            .collect::<Result<Vec<_>>>()?;
        let sum = SumInputs {
            delta_hom: self.pir.plan_sum(&shapes)?,
            alt: self.pir.plan_sum_alt(&shapes)?,
        };
        let basis = ap.basis;
        let i = self.inputs(InputParts {
            origin: CostOrigin::Planned { shape_basis: basis },
            store: *store,
            ap,
            instances,
            sum,
            padding,
            w: codec.width(),
        });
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
        self.pir.additive_available()?;
        let codec = codec_for(self.adapter.fingerprint_bits(), self.pir.plain_space(), kv)?;
        let enc = encode_probe(&self.adapter, kv, &codec, ctx)?; // [F3h.S1]
        let mut parts = enc.db.into_parts();
        require(
            parts.len() == self.adapter.probes(),
            "a partite adapter must produce d partitions",
        )?;
        if self.pir.requires_equal_parts() {
            parts = pad_zero_cells(parts)?;
        }
        let (mut pirs, mut cprivs, mut dbs) = (Vec::new(), Vec::new(), Vec::new());
        for (j, part) in parts.into_iter().enumerate() {
            // [F3h.S2] instance j, with its own seed and its own secret
            let j32 = u32::try_from(j).map_err(|_| Error::invariant("partition index"))?;
            let mut c = ctx.child_indexed(keyword_pir_core::seed::labels::PART, j32);
            let s = self.pir.setup(part, &mut c, rng)?;
            ctx.absorb(c, Some(j32));
            self.check_alignment_built(&s.public)?; // rule A2
            pirs.push(s.public);
            cprivs.push(s.client);
            dbs.push(s.server);
        }
        Ok(KeywordSetup {
            public: HomomorphicPublic {
                m: kv.len() as u64,
                adapter: enc.public,
                pirs,
            }, // [F3h.S3]
            client: cprivs,
            server: super::partite::PartiteServerDb {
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
            self.check_alignment_built(p)?; // rule A2, on the received instance too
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
        self.adapter.locate(&pp.adapter, key, &mut probes); // [F3h.Q1]
        require(
            probes.len() == pp.pirs.len() && cprivs.len() == pp.pirs.len(),
            "d probes, d instances and d clients are required",
        )?;
        for (j, p) in probes.iter().enumerate() {
            require(p.part as usize == j, "probe j must lie in partition j")?;
        }
        // Rule A3: for a PIR that packs cells into slots, the d probes of this key must share a slot. Checked
        // before anything is sent. Rule A2 held for the built instances (`setup`) and is re-checked on the
        // received ones in `client_init`, so for an accepted `pp` this never fails and the absence of a query
        // does not depend on the key.
        let first = pp.pirs.first().ok_or(Error::invariant("no PIR instance"))?;
        if self.pir.alignment(first)? == Alignment::SameSlot
            && self.pir.plan_for(first)?.arrangement.lanes > 1
        {
            let slots = pp
                .pirs
                .iter()
                .zip(&probes)
                .map(|(p, pr)| self.pir.merge_slot(p, pr.pos))
                .collect::<Result<Vec<u32>>>()?;
            if slots.iter().any(|&s| s != slots[0]) {
                return Err(Error::Misaligned { slots });
            }
        }
        let (mut qs, mut sts) = (Vec::new(), Vec::new());
        for ((p, pir_pp), cp) in probes.iter().zip(&pp.pirs).zip(cprivs.iter_mut()) {
            let (q, st) = self.pir.query(pir_pp, cp, p.pos, rng)?; // [F3h.Q2]
            qs.push(q);
            sts.push(st);
        }
        Ok((
            qs,
            HomomorphicState {
                key: Zeroizing::new(key.to_vec()),
                states: sts,
                first_pos: Zeroizing::new(probes.first().map_or(0, |p| p.pos)),
            },
        )) // [F3h.Q3]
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
        // [F3h.A1] d runs of Answer without the final modulus switch, each on a database of N_j cells
        let partials = pp
            .pirs
            .iter()
            .zip(&db.pirs)
            .zip(qs)
            .map(|((p, d), q)| self.pir.answer_partial(p, d, q))
            .collect::<Result<Vec<_>>>()?;
        let pps: Vec<&P::Public> = pp.pirs.iter().collect();
        self.pir.aggregate(&pps, partials) // [F3h.A2-A3] Agg: sum the partials, finalize once
    }

    fn recover(
        &self,
        pp: &Self::Public,
        cprivs: &mut Self::ClientPriv,
        st: Self::QueryState,
        ans: &Self::Answer,
    ) -> Result<Option<Vec<u8>>> {
        require(
            st.states.len() == pp.pirs.len() && cprivs.len() == pp.pirs.len(),
            "d states and d clients are required",
        )?;
        let first = pp.pirs.first().ok_or(Error::invariant("no PIR instance"))?;
        let slot = self.pir.merge_slot(first, *st.first_pos)?;
        let pps: Vec<&P::Public> = pp.pirs.iter().collect();
        let mut crefs: Vec<&mut P::ClientPriv> = cprivs.iter_mut().collect();
        let merged = self
            .pir
            .recover_sum(&pps, &mut crefs, st.states, ans, slot)?; // [F3h.R1] Recover*
        Ok(self.adapter.check(&pp.adapter, &st.key, &merged)) // [F3h.R2] Chk only
    }

    fn bounds(&self, pp: &Self::Public) -> Result<Bounds> {
        compose_bounds(&self.built_inputs(pp)?)
    }

    fn cost(&self, pp: &Self::Public) -> Result<CostReport> {
        compose_costs(&self.built_inputs(pp)?)
    }
}

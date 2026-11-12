//! Test-only fixtures of the erased crate, kept local so that the erased layer is tested on its own: a plaintext
//! PIR that is an `IndexPir`, `AdditivePir` and `LinearAnswerPir`; a probe adapter with every marker; a linear
//! adapter; a lane structure; and a keyword PIR. The testkit's `MockPir` and toys serve the tests that need a
//! deliberate flaw or a second structure (`negative.rs`).
#![allow(dead_code, clippy::unit_arg, clippy::type_complexity)]
use keyword_pir_core::lane::*;
use keyword_pir_core::rand_core::CryptoRng;
use keyword_pir_core::*;

pub fn sp(k: u32) -> PlainSpace {
    PlainSpace::pow2(k).unwrap()
}

/// Plaintext PIR over `lanes` lanes: the query is the dense unit vector of the row, the answer is the whole row.
pub struct ToyPir {
    pub lanes: u32,
    pub space: PlainSpace,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ToyPublic {
    pub rows: u32,
    pub lanes: u32,
    pub width: u32,
    pub kappa: u32,
}
wire_struct!(ToyPublic {
    rows,
    lanes,
    width,
    kappa
});

pub struct ToyDb(pub CellMatrix);

impl ToyPir {
    fn shape_of(&self, cells: u64, width: u32) -> Result<MatrixShape> {
        let rows = u32::try_from(cells.div_ceil(u64::from(self.lanes)))
            .map_err(|_| Error::invalid("too many rows"))?;
        Ok(MatrixShape {
            rows,
            lanes: self.lanes,
            width,
            space: self.space,
        })
    }

    fn plan_of(&self, s: MatrixShape) -> Plan {
        let bf = BoundForm {
            label: "plaintext",
            delta: Log2Prob::ZERO,
            delta_lin: Log2Prob::ZERO,
        };
        Plan {
            sizes: Sizes {
                query: 2 * u64::from(s.rows),
                answer: 2 * s.omega(),
                partial: 2 * s.omega(),
                public: 16,
                server_resident: 2 * s.cells() * u64::from(s.width),
                ..Default::default()
            },
            work: Work {
                macs: u64::from(s.rows) * s.omega(),
                cells_processed: s.cells(),
            },
            bounds: PirBounds {
                paper: bf,
                alt: None,
            },
            arrangement: s,
        }
    }

    fn product(db: &CellMatrix, x: &[u16]) -> Vec<u16> {
        let mask = u32::from(db.space().mask());
        let om = usize::try_from(db.omega()).unwrap();
        let mut acc = vec![0u32; om];
        for (r, &c) in x.iter().enumerate() {
            let row = db.row(u32::try_from(r).unwrap()).unwrap();
            for (a, &v) in acc.iter_mut().zip(row) {
                *a = a.wrapping_add(u32::from(c) * u32::from(v));
            }
        }
        acc.into_iter()
            .map(|a| u16::try_from(a & mask).unwrap())
            .collect()
    }
}

impl IndexPir for ToyPir {
    type Public = ToyPublic;
    type ClientPriv = ();
    type ServerDb = ToyDb;
    type Query = Vec<u16>;
    type QueryState = u32; // the lane
    type Answer = Vec<u16>;

    fn info(&self) -> PirInfo {
        PirInfo {
            id: "plain",
            citation: "none",
            // Every flag, so that a test can see which ones the erased wrapper keeps.
            caps: Caps::ADDITIVE
                | Caps::LINEAR_ANSWER
                | Caps::SAME_SLOT_MERGE
                | Caps::HINTLESS
                | Caps::STATEFUL_CLIENT
                | Caps::MULTI_SERVER,
            servers: 1,
            profile: Profile::Reference,
            security: None,
        }
    }
    fn plain_space(&self) -> PlainSpace {
        self.space
    }
    fn plan(&self, shape: &DbShape) -> Result<Plan> {
        Ok(self.plan_of(self.shape_of(shape.cells, shape.width)?))
    }
    fn plan_for(&self, pp: &ToyPublic) -> Result<Plan> {
        let space = PlainSpace::pow2(pp.kappa)?;
        Ok(self.plan_of(MatrixShape {
            rows: pp.rows,
            lanes: pp.lanes,
            width: pp.width,
            space,
        }))
    }
    fn setup<R: CryptoRng + ?Sized>(
        &self,
        db: CellArray,
        ctx: &mut BuildCtx,
        rng: &mut R,
    ) -> Result<PirSetup<Self>> {
        let m = db.into_matrix(self.lanes)?;
        self.setup_matrix(m, ctx, rng)
    }
    fn query<R: CryptoRng + ?Sized>(
        &self,
        pp: &ToyPublic,
        _cpriv: &mut (),
        index: u64,
        rng: &mut R,
    ) -> Result<(Vec<u16>, u32)> {
        let shape = self.plan_for(pp)?.arrangement;
        let (row, lane) = shape.locate(index)?;
        self.query_vector(pp, &mut (), &QueryVector::Unit(row), rng)
            .map(|(q, _)| (q, lane))
    }
    fn answer(&self, pp: &ToyPublic, db: &ToyDb, q: &Vec<u16>) -> Result<Vec<u16>> {
        if q.len() != pp.rows as usize {
            return Err(Error::ShapeMismatch {
                what: "query",
                expected: u64::from(pp.rows),
                got: q.len() as u64,
            });
        }
        Ok(Self::product(&db.0, q))
    }
    fn recover(&self, pp: &ToyPublic, c: &mut (), lane: u32, a: &Vec<u16>) -> Result<Vec<u16>> {
        self.recover_sum(&[pp], &mut [c], vec![lane], a, lane)
    }
}

impl AdditivePir for ToyPir {
    type Partial = Vec<u16>;

    fn answer_partial(&self, pp: &ToyPublic, db: &ToyDb, q: &Vec<u16>) -> Result<Vec<u16>> {
        self.answer(pp, db, q)
    }
    fn finalize(&self, _pp: &ToyPublic, partial: Vec<u16>) -> Result<Vec<u16>> {
        Ok(partial)
    }
    fn aggregate(&self, _pps: &[&ToyPublic], partials: Vec<Vec<u16>>) -> Result<Vec<u16>> {
        let mask = self.space.mask();
        let mut it = partials.into_iter();
        let mut acc = it.next().ok_or_else(|| Error::invalid("no partials"))?;
        for p in it {
            if p.len() != acc.len() {
                return Err(Error::ShapeMismatch {
                    what: "partial",
                    expected: acc.len() as u64,
                    got: p.len() as u64,
                });
            }
            acc.iter_mut()
                .zip(p)
                .for_each(|(a, b)| *a = a.wrapping_add(b) & mask);
        }
        Ok(acc)
    }
    fn recover_sum(
        &self,
        pps: &[&ToyPublic],
        _cprivs: &mut [&mut ()],
        states: Vec<u32>,
        answer: &Vec<u16>,
        slot: u32,
    ) -> Result<Vec<u16>> {
        let w = pps
            .first()
            .ok_or_else(|| Error::invalid("no instances"))?
            .width as usize;
        if states.iter().any(|&s| s != slot) {
            return Err(Error::Misaligned { slots: states });
        }
        let lo = slot as usize * w;
        answer
            .get(lo..lo + w)
            .map(<[u16]>::to_vec)
            .ok_or(Error::Mismatch {
                what: "answer length",
            })
    }
    fn alignment(&self, pp: &ToyPublic) -> Result<Alignment> {
        Ok(if pp.lanes > 1 {
            Alignment::SameSlot
        } else {
            Alignment::Any
        })
    }
    fn log2_correctness_sum(&self, _pps: &[&ToyPublic]) -> Result<Log2Prob> {
        Ok(Log2Prob::ZERO)
    }
}

impl LinearAnswerPir for ToyPir {
    fn plan_matrix(&self, shape: &MatrixShape) -> Result<Plan> {
        Ok(self.plan_of(*shape))
    }
    fn setup_matrix<R: CryptoRng + ?Sized>(
        &self,
        db: CellMatrix,
        _ctx: &mut BuildCtx,
        _rng: &mut R,
    ) -> Result<PirSetup<Self>> {
        if db.space() != self.space {
            return Err(Error::Mismatch {
                what: "plaintext space",
            });
        }
        let public = ToyPublic {
            rows: db.rows(),
            lanes: db.lanes(),
            width: db.width(),
            kappa: self.space.kappa(),
        };
        Ok(PirSetup {
            public,
            client: (),
            server: ToyDb(db),
        })
    }
    fn query_vector<R: CryptoRng + ?Sized>(
        &self,
        pp: &ToyPublic,
        _cpriv: &mut (),
        x: &QueryVector,
        _rng: &mut R,
    ) -> Result<(Vec<u16>, u32)> {
        x.validate(pp.rows, self.space)?;
        let mut dense = vec![0u16; pp.rows as usize];
        match x {
            QueryVector::Unit(r) => dense[*r as usize] = 1,
            QueryVector::Sparse(s) => s.iter().for_each(|&(r, c)| dense[r as usize] = c),
            QueryVector::Dense(d) => dense.copy_from_slice(d),
            _ => return Err(Error::unsupported("query vector kind")),
        }
        Ok((dense, 0))
    }
    fn recover_vector(
        &self,
        _pp: &ToyPublic,
        _c: &mut (),
        _st: u32,
        a: &Vec<u16>,
    ) -> Result<Vec<u16>> {
        Ok(a.clone())
    }
    fn matrix_shape(&self, pp: &ToyPublic) -> Result<MatrixShape> {
        Ok(self.plan_for(pp)?.arrangement)
    }
}

pub fn pir(lanes: u32) -> ToyPir {
    ToyPir {
        lanes,
        space: sp(5),
    }
}

pub fn db(n: u64, w: u32, salt: u16) -> CellArray {
    let data = (0..n * u64::from(w))
        .map(|i| u16::try_from((i * 7 + u64::from(salt)) % 32).unwrap())
        .collect();
    CellArray::new(sp(5), w, data).unwrap()
}

// ---------------- an adapter that implements every capability trait ----------------

pub struct Direct;

#[derive(Clone, Debug, PartialEq)]
pub struct DirectPublic {
    pub codec: PayloadCodec,
    pub m: u64,
}
wire_struct!(DirectPublic { codec, m });

pub fn index_of(key: &[u8]) -> u64 {
    key.try_into().map(u64::from_le_bytes).unwrap_or(u64::MAX)
}

impl Adapter for Direct {
    type Public = DirectPublic;
    type Private = ();
    fn name(&self) -> String {
        "direct".into()
    }
    fn probes(&self) -> usize {
        1
    }
    fn fingerprint_bits(&self) -> u32 {
        16
    }
    fn cell_width(&self, codec: &PayloadCodec) -> u32 {
        codec.width()
    }
    fn encode(
        &self,
        kv: &dyn KvSource,
        codec: &PayloadCodec,
        ctx: &mut BuildCtx,
    ) -> Result<Encoded<Self>> {
        let m = kv.len() as u64;
        let w = codec.width() as usize;
        let mut data = vec![0u16; kv.len() * w];
        ctx.phase("place", || -> Result<()> {
            let (mut key, mut val) = (Vec::new(), vec![0u8; kv.value_len()]);
            for i in 0..kv.len() {
                kv.key_into(i, &mut key)?;
                kv.value_into(i, &mut val)?;
                let pos = usize::try_from(index_of(&key)).map_err(|_| Error::invalid("key"))?;
                let cell = data
                    .get_mut(pos * w..(pos + 1) * w)
                    .ok_or(Error::invalid("key out of range"))?;
                codec.encode(index_of(&key), &val, cell)?;
            }
            Ok(())
        })?;
        let db = RelaxedDb::single(CellArray::new(codec.space(), codec.width(), data)?);
        Ok(Encoded {
            db,
            public: DirectPublic { codec: *codec, m },
            private: (),
            report: EncodeReport::default(),
        })
    }
    fn codec(&self, pp: &DirectPublic) -> PayloadCodec {
        pp.codec
    }
    fn geometry(&self, pp: &DirectPublic) -> Geometry {
        Geometry {
            part_lens: vec![pp.m],
            cell_width: pp.codec.width(),
        }
    }
    fn locate(&self, _pp: &DirectPublic, key: &[u8], out: &mut Vec<Probe>) {
        out.clear();
        out.push(Probe {
            part: 0,
            pos: index_of(key),
        });
    }
    fn decode(&self, pp: &DirectPublic, key: &[u8], cells: &[&[u16]]) -> Option<Vec<u8>> {
        sum_decode(self, pp, key, cells)
    }
    fn bounds(&self, _pp: &DirectPublic) -> AdapterBounds {
        AdapterBounds {
            log2_delta: Log2Prob::ZERO,
            log2_xi: Log2Prob::new(-16.0).unwrap(),
            basis: Basis::Derived,
        }
    }
    fn plan(&self, shape: StoreShape, codec: &PayloadCodec) -> AdapterPlan {
        AdapterPlan {
            d: 1,
            parts: vec![shape.m],
            cell_width: codec.width(),
            expansion: 1.0,
            bounds: AdapterBounds {
                log2_delta: Log2Prob::ZERO,
                log2_xi: Log2Prob::new(-16.0).unwrap(),
                basis: Basis::Derived,
            },
            seed_bytes: 24,
            map_bytes: 0,
            aux_bytes: 0,
            basis: PlanBasis::Model,
            window: None,
        }
    }
}
impl Partite for Direct {}
impl Windowed for Direct {
    fn window(&self, pp: &DirectPublic) -> Window {
        Window {
            segments: pp.m,
            tau: 1,
            d: 1,
        }
    }
}
impl UnitWindowed for Direct {}
impl PickDecode for Direct {
    fn candidate_slots(&self, _pp: &DirectPublic) -> usize {
        1
    }
}
impl SumDecode for Direct {
    fn coefficients(&self, _pp: &DirectPublic, _key: &[u8], out: &mut [u16]) {
        out.fill(1);
    }
    fn check(&self, pp: &DirectPublic, key: &[u8], merged: &[u16]) -> Option<Vec<u8>> {
        let fp = pp.codec.fingerprint(merged);
        (fp == index_of(key) & 0xFFFF).then(|| {
            let mut v = vec![0u8; pp.codec.value_bytes() as usize];
            pp.codec.value_into(merged, &mut v);
            v
        })
    }
}
impl Mergeable for Direct {}

// ---------------- a linear adapter ----------------

pub struct DirectLinear {
    pub lanes: u32,
}

impl LinearAdapter for DirectLinear {
    type Public = (PayloadCodec, (u32, u32));
    type Private = Vec<u32>;
    fn name(&self) -> String {
        "direct-linear".into()
    }
    fn fingerprint_bits(&self) -> u32 {
        16
    }
    fn cell_width(&self, codec: &PayloadCodec) -> u32 {
        codec.width()
    }
    fn encode(
        &self,
        kv: &dyn KvSource,
        codec: &PayloadCodec,
        ctx: &mut BuildCtx,
    ) -> Result<LinearEncoded<Self>> {
        let enc = Direct.encode(kv, codec, ctx)?;
        let rows = u32::try_from(enc.db.total_cells().div_ceil(u64::from(self.lanes))).unwrap();
        let m = enc.db.flatten()?.into_matrix(self.lanes)?;
        Ok(LinearEncoded {
            db: m,
            public: (*codec, (rows, self.lanes)),
            private: vec![],
            report: EncodeReport::default(),
        })
    }
    fn codec(&self, pp: &Self::Public) -> PayloadCodec {
        pp.0
    }
    fn geometry(&self, pp: &Self::Public) -> LinearGeometry {
        LinearGeometry {
            rows: pp.1.0,
            lanes: pp.1.1,
            cell_width: pp.0.width(),
        }
    }
    fn locate(&self, pp: &Self::Public, key: &[u8]) -> QueryVector {
        QueryVector::Unit(u32::try_from(index_of(key) / u64::from(pp.1.1)).unwrap_or(u32::MAX))
    }
    fn decode(&self, pp: &Self::Public, key: &[u8], y: &[u16]) -> Option<Vec<u8>> {
        let (w, lane) = (
            pp.0.width() as usize,
            (index_of(key) % u64::from(pp.1.1)) as usize,
        );
        let cell = y.get(lane * w..(lane + 1) * w)?;
        (pp.0.fingerprint(cell) == index_of(key) & 0xFFFF).then(|| {
            let mut v = vec![0u8; pp.0.value_bytes() as usize];
            pp.0.value_into(cell, &mut v);
            v
        })
    }
    fn bounds(&self, _pp: &Self::Public) -> AdapterBounds {
        AdapterBounds {
            log2_delta: Log2Prob::ZERO,
            log2_xi: Log2Prob::ZERO,
            basis: Basis::Empirical,
        }
    }
    fn plan(&self, shape: StoreShape, codec: &PayloadCodec) -> LinearPlan {
        LinearPlan {
            rows: u32::try_from(shape.m.div_ceil(u64::from(self.lanes))).unwrap_or(u32::MAX),
            lanes: self.lanes,
            cell_width: codec.width(),
            expansion: 1.0,
            bounds: self.bounds(&(*codec, (0, 0))),
            seed_bytes: 0,
            map_bytes: 0,
            aux_bytes: 0,
            basis: PlanBasis::Model,
        }
    }
}

// ---------------- a toy lane structure, the placer and the fit utilities ----------------

pub struct Toy;

pub struct ToyLane {
    used: Vec<bool>,
    n: u32,
}

impl LaneStructure for Toy {
    type Public = ();
    type Item = u32; // the row a key needs
    type Lane = ToyLane;
    fn name(&self) -> String {
        "toy".into()
    }
    fn derive_public(&self, _seed: &Seed) {}
    fn min_rows(&self) -> u32 {
        2
    }
    fn item(&self, _pp: &(), rho: u32, key: &[u8]) -> u32 {
        u32::try_from(index_of(key) % u64::from(rho)).unwrap()
    }
    fn query_of(&self, item: &u32) -> QueryVector {
        QueryVector::Unit(*item)
    }
    fn lane_hash(&self, _pp: &(), key: &[u8], lanes: u32) -> u32 {
        u32::try_from(index_of(key) % u64::from(lanes)).unwrap()
    }
    fn new_lane(&self, rho: u32) -> Result<ToyLane> {
        Ok(ToyLane {
            used: vec![false; rho as usize],
            n: 0,
        })
    }
    fn try_insert(&self, lane: &mut ToyLane, item: &u32, _id: u32) -> Insertion {
        if lane.used[*item as usize] {
            return Insertion::Rejected { steps: 1 };
        }
        lane.used[*item as usize] = true;
        lane.n += 1;
        Insertion::Accepted { steps: 1 }
    }
    fn is_full(&self, lane: &ToyLane) -> bool {
        lane.n as usize == lane.used.len()
    }
    fn solve(
        &self,
        _pp: &(),
        rho: u32,
        items: &[u32],
        recs: &dyn LaneRecords,
        _seed: &Seed,
    ) -> Result<Vec<u16>> {
        // row `item` of the solution is the record that asked for it
        let w = recs.record_cells() as usize;
        let mut out = vec![0; rho as usize * w];
        for (i, &row) in items.iter().enumerate() {
            let dst = out
                .get_mut(row as usize * w..(row as usize + 1) * w)
                .ok_or(Error::invalid("row"))?;
            recs.write_record(i, dst);
        }
        Ok(out)
    }
}

/// Records of a toy lane: record `i` is `[i, i + 1, ..]` mod 32.
pub struct ToyRecords {
    pub n: usize,
    pub w: u32,
}

impl LaneRecords for ToyRecords {
    fn len(&self) -> usize {
        self.n
    }
    fn record_cells(&self) -> u32 {
        self.w
    }
    fn space(&self) -> PlainSpace {
        sp(5)
    }
    fn write_record(&self, pos: usize, out: &mut [u16]) {
        for (e, o) in out.iter_mut().enumerate() {
            *o = u16::try_from((pos + e) % 32).unwrap_or(0);
        }
    }
}

// ---------------- a keyword PIR: Direct adapter over ToyPir (one lane), d = 1 ----------------

pub struct ToyKeyword {
    pub pir: ToyPir,
}

pub struct ToyKwStateUnused {
    lane: u32,
}

impl KeywordPir for ToyKeyword {
    type Public = (DirectPublic, ToyPublic);
    type ClientPriv = ();
    type ServerDb = <ToyPir as IndexPir>::ServerDb;
    type Query = Vec<u16>;
    type QueryState = (u32, u32);
    type Answer = Vec<u16>;

    fn name(&self) -> String {
        "toy-keyword".into()
    }
    fn kind(&self) -> ConstructionKind {
        ConstructionKind::Generic
    }
    fn plan(&self, _store: &StoreShape) -> Result<KeywordPlan> {
        Err(Error::unsupported("plan"))
    }
    fn setup<R: CryptoRng + ?Sized>(
        &self,
        kv: &dyn KvSource,
        ctx: &mut BuildCtx,
        rng: &mut R,
    ) -> Result<KeywordSetup<Self>> {
        let codec = PayloadCodec::new(
            Direct.fingerprint_bits(),
            u32::try_from(kv.value_len()).unwrap(),
            sp(5),
        )?;
        let enc = Direct.encode(kv, &codec, ctx)?;
        let flat = enc.db.flatten()?;
        let s = self.pir.setup(flat, ctx, rng)?;
        let report = SetupReport::new(ctx.take_phases(), enc.report);
        Ok(KeywordSetup {
            public: (enc.public, s.public),
            client: (),
            server: s.server,
            report,
        })
    }
    fn query<R: CryptoRng + ?Sized>(
        &self,
        pp: &Self::Public,
        _c: &mut (),
        key: &[u8],
        rng: &mut R,
    ) -> Result<(Vec<u16>, (u32, u32))> {
        let mut probes = Vec::new();
        Direct.locate(&pp.0, key, &mut probes);
        let idx = Direct
            .geometry(&pp.0)
            .flat_index(&probes[0])
            .unwrap_or(u64::MAX);
        let (q, lane) = self.pir.query(&pp.1, &mut (), idx, rng)?;
        Ok((q, (lane, 0)))
    }
    fn answer(&self, pp: &Self::Public, db: &Self::ServerDb, q: &Vec<u16>) -> Result<Vec<u16>> {
        self.pir.answer(&pp.1, db, q)
    }
    fn recover(
        &self,
        pp: &Self::Public,
        _c: &mut (),
        st: (u32, u32),
        a: &Vec<u16>,
    ) -> Result<Option<Vec<u8>>> {
        let cell = self.pir.recover(&pp.1, &mut (), st.0, a)?;
        // the key is not in the state: Direct's check needs it, so the toy returns the raw value bytes
        let mut v = vec![0u8; pp.0.codec.value_bytes() as usize];
        pp.0.codec.value_into(&cell, &mut v);
        Ok(Some(v))
    }
    fn bounds(&self, pp: &Self::Public) -> Result<Bounds> {
        if pp.1.kappa != 5 {
            return Err(Error::Mismatch { what: "kappa" });
        }
        Ok(Bounds {
            construction: ConstructionKind::Generic,
            d: 1,
            instances: 1,
            theorem: "Thm 1",
            delta: BoundSum::new(vec![]),
            xi: BoundSum::new(vec![]),
            eps: EpsRule { instances: 1 },
            budget: BudgetRule::Q,
            overhead: ReductionOverhead {
                encode: 1,
                locate_extra: 2,
                pi_setup: 0,
                pi_query_per_q_plus_one: 0,
            },
        })
    }
    fn cost(&self, _pp: &Self::Public) -> Result<CostReport> {
        Err(Error::unsupported("cost"))
    }
}

pub fn kv(n: u64) -> VecKv {
    VecKv::new(
        2,
        (0..n)
            .map(|i| {
                (
                    i.to_le_bytes().to_vec(),
                    vec![u8::try_from(i % 31).unwrap(); 2],
                )
            })
            .collect(),
    )
    .unwrap()
}

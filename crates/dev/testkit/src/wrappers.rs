//! Wrappers around any PIR or keyword PIR (tower `Layer` style): [`Counting`] turns Table II's "work, queries,
//! answers" into assertions, and [`KwMutant`] are the generic mutants of a keyword PIR for the negative controls
//! of `keyword_pir_conformance!`.
use keyword_pir_core::rand_core::CryptoRng;
use keyword_pir_core::*;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

/// Counters of a [`Counting`] PIR.
#[derive(Debug, Default)]
pub struct Counters {
    /// Calls to `setup` and `setup_matrix`.
    pub setups: AtomicU64,
    /// Calls to `query` and `query_vector`.
    pub queries: AtomicU64,
    /// Runs of `answer` and `answer_partial`.
    pub answer_runs: AtomicU64,
    /// Answers produced by `answer` and `aggregate`: what the server sends.
    pub answers_sent: AtomicU64,
    /// Calls to `aggregate`.
    pub aggregates: AtomicU64,
    /// Calls to `recover`, `recover_sum` and `recover_vector`.
    pub recovers: AtomicU64,
    cells: Mutex<Vec<u64>>,
    measured: Mutex<Vec<u64>>,
}

impl Counters {
    /// The cells each `answer` run declares, in order: `plan_for(pp).work.cells_processed` of the PIR (padding
    /// included). This is the PIR's own claim, not a measurement; it checks how many runs there were and
    /// which instance's plan each used.
    pub fn cells_per_run(&self) -> Vec<u64> {
        self.cells.lock().map(|g| g.clone()).unwrap_or_default()
    }

    /// The cells each `answer` run actually processed according to the cell probe of
    /// [`Counting::with_cell_probe`], in order; empty without a probe.
    pub fn measured_cells_per_run(&self) -> Vec<u64> {
        self.measured.lock().map(|g| g.clone()).unwrap_or_default()
    }

    /// Load one counter.
    pub fn get(c: &AtomicU64) -> u64 {
        c.load(Ordering::Relaxed)
    }

    /// Reset every counter.
    pub fn reset(&self) {
        for c in [
            &self.setups,
            &self.queries,
            &self.answer_runs,
            &self.answers_sent,
            &self.aggregates,
            &self.recovers,
        ] {
            c.store(0, Ordering::Relaxed);
        }
        for v in [&self.cells, &self.measured] {
            if let Ok(mut g) = v.lock() {
                g.clear();
            }
        }
    }

    fn bump(c: &AtomicU64) {
        c.fetch_add(1, Ordering::Relaxed);
    }

    fn run(&self, cells: u64) {
        Self::bump(&self.answer_runs);
        if let Ok(mut g) = self.cells.lock() {
            g.push(cells);
        }
    }

    fn measured_run(&self, cells: u64) {
        if let Ok(mut g) = self.measured.lock() {
            g.push(cells);
        }
    }
}

/// Counts `setup / query / answer / recover` calls and the cells each `answer` run declares in the PIR's plan
/// (what the plan claims, see [`Counters::cells_per_run`]). With [`Counting::with_cell_probe`] it also records
/// the cells each run processed according to a counter the PIR itself updates (for `MockPir`, `cell_probe`).
/// Clone the [`Counting::counters`] handle before moving the PIR into a reduction.
#[derive(Clone, Debug)]
pub struct Counting<P> {
    inner: P,
    counters: Arc<Counters>,
    probe: Option<Arc<AtomicU64>>,
}

impl<P> Counting<P> {
    /// Wrap `inner` with fresh counters.
    pub fn new(inner: P) -> Self {
        Counting {
            inner,
            counters: Arc::new(Counters::default()),
            probe: None,
        }
    }

    /// Wrap `inner` and measure each `answer` run's work with `probe`, a counter of cells the PIR bumps as it
    /// works: the difference across one run is recorded in [`Counters::measured_cells_per_run`].
    pub fn with_cell_probe(inner: P, probe: Arc<AtomicU64>) -> Self {
        Counting {
            probe: Some(probe),
            ..Counting::new(inner)
        }
    }

    /// Run `f` as one `answer` run: declare `plan_cells` and record the cells the probe saw.
    fn timed_run<T>(&self, plan_cells: u64, f: impl FnOnce() -> Result<T>) -> Result<T> {
        self.counters.run(plan_cells);
        let before = self.probe.as_ref().map(|p| p.load(Ordering::Relaxed));
        let out = f();
        if let (Some(p), Some(before)) = (&self.probe, before) {
            self.counters
                .measured_run(p.load(Ordering::Relaxed).saturating_sub(before));
        }
        out
    }

    /// The shared counters.
    pub fn counters(&self) -> Arc<Counters> {
        Arc::clone(&self.counters)
    }

    /// The wrapped PIR.
    pub fn inner(&self) -> &P {
        &self.inner
    }
}

impl Counting<crate::mock::MockPir> {
    /// Wrap a [`MockPir`](crate::mock::MockPir) with the probe of its own work counter, so that the cells each
    /// run actually multiplies are measured next to the cells its plan declares.
    pub fn with_mock_probe(mock: crate::mock::MockPir) -> Self {
        let probe = mock.cell_probe();
        Counting::with_cell_probe(mock, probe)
    }
}

fn rewrap<
    P: IndexPir,
    Q: IndexPir<Public = P::Public, ClientPriv = P::ClientPriv, ServerDb = P::ServerDb>,
>(
    s: PirSetup<P>,
) -> PirSetup<Q> {
    PirSetup {
        public: s.public,
        client: s.client,
        server: s.server,
    }
}

impl<P: IndexPir> IndexPir for Counting<P> {
    type Public = P::Public;
    type ClientPriv = P::ClientPriv;
    type ServerDb = P::ServerDb;
    type Query = P::Query;
    type QueryState = P::QueryState;
    type Answer = P::Answer;

    fn info(&self) -> PirInfo {
        self.inner.info()
    }
    fn plain_space(&self) -> PlainSpace {
        self.inner.plain_space()
    }
    fn plan(&self, shape: &DbShape) -> Result<Plan> {
        self.inner.plan(shape)
    }
    fn plan_for(&self, pp: &Self::Public) -> Result<Plan> {
        self.inner.plan_for(pp)
    }
    fn requires_equal_parts(&self) -> bool {
        self.inner.requires_equal_parts()
    }
    fn setup<R: CryptoRng + ?Sized>(
        &self,
        db: CellArray,
        ctx: &mut BuildCtx,
        rng: &mut R,
    ) -> Result<PirSetup<Self>> {
        Counters::bump(&self.counters.setups);
        Ok(rewrap(self.inner.setup(db, ctx, rng)?))
    }
    fn client_init(&self, pp: &Self::Public) -> Result<Self::ClientPriv> {
        self.inner.client_init(pp)
    }
    fn query<R: CryptoRng + ?Sized>(
        &self,
        pp: &Self::Public,
        cpriv: &mut Self::ClientPriv,
        index: u64,
        rng: &mut R,
    ) -> Result<(Self::Query, Self::QueryState)> {
        Counters::bump(&self.counters.queries);
        self.inner.query(pp, cpriv, index, rng)
    }
    fn answer(
        &self,
        pp: &Self::Public,
        db: &Self::ServerDb,
        query: &Self::Query,
    ) -> Result<Self::Answer> {
        let plan_cells = self.inner.plan_for(pp)?.work.cells_processed;
        Counters::bump(&self.counters.answers_sent);
        self.timed_run(plan_cells, || self.inner.answer(pp, db, query))
    }
    fn recover(
        &self,
        pp: &Self::Public,
        cpriv: &mut Self::ClientPriv,
        state: Self::QueryState,
        answer: &Self::Answer,
    ) -> Result<Vec<u16>> {
        Counters::bump(&self.counters.recovers);
        self.inner.recover(pp, cpriv, state, answer)
    }
    fn sizes(&self, pp: &Self::Public) -> Result<Sizes> {
        self.inner.sizes(pp)
    }
    fn log2_correctness(&self, pp: &Self::Public) -> Result<Log2Prob> {
        self.inner.log2_correctness(pp)
    }
}

impl<P: AdditivePir> AdditivePir for Counting<P> {
    type Partial = P::Partial;

    fn additive_available(&self) -> Result<()> {
        self.inner.additive_available()
    }
    fn alignment_hint(&self) -> AlignmentHint {
        self.inner.alignment_hint()
    }
    fn plan_sum(&self, shapes: &[DbShape]) -> Result<Log2Prob> {
        self.inner.plan_sum(shapes)
    }
    fn plan_sum_alt(&self, shapes: &[DbShape]) -> Result<Option<(BoundLabel, Log2Prob)>> {
        self.inner.plan_sum_alt(shapes)
    }
    fn answer_partial(
        &self,
        pp: &Self::Public,
        db: &Self::ServerDb,
        q: &Self::Query,
    ) -> Result<Self::Partial> {
        let plan_cells = self.inner.plan_for(pp)?.work.cells_processed;
        self.timed_run(plan_cells, || self.inner.answer_partial(pp, db, q))
    }
    fn finalize(&self, pp: &Self::Public, partial: Self::Partial) -> Result<Self::Answer> {
        self.inner.finalize(pp, partial)
    }
    fn aggregate(
        &self,
        pps: &[&Self::Public],
        partials: Vec<Self::Partial>,
    ) -> Result<Self::Answer> {
        Counters::bump(&self.counters.aggregates);
        Counters::bump(&self.counters.answers_sent);
        self.inner.aggregate(pps, partials)
    }
    fn recover_sum(
        &self,
        pps: &[&Self::Public],
        cprivs: &mut [&mut Self::ClientPriv],
        states: Vec<Self::QueryState>,
        answer: &Self::Answer,
        slot: u32,
    ) -> Result<Vec<u16>> {
        Counters::bump(&self.counters.recovers);
        self.inner.recover_sum(pps, cprivs, states, answer, slot)
    }
    fn alignment(&self, pp: &Self::Public) -> Result<Alignment> {
        self.inner.alignment(pp)
    }
    fn merge_slot(&self, pp: &Self::Public, index: u64) -> Result<u32> {
        self.inner.merge_slot(pp, index)
    }
    fn log2_correctness_sum(&self, pps: &[&Self::Public]) -> Result<Log2Prob> {
        self.inner.log2_correctness_sum(pps)
    }
    fn log2_correctness_sum_alt(
        &self,
        pps: &[&Self::Public],
    ) -> Result<Option<(BoundLabel, Log2Prob)>> {
        self.inner.log2_correctness_sum_alt(pps)
    }
}

impl<P: LinearAnswerPir> LinearAnswerPir for Counting<P> {
    fn linear_available(&self) -> Result<()> {
        self.inner.linear_available()
    }
    fn plan_matrix(&self, shape: &MatrixShape) -> Result<Plan> {
        self.inner.plan_matrix(shape)
    }
    fn setup_matrix<R: CryptoRng + ?Sized>(
        &self,
        db: CellMatrix,
        ctx: &mut BuildCtx,
        rng: &mut R,
    ) -> Result<PirSetup<Self>> {
        Counters::bump(&self.counters.setups);
        Ok(rewrap(self.inner.setup_matrix(db, ctx, rng)?))
    }
    fn query_vector<R: CryptoRng + ?Sized>(
        &self,
        pp: &Self::Public,
        cpriv: &mut Self::ClientPriv,
        x: &QueryVector,
        rng: &mut R,
    ) -> Result<(Self::Query, Self::QueryState)> {
        Counters::bump(&self.counters.queries);
        self.inner.query_vector(pp, cpriv, x, rng)
    }
    fn recover_vector(
        &self,
        pp: &Self::Public,
        cpriv: &mut Self::ClientPriv,
        state: Self::QueryState,
        answer: &Self::Answer,
    ) -> Result<Vec<u16>> {
        Counters::bump(&self.counters.recovers);
        self.inner.recover_vector(pp, cpriv, state, answer)
    }
    fn matrix_shape(&self, pp: &Self::Public) -> Result<MatrixShape> {
        self.inner.matrix_shape(pp)
    }
    fn log2_correctness_vector(&self, pp: &Self::Public) -> Result<Log2Prob> {
        self.inner.log2_correctness_vector(pp)
    }
}

/// How a [`KwMutant`] misbehaves. Not part of the stable API.
#[doc(hidden)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KwFlaw {
    /// `cost` reports one query byte too many (`costs_match_wire`).
    LyingCost,
    /// `bounds` reports one more PIR instance in the advantage factor (`bounds_formula`).
    LyingBounds,
    /// Every second `query` skips one draw of the client rng (`transcript_deterministic`).
    NondetQuery,
    /// `query` of an absent key panics (`absent_never_panics`).
    PanicOnAbsent,
    /// `query` of an absent key fails, so its message count differs (`query_shape_independent`).
    LeakyShape,
    /// `setup` builds the inner reduction with a build seed drawn from the setup rng, so `Public` depends on the
    /// rng (`setup_is_pure`).
    SetupSeedFromRng,
    /// `client_init` fails although the reduction supports it (`client_from_bytes`).
    ClientInitBroken,
    /// `recover` turns an absent key's `None` into a value (`e2e`, the absent half).
    AbsentAccepted,
}

/// A keyword PIR with one deliberate bug, generic over the reduction.
#[doc(hidden)]
pub struct KwMutant<K> {
    inner: K,
    flaw: KwFlaw,
    tick: AtomicU64,
}

impl<K> std::fmt::Debug for KwMutant<K> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("KwMutant")
            .field("flaw", &self.flaw)
            .finish_non_exhaustive()
    }
}

impl<K> KwMutant<K> {
    /// Wrap `inner`.
    pub fn new(inner: K, flaw: KwFlaw) -> Self {
        KwMutant {
            inner,
            flaw,
            tick: AtomicU64::new(0),
        }
    }

    /// The wrapped reduction.
    pub fn inner(&self) -> &K {
        &self.inner
    }
}

impl<K: KeywordPir> KeywordPir for KwMutant<K> {
    type Public = K::Public;
    type ClientPriv = K::ClientPriv;
    type ServerDb = K::ServerDb;
    type Query = K::Query;
    type QueryState = K::QueryState;
    type Answer = K::Answer;

    fn name(&self) -> String {
        format!("{}+{:?}", self.inner.name(), self.flaw)
    }
    fn kind(&self) -> ConstructionKind {
        self.inner.kind()
    }
    fn index_caps(&self) -> Caps {
        self.inner.index_caps()
    }
    fn plan(&self, store: &StoreShape) -> Result<KeywordPlan> {
        self.inner.plan(store)
    }
    fn setup<R: CryptoRng + ?Sized>(
        &self,
        kv: &dyn KvSource,
        ctx: &mut BuildCtx,
        rng: &mut R,
    ) -> Result<KeywordSetup<Self>> {
        let s = if self.flaw == KwFlaw::SetupSeedFromRng {
            let mut seeded =
                BuildCtx::new(Seed::from_u64(rng.next_u64())).with_threads(ctx.threads());
            self.inner.setup(kv, &mut seeded, rng)?
        } else {
            self.inner.setup(kv, ctx, rng)?
        };
        Ok(KeywordSetup {
            public: s.public,
            client: s.client,
            server: s.server,
            report: s.report,
        })
    }
    fn client_init(&self, pp: &Self::Public) -> Result<Self::ClientPriv> {
        if self.flaw == KwFlaw::ClientInitBroken {
            return Err(Error::invalid("KwMutant flaw: client_init"));
        }
        self.inner.client_init(pp)
    }
    fn query<R: CryptoRng + ?Sized>(
        &self,
        pp: &Self::Public,
        cpriv: &mut Self::ClientPriv,
        key: &[u8],
        rng: &mut R,
    ) -> Result<(Self::Query, Self::QueryState)> {
        let absent = key.starts_with(b"absent");
        match self.flaw {
            KwFlaw::PanicOnAbsent if absent => panic!("KwMutant flaw: absent key"),
            KwFlaw::LeakyShape if absent => return Err(Error::invalid("leaky shape")),
            KwFlaw::NondetQuery if self.tick.fetch_add(1, Ordering::Relaxed) % 2 == 1 => {
                let _ = rng.next_u64();
            }
            _ => {}
        }
        self.inner.query(pp, cpriv, key, rng)
    }
    fn answer(
        &self,
        pp: &Self::Public,
        db: &Self::ServerDb,
        q: &Self::Query,
    ) -> Result<Self::Answer> {
        self.inner.answer(pp, db, q)
    }
    fn recover(
        &self,
        pp: &Self::Public,
        cpriv: &mut Self::ClientPriv,
        st: Self::QueryState,
        a: &Self::Answer,
    ) -> Result<Option<Vec<u8>>> {
        let got = self.inner.recover(pp, cpriv, st, a)?;
        if self.flaw == KwFlaw::AbsentAccepted && got.is_none() {
            return Ok(Some(vec![0]));
        }
        Ok(got)
    }
    fn bounds(&self, pp: &Self::Public) -> Result<Bounds> {
        let mut b = self.inner.bounds(pp)?;
        if self.flaw == KwFlaw::LyingBounds {
            b.eps.instances += 1;
        }
        Ok(b)
    }
    fn cost(&self, pp: &Self::Public) -> Result<CostReport> {
        let mut c = self.inner.cost(pp)?;
        if self.flaw == KwFlaw::LyingCost {
            c.query_bytes += 1;
        }
        Ok(c)
    }
}

//! `run` and `trace`: build a recipe on a small store and check it.
//!
//! Both go through the typed zoo dispatcher when it has an arm for the recipe (`path = typed`) and through
//! `assemble` otherwise (`path = dyn`). One body, `Job::go`, serves both: it is written against the small
//! [`Scheme`] trait, which a typed construction and an erased one both implement.
//!
//! Timings come from the core `Stopwatch` and are indicative: every document stamps `contract = false` (D37).
use crate::args::{MAX_RUN_KEYS, MAX_RUN_M, RunArgs, TRACE_DEFAULT_M, TraceArgs, TraceFormat};
use crate::explain::group;
use crate::target::{is_insecure, resolve_variant};
use crate::{CmdResult, Ctx, Failure, Output, exit, provenance};
use keyword_pir_catalogue::{AdapterValue, assemble_adapter, assemble_recipe, to_registry_expr};
use keyword_pir_core::num::{sat_u32, u64_of};
use keyword_pir_core::rand_core::SeedableRng;
use keyword_pir_core::{
    Bounds, BuildCtx, ConstructionKind, CostReport, KeywordPir, KeywordPlan, KvSource,
    PayloadCodec, PlainSpace, Result as CoreResult, SetupReport, Stopwatch, StoreShape, Wire,
};
use keyword_pir_erased::{
    ClientBox, DynPublic, ErasedKeywordPir, Msg, ServerBox, StateBox, TraceTree,
};
use keyword_pir_recipe::result::{
    ChecksInfo, CostInfo, DriftEntry, Execution, RESULT_SCHEMA, RecipeRef, ResolvedInfo,
    ResultKind, ResultSidecar, Scalar, ShapeInfo, StoreRef, Timing,
};
use keyword_pir_recipe::{DeltaTarget, PinTable, ResolvedRecipe};
use keyword_pir_registry::Registry;
use keyword_pir_zoo::{
    ArmInfo, BenchKeyword, KeywordVisitor, PinFacts, SyntheticKv, absent_key_bytes, dispatch,
    key_bytes,
};
use rand_chacha::ChaCha20Rng;
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;
use std::fmt::Write as _;

// ---------------------------------------------------------------------------------------------------------
// One interface over a typed construction and an erased one
// ---------------------------------------------------------------------------------------------------------

/// What a built instance holds.
pub struct Built<S: Scheme + ?Sized> {
    /// `pp`.
    pub pp: S::Pp,
    /// `cpriv`.
    pub cp: S::Cp,
    /// `DB~` and the adapter's server data.
    pub db: S::Db,
    /// The phases of Setup.
    pub report: SetupReport,
}

impl<S: Scheme + ?Sized> std::fmt::Debug for Built<S> {
    /// The phase report only: the public, the client secret and the database are not printed.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Built")
            .field("report", &self.report)
            .finish_non_exhaustive()
    }
}

/// A keyword PIR, typed or erased.
pub trait Scheme {
    /// `pp`.
    type Pp: Wire;
    /// `cpriv`.
    type Cp;
    /// `DB~`.
    type Db;
    /// A query.
    type Q: Wire;
    /// The query state.
    type St;
    /// An answer.
    type A: Wire;

    /// The construction's name.
    fn name(&self) -> String;
    /// The construction.
    fn kind(&self) -> ConstructionKind;
    /// Plan from sizes alone.
    ///
    /// # Errors
    /// What the construction reports for an unplannable shape.
    fn plan(&self, s: &StoreShape) -> CoreResult<KeywordPlan>;
    /// `Setup`.
    ///
    /// # Errors
    /// What the construction reports when it cannot be built on `kv`.
    fn setup(
        &self,
        kv: &dyn KvSource,
        ctx: &mut BuildCtx,
        rng: &mut ChaCha20Rng,
    ) -> CoreResult<Built<Self>>;
    /// `Query`.
    ///
    /// # Errors
    /// What the construction reports for a key it cannot query.
    fn query(
        &self,
        pp: &Self::Pp,
        cp: &mut Self::Cp,
        key: &[u8],
        rng: &mut ChaCha20Rng,
    ) -> CoreResult<(Self::Q, Self::St)>;
    /// `Answer`.
    ///
    /// # Errors
    /// What the construction reports for a query that does not fit the database.
    fn answer(&self, pp: &Self::Pp, db: &Self::Db, q: &Self::Q) -> CoreResult<Self::A>;
    /// `Recover`.
    ///
    /// # Errors
    /// What the construction reports for an answer that does not fit the query state.
    fn recover(
        &self,
        pp: &Self::Pp,
        cp: &mut Self::Cp,
        st: Self::St,
        a: &Self::A,
    ) -> CoreResult<Option<Vec<u8>>>;
    /// The built cost columns.
    ///
    /// # Errors
    /// What the construction reports when the public parameters carry no shape.
    fn cost(&self, pp: &Self::Pp) -> CoreResult<CostReport>;
    /// The built bounds.
    ///
    /// # Errors
    /// What the construction reports when the public parameters carry no shape.
    fn bounds(&self, pp: &Self::Pp) -> CoreResult<Bounds>;
    /// The construction-level facts of a key; the server's view is attached only when `db` is given.
    ///
    /// # Errors
    /// What the construction reports for its bounds.
    fn describe(&self, pp: &Self::Pp, db: Option<&Self::Db>, key: &[u8]) -> CoreResult<TraceTree>;
}

/// A typed construction.
pub struct Typed<K>(pub K);

impl<K: KeywordPir> std::fmt::Debug for Typed<K> {
    /// The construction's name only.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("Typed").field(&self.0.name()).finish()
    }
}

impl<K: KeywordPir> Scheme for Typed<K> {
    type Pp = K::Public;
    type Cp = K::ClientPriv;
    type Db = K::ServerDb;
    type Q = K::Query;
    type St = K::QueryState;
    type A = K::Answer;

    fn name(&self) -> String {
        self.0.name()
    }
    fn kind(&self) -> ConstructionKind {
        self.0.kind()
    }
    fn plan(&self, s: &StoreShape) -> CoreResult<KeywordPlan> {
        self.0.plan(s)
    }
    fn setup(
        &self,
        kv: &dyn KvSource,
        ctx: &mut BuildCtx,
        rng: &mut ChaCha20Rng,
    ) -> CoreResult<Built<Self>> {
        let s = self.0.setup(kv, ctx, rng)?;
        Ok(Built {
            pp: s.public,
            cp: s.client,
            db: s.server,
            report: s.report,
        })
    }
    fn query(
        &self,
        pp: &K::Public,
        cp: &mut K::ClientPriv,
        key: &[u8],
        rng: &mut ChaCha20Rng,
    ) -> CoreResult<(K::Query, K::QueryState)> {
        self.0.query(pp, cp, key, rng)
    }
    fn answer(&self, pp: &K::Public, db: &K::ServerDb, q: &K::Query) -> CoreResult<K::Answer> {
        self.0.answer(pp, db, q)
    }
    fn recover(
        &self,
        pp: &K::Public,
        cp: &mut K::ClientPriv,
        st: K::QueryState,
        a: &K::Answer,
    ) -> CoreResult<Option<Vec<u8>>> {
        self.0.recover(pp, cp, st, a)
    }
    fn cost(&self, pp: &K::Public) -> CoreResult<CostReport> {
        self.0.cost(pp)
    }
    fn bounds(&self, pp: &K::Public) -> CoreResult<Bounds> {
        self.0.bounds(pp)
    }
    fn describe(
        &self,
        pp: &K::Public,
        db: Option<&K::ServerDb>,
        key: &[u8],
    ) -> CoreResult<TraceTree> {
        keyword_pir_erased::describe(&self.0, pp, db.is_some(), key)
    }
}

/// An erased construction (the `dyn` path).
pub struct Dyn(pub Box<dyn ErasedKeywordPir>);

impl std::fmt::Debug for Dyn {
    /// The construction's name only.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("Dyn").field(&self.0.name()).finish()
    }
}

impl Scheme for Dyn {
    type Pp = DynPublic;
    type Cp = ClientBox;
    type Db = ServerBox;
    type Q = Msg;
    type St = StateBox;
    type A = Msg;

    fn name(&self) -> String {
        self.0.name()
    }
    fn kind(&self) -> ConstructionKind {
        self.0.kind()
    }
    fn plan(&self, s: &StoreShape) -> CoreResult<KeywordPlan> {
        self.0.plan(s)
    }
    fn setup(
        &self,
        kv: &dyn KvSource,
        ctx: &mut BuildCtx,
        rng: &mut ChaCha20Rng,
    ) -> CoreResult<Built<Self>> {
        let s = self.0.setup(kv, ctx, rng)?;
        Ok(Built {
            pp: s.public,
            cp: s.client,
            db: s.server,
            report: s.report,
        })
    }
    fn query(
        &self,
        pp: &DynPublic,
        cp: &mut ClientBox,
        key: &[u8],
        rng: &mut ChaCha20Rng,
    ) -> CoreResult<(Msg, StateBox)> {
        self.0.query(pp, cp, key, rng)
    }
    fn answer(&self, pp: &DynPublic, db: &ServerBox, q: &Msg) -> CoreResult<Msg> {
        self.0.answer(pp, &**db, q)
    }
    fn recover(
        &self,
        pp: &DynPublic,
        cp: &mut ClientBox,
        st: StateBox,
        a: &Msg,
    ) -> CoreResult<Option<Vec<u8>>> {
        self.0.recover(pp, cp, st, a)
    }
    fn cost(&self, pp: &DynPublic) -> CoreResult<CostReport> {
        self.0.cost(pp)
    }
    fn bounds(&self, pp: &DynPublic) -> CoreResult<Bounds> {
        self.0.bounds(pp)
    }
    fn describe(
        &self,
        pp: &DynPublic,
        db: Option<&ServerBox>,
        key: &[u8],
    ) -> CoreResult<TraceTree> {
        self.0.trace(pp, db.map(|d| &**d), key)
    }
}

// ---------------------------------------------------------------------------------------------------------
// The synthetic store
// ---------------------------------------------------------------------------------------------------------

/// The synthetic store of a recipe: the bench's own (`le64(i)` keys, values from the recipe seed), so a recipe
/// names one store whichever tool builds it and the paper-scale pins are checked on the keys that wrote them.
///
/// # Errors
/// [`Failure`] (usage) when `m` or the value size does not fit in memory.
pub fn synthetic_store(r: &ResolvedRecipe) -> Result<SyntheticKv, Failure> {
    let m = usize::try_from(r.store.m).map_err(|_| Failure::usage("--m does not fit in memory"))?;
    let vb = usize::try_from(r.store.value_bytes.unwrap_or(0))
        .map_err(|_| Failure::usage("the value size does not fit in memory"))?;
    Ok(SyntheticKv::new(&r.seed, m, vb))
}

/// A key given on the command line: text, or `0x` (or `hex:`) and hex digits. `text:` forces text, so a text
/// key that starts with `0x` is written `text:0x...`. The present keys of the synthetic store are the 8-byte
/// little-endian indices, so key 7 is `0x0700000000000000`.
///
/// # Errors
/// [`Failure`] (usage) for a hex key with an odd number of digits or a non-hex digit.
pub fn parse_key(s: &str) -> Result<Vec<u8>, Failure> {
    if let Some(text) = s.strip_prefix("text:") {
        return Ok(text.as_bytes().to_vec());
    }
    let Some(hex) = s.strip_prefix("0x").or_else(|| s.strip_prefix("hex:")) else {
        return Ok(s.as_bytes().to_vec());
    };
    if hex.len() % 2 != 0 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(Failure::usage(
            "a hex key (0x... or hex:...) needs an even number of hex digits",
        ));
    }
    (0..hex.len())
        .step_by(2)
        .map(|i| {
            u8::from_str_radix(&hex[i..i + 2], 16)
                .map_err(|_| Failure::usage("bad hex digit in the key"))
        })
        .collect()
}

// ---------------------------------------------------------------------------------------------------------
// The report of one run
// ---------------------------------------------------------------------------------------------------------

/// Everything `run` observed.
#[derive(Debug)]
pub struct RunReport {
    /// `typed` or `dyn`.
    pub path: &'static str,
    /// The construction's name.
    pub name: String,
    /// The plan made before Setup.
    pub plan: KeywordPlan,
    /// The cost columns of the built instance.
    pub built: CostReport,
    /// The bounds of the built instance.
    pub bounds: Bounds,
    /// Setup phases, summed by name: `(name, nanoseconds)`.
    pub phases: Vec<(String, u64)>,
    /// Wall clock of Setup.
    pub setup_ns: u64,
    /// Present keys that decoded, and how many were tried.
    pub present: (u32, u32),
    /// Absent keys that gave bottom, and how many were tried.
    pub absent: (u32, u32),
    /// Nanoseconds of each `Answer`.
    pub answer_ns: Vec<u64>,
    /// Nanoseconds of each `Query`.
    pub query_ns: Vec<u64>,
    /// Nanoseconds of each `Recover`.
    pub recover_ns: Vec<u64>,
    /// Measured payload bytes of the last query, answer and public parameters.
    pub wire: (u64, u64, u64),
}

/// What a job returns.
#[derive(Debug)]
pub enum Done {
    /// A `run`.
    Run(Box<RunReport>),
    /// A `trace`.
    Trace(Box<TraceTree>),
}

/// What to do with a scheme.
#[derive(Debug)]
pub enum Job<'a> {
    /// Check `keys` present and `keys` absent keys.
    Run {
        /// The recipe.
        recipe: &'a ResolvedRecipe,
        /// The store.
        store: &'a SyntheticKv,
        /// Keys to check of each kind.
        keys: u32,
    },
    /// Describe one key.
    Trace {
        /// The recipe.
        recipe: &'a ResolvedRecipe,
        /// The store.
        store: &'a SyntheticKv,
        /// The key.
        key: &'a [u8],
        /// Attach the server's view.
        server: bool,
    },
}

/// The seed of the generator `run` feeds to Setup and to every Query. It is fixed on purpose: a `run` is a
/// reproducible check on a synthetic store, and its output says so. It is never a client's generator: a real
/// client's query randomness (the LWE secrets of `Query`) must be fresh and secret, or the server can recompute
/// it and read the queried index off the query (S2).
const RUN_RNG_SEED: u64 = 0x6b65_7977_6f72_6421;

/// The seed of the generator `trace` gives to Setup (it makes no query).
const TRACE_RNG_SEED: u64 = 0x7472_6163_6521;

fn nanos(sw: &Stopwatch) -> u64 {
    sw.elapsed_ns()
}

impl Job<'_> {
    /// Run the job on `s`.
    fn go<S: Scheme>(&self, s: &S, path: &'static str) -> Result<Done, Failure> {
        match self {
            Job::Run {
                recipe,
                store,
                keys,
            } => run_checks(s, path, recipe, store, *keys).map(|r| Done::Run(Box::new(r))),
            Job::Trace {
                recipe,
                store,
                key,
                server,
            } => trace_scheme(s, recipe, store, key, *server).map(|t| Done::Trace(Box::new(t))),
        }
    }
}

fn run_checks<S: Scheme>(
    s: &S,
    path: &'static str,
    r: &ResolvedRecipe,
    store: &SyntheticKv,
    keys: u32,
) -> Result<RunReport, Failure> {
    let m = r.store.m;
    // A store of m pairs has m distinct present keys: more would repeat the last one and still report success.
    let present_keys = keys.min(sat_u32(m));
    let vb = r.store.value_bytes.unwrap_or(0);
    let shape = StoreShape { m, value_bytes: vb };
    let plan = s.plan(&shape)?;
    let mut ctx = BuildCtx::new(r.seed.clone());
    let mut rng = ChaCha20Rng::seed_from_u64(RUN_RNG_SEED);
    let sw = Stopwatch::start();
    let mut b = s.setup(store, &mut ctx, &mut rng)?;
    let setup_ns = nanos(&sw);
    let built = s.cost(&b.pp)?;
    let bounds = s.bounds(&b.pp)?;
    let mut phases: BTreeMap<String, u64> = BTreeMap::new();
    for p in &b.report.phases {
        *phases.entry(p.name.to_string()).or_default() += p.nanos;
    }
    let mut report = RunReport {
        path,
        name: s.name(),
        plan,
        built,
        bounds,
        phases: Vec::new(),
        setup_ns,
        present: (0, present_keys),
        absent: (0, keys),
        answer_ns: Vec::new(),
        query_ns: Vec::new(),
        recover_ns: Vec::new(),
        wire: (0, 0, u64_of(b.pp.payload_len())),
    };
    // Phases in the order they first ran.
    let mut seen = Vec::new();
    for p in &b.report.phases {
        if !seen.contains(&p.name) {
            seen.push(p.name);
        }
    }
    report.phases = seen
        .into_iter()
        .map(|n| (n.to_string(), phases.get(n).copied().unwrap_or(0)))
        .collect();
    let step = (m / u64::from(present_keys.max(1))).max(1);
    for t in 0..u64::from(present_keys) {
        let i = (t * step).min(m.saturating_sub(1));
        let got = one_lookup(s, &mut b, &key_bytes(i), &mut rng, &mut report)?;
        report.wire.0 = got.query_bytes;
        report.wire.1 = got.answer_bytes;
        if got.value.as_deref() == Some(store.value(i).as_slice()) {
            report.present.0 += 1;
        }
    }
    for j in 0..u64::from(keys) {
        let got = one_lookup(s, &mut b, &absent_key_bytes(m, j), &mut rng, &mut report)?;
        if got.value.is_none() {
            report.absent.0 += 1;
        }
    }
    Ok(report)
}

/// What one lookup returned and the payload bytes it put on the wire.
struct Lookup {
    value: Option<Vec<u8>>,
    query_bytes: u64,
    answer_bytes: u64,
}

fn one_lookup<S: Scheme>(
    s: &S,
    b: &mut Built<S>,
    key: &[u8],
    rng: &mut ChaCha20Rng,
    rep: &mut RunReport,
) -> Result<Lookup, Failure> {
    let sw = Stopwatch::start();
    let (q, st) = s.query(&b.pp, &mut b.cp, key, rng)?;
    rep.query_ns.push(nanos(&sw));
    let sw = Stopwatch::start();
    let a = s.answer(&b.pp, &b.db, &q)?;
    rep.answer_ns.push(nanos(&sw));
    let sw = Stopwatch::start();
    let got = s.recover(&b.pp, &mut b.cp, st, &a)?;
    rep.recover_ns.push(nanos(&sw));
    Ok(Lookup {
        value: got,
        query_bytes: u64_of(q.payload_len()),
        answer_bytes: u64_of(a.payload_len()),
    })
}

// ---------------------------------------------------------------------------------------------------------
// The visitor of the typed dispatcher
// ---------------------------------------------------------------------------------------------------------

struct Visit<'a, 'b>(&'a Job<'b>);

impl KeywordVisitor for Visit<'_, '_> {
    type Out = Result<Done, Failure>;

    fn visit<K: BenchKeyword>(
        self,
        scheme: K,
        _arm: &ArmInfo,
        _recipe: &ResolvedRecipe,
    ) -> Self::Out {
        self.0.go(&Typed(scheme), "typed")
    }
}

/// Run `job` through the typed dispatcher, or through `assemble` when no arm exists.
fn execute_job(reg: &Registry, r: &ResolvedRecipe, job: &Job<'_>) -> Result<Done, Failure> {
    match dispatch(r, Visit(job)) {
        Some(Ok(done)) => done,
        Some(Err(e)) => Err(Failure::from(e)),
        None => {
            let k = assemble_recipe(reg, r).map_err(|e| match e.code {
                Some(code) => Failure::incompatible(format!("{code}: {}", e.source)),
                None => Failure::from(e.source),
            })?;
            job.go(&Dyn(k), "dyn")
        }
    }
}

// ---------------------------------------------------------------------------------------------------------
// run
// ---------------------------------------------------------------------------------------------------------

fn prepare(
    ctx: &Ctx,
    variant: &str,
    m: Option<u64>,
    default_cap: Option<u64>,
    allow_insecure: bool,
) -> Result<ResolvedRecipe, Failure> {
    if let Some(m) = m.filter(|&m| m > MAX_RUN_M) {
        return Err(Failure::usage(format!(
            "--m {m} is above the cap of 2^27 = {MAX_RUN_M} pairs"
        )));
    }
    let mut r = resolve_variant(ctx, variant)?;
    if r.construction.is_none() {
        return Err(Failure::usage(format!(
            "`{}` is a sweep: `run` builds one composition",
            r.variant
        )));
    }
    if is_insecure(&r) && !allow_insecure {
        return Err(Failure::usage(format!(
            "`{}` uses the INSECURE MockPir; pass --allow-insecure to run it (its results are stamped insecure)",
            r.variant
        )));
    }
    let holes = r.holes();
    if !holes.is_empty() {
        let list: Vec<String> = holes.iter().map(|(id, p)| format!("{id}.{p}")).collect();
        return Err(Failure::usage(format!(
            "the expression has holes ({}): a hole is an error in `run`",
            list.join(", ")
        )));
    }
    // Without `--m` the recipe's own scale applies, except that `trace` caps it at its default.
    let m = m.or(default_cap.filter(|&cap| r.store.m > cap));
    if let Some(m) = m {
        r = r
            .with_store_m(m)
            .map_err(|e| Failure::usage(e.to_string()))?;
    }
    if r.store.value_bytes.is_none() {
        return Err(Failure::usage("the recipe has no value size"));
    }
    Ok(r)
}

/// The verdict of the pins of a variant on the built shape: the bench's check (`PinFacts::drift`), every pin key
/// of `PIN_KEYS` compared, `(text, ok)`. `pins` is `None` or empty for an unpinned variant.
#[must_use]
pub fn judge_pins(pins: Option<&PinTable>, built: &CostReport) -> (String, bool) {
    let Some(pins) = pins.filter(|p| !p.is_empty()) else {
        return ("unpinned".to_string(), true);
    };
    let drift = PinFacts::from_cost(built).drift(pins);
    if drift.is_empty() {
        ("ok".to_string(), true)
    } else {
        (format!("drift ({})", drift.join("; ")), false)
    }
}

fn pin_status(ctx: &Ctx, r: &ResolvedRecipe, built: &CostReport) -> (String, bool) {
    if !r.is_paper_scale() {
        return (
            format!(
                "n/a (m != {})",
                group(keyword_pir_recipe::recipe::PAPER_SCALE_M)
            ),
            true,
        );
    }
    let pins = ctx
        .recipes
        .iter()
        .find(|x| x.base_id() == r.base_id())
        .and_then(|x| x.pins(&r.variant));
    judge_pins(pins, built)
}

/// The names of the checks of `run` that failed (empty: the run passes, exit 0).
#[must_use]
pub fn failed_checks(
    present: (u32, u32),
    absent: (u32, u32),
    wire_ok: bool,
    pins_ok: bool,
    delta_missed: bool,
) -> Vec<&'static str> {
    let mut f = Vec::new();
    if present.0 != present.1 {
        f.push("present keys");
    }
    if absent.0 != absent.1 {
        f.push("absent keys");
    }
    if !wire_ok {
        f.push("wire bytes differ from the cost columns");
    }
    if !pins_ok {
        f.push("pins");
    }
    if delta_missed {
        f.push("delta target");
    }
    f
}

fn secs(ns: u64) -> String {
    // Nanosecond counts of a run are far below 2^53.
    #[allow(clippy::cast_precision_loss)]
    let s = ns as f64 / 1e9;
    format!("{s:.3} s")
}

fn mean_ms(v: &[u64]) -> f64 {
    if v.is_empty() {
        return 0.0;
    }
    // See `secs`.
    #[allow(clippy::cast_precision_loss)]
    let m = v.iter().sum::<u64>() as f64 / v.len() as f64 / 1e6;
    m
}

fn stats(v: &[u64]) -> (f64, f64, f64, f64) {
    if v.is_empty() {
        return (0.0, 0.0, 0.0, 0.0);
    }
    #[allow(clippy::cast_precision_loss)]
    let xs: Vec<f64> = v.iter().map(|x| *x as f64).collect();
    #[allow(clippy::cast_precision_loss)]
    let n = xs.len() as f64;
    let mean = xs.iter().sum::<f64>() / n;
    let var = xs.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / n;
    let min = xs.iter().copied().fold(f64::INFINITY, f64::min);
    let max = xs.iter().copied().fold(0.0, f64::max);
    (mean, min, max, var.sqrt())
}

fn scalar_u(x: u64) -> Scalar {
    i64::try_from(x).map_or(Scalar::Float(0.0), Scalar::Int)
}

fn cost_map(c: &CostReport) -> BTreeMap<String, Scalar> {
    let mut m = BTreeMap::new();
    for (k, v) in [
        ("n_cells", c.n_cells),
        ("answer_cells", c.answer_cells),
        ("query_bytes", c.query_bytes),
        ("answer_bytes", c.answer_bytes),
        ("hint_bytes", c.hint_bytes),
        ("pir_public_bytes", c.pir_public_bytes),
        ("client_map_bytes", c.client_map_bytes),
        ("adapter_seed_bytes", c.adapter_seed_bytes),
        ("server_storage_bytes", c.server_storage_bytes),
    ] {
        m.insert(k.to_string(), scalar_u(v));
    }
    m.insert("expansion".into(), Scalar::Float(c.expansion));
    m.insert("work_multiple".into(), Scalar::Float(c.work_multiple));
    if let Some(r) = c.rho {
        m.insert("rho".into(), Scalar::Int(i64::from(r)));
    }
    if let Some(l) = c.lanes {
        m.insert("lanes".into(), Scalar::Int(i64::from(l)));
    }
    m
}

fn catalogue_hash(ctx: &Ctx) -> String {
    use sha2::{Digest, Sha256};
    let text = crate::docs::catalogue_markdown(&ctx.reg);
    let d = Sha256::digest(text.as_bytes());
    let mut s = String::from("sha256:");
    for b in &d {
        let _ = write!(s, "{b:02x}");
    }
    s
}

fn sidecar(
    ctx: &Ctx,
    r: &ResolvedRecipe,
    rep: &RunReport,
    pins: &str,
    insecure: bool,
) -> ResultSidecar {
    let p = r.pir.as_ref();
    let mut pir_map = BTreeMap::new();
    if let Some(p) = p {
        pir_map.insert("id".to_string(), Scalar::Str(p.kind.as_str().to_string()));
        pir_map.insert("kappa".to_string(), Scalar::Int(i64::from(p.kappa)));
        if let Some(n) = p.n {
            pir_map.insert("n".to_string(), Scalar::Int(i64::from(n)));
        }
        pir_map.insert("shape".to_string(), Scalar::Str(p.shape.to_string()));
    }
    let b = &rep.built;
    let mut bounds = BTreeMap::new();
    bounds.insert(
        "theorem".to_string(),
        Scalar::Str(rep.bounds.theorem.to_string()),
    );
    bounds.insert(
        "log2_delta".to_string(),
        Scalar::Float(rep.bounds.delta.total.log2()),
    );
    bounds.insert(
        "log2_xi".to_string(),
        Scalar::Float(rep.bounds.xi.total.log2()),
    );
    let drift: Vec<DriftEntry> = rep
        .plan
        .cost
        .drift(&rep.built)
        .into_iter()
        .map(|d| DriftEntry {
            column: d.column.to_string(),
            planned: d.planned,
            built: d.built,
            drift: d.rel,
        })
        .collect();
    let (mean, min, max, sd) = stats(&rep.answer_ns);
    // Nanosecond counts of a run are far below 2^53.
    #[allow(clippy::cast_precision_loss)]
    let measurement_s = rep.answer_ns.iter().sum::<u64>() as f64 / 1e9;
    ResultSidecar {
        schema: RESULT_SCHEMA.to_string(),
        kind: ResultKind::Run,
        recipe: RecipeRef {
            id: r.base_id().to_string(),
            variant: r.variant.to_string(),
            hash: r.hash().to_string(),
            table: r.tables.join("+"),
        },
        provenance: provenance::from_env(catalogue_hash(ctx)),
        execution: Execution {
            path: rep.path.to_string(),
            profile: r.profile.as_str().to_string(),
            contract: false,
            non_contract_reason: Some(
                "keyword-pir run is indicative: only the bench crate produces contract rows (D37)"
                    .to_string(),
            ),
            threads: 1,
            simd: "none".to_string(),
            insecure,
        },
        resolved: ResolvedInfo {
            construction: r
                .construction
                .map_or(String::new(), |c| c.as_str().to_string()),
            pir: pir_map,
            adapter: r.canonical_expr().unwrap_or_default(),
            store: StoreRef {
                m: r.store.m,
                value_bytes: r.store.value_bytes.unwrap_or(0),
            },
            seed: r.seed_source.clone(),
            delta_target: match r.checks.delta_target {
                DeltaTarget::Log2(d) => Some(d),
                DeltaTarget::None => None,
            },
        },
        shape: ShapeInfo {
            n_cells: Some(b.n_cells),
            expansion: Some(b.expansion),
            rho: b.rho.map(u64::from),
            lanes: b.lanes.map(u64::from),
            omega: b.lanes.map(|l| u64::from(l) * u64::from(b.w)),
            w: Some(u64::from(b.w)),
            kappa: Some(b.kappa),
        },
        bounds,
        cost: CostInfo {
            planned: cost_map(&rep.plan.cost),
            built: cost_map(&rep.built),
            drift,
        },
        timing: Some(Timing {
            phase: "answer".to_string(),
            samples: u32::try_from(rep.answer_ns.len()).unwrap_or(u32::MAX),
            warmup_s: 0.0,
            measurement_s,
            mean_ns: mean,
            min_ns: min,
            max_ns: max,
            stddev_ns: sd,
        }),
        checks: ChecksInfo {
            present_ok: rep.present.0,
            absent_bot: rep.absent.0,
            pins: pins.split(' ').next().unwrap_or("n/a").to_string(),
        },
    }
}

/// `run`.
///
/// # Errors
/// A [`Failure`] with its exit code: usage (4) for a bad argument, incompatible (2) for a refused combination, internal (1) otherwise. Exit 3 (a failed check) is returned as an `Output`, not an error.
pub fn run(ctx: &Ctx, a: &RunArgs) -> CmdResult {
    if a.keys == 0 {
        return Err(Failure::usage("--keys must be at least 1"));
    }
    if a.keys > MAX_RUN_KEYS {
        return Err(Failure::usage(format!(
            "--keys {} is above the cap of 2^20 = {MAX_RUN_KEYS}",
            a.keys
        )));
    }
    let r = prepare(ctx, &a.variant, a.m, None, a.allow_insecure)?;
    let store = synthetic_store(&r)?;
    let job = Job::Run {
        recipe: &r,
        store: &store,
        keys: a.keys,
    };
    let done = match execute_job(&ctx.reg, &r, &job) {
        Ok(d) => d,
        Err(f) if f.code == exit::INCOMPATIBLE && r.expect_failure.is_some() => {
            let want = r.expect_failure.clone().unwrap_or_default();
            if f.message.contains(&want) {
                return Ok(Output::ok(format!(
                    "{}  path = documented refusal\nrefused  {}\nexpected {want}: the recipe documents this failure\n",
                    r.variant, f.message
                )));
            }
            return Err(Failure {
                code: exit::CHECK,
                message: format!("expected {want}, got: {}", f.message),
            });
        }
        Err(f) => return Err(f),
    };
    if let Some(want) = &r.expect_failure {
        // A documented why-not that builds is no longer one: the recipe or the code changed.
        return Err(Failure {
            code: exit::CHECK,
            message: format!("expected {want}, but the build succeeded"),
        });
    }
    let Done::Run(rep) = done else {
        return Err(Failure::internal("run produced a trace"));
    };
    let (pins, pins_ok) = pin_status(ctx, &r, &rep.built);
    let insecure = is_insecure(&r);
    let mut s = String::new();
    let _ = writeln!(
        s,
        "{}  path = {}  contract = false{}",
        r.variant,
        rep.path,
        if insecure { "  INSECURE" } else { "" }
    );
    let _ = writeln!(s, "name     {}", rep.name);
    let phases: Vec<String> = rep
        .phases
        .iter()
        .map(|(n, ns)| format!("{n} {}", secs(*ns)))
        .collect();
    let _ = writeln!(
        s,
        "build    {}   total {}   (setup phases; indicative, contract=false)",
        phases.join("  "),
        secs(rep.setup_ns)
    );
    let _ = writeln!(
        s,
        "checks   present {}/{} decode, absent {}/{} bot, pins {pins}",
        rep.present.0, rep.present.1, rep.absent.0, rep.absent.1
    );
    let b = &rep.bounds;
    let target = match r.checks.delta_target {
        DeltaTarget::None => "none".to_string(),
        DeltaTarget::Log2(d) => {
            let met = b.delta.total.log2() <= f64::from(d);
            format!("{d}: {}", if met { "met" } else { "MISSED" })
        }
    };
    let delta_missed = matches!(r.checks.delta_target, DeltaTarget::Log2(d) if b.delta.total.log2() > f64::from(d));
    let _ = writeln!(
        s,
        "bounds   {}: delta <= 2^{:.2}  xi <= 2^{:.2}  (delta_target {target})",
        b.theorem,
        b.delta.total.log2(),
        b.xi.total.log2()
    );
    let wire_ok = rep.wire.0 == rep.built.query_bytes && rep.wire.1 == rep.built.answer_bytes;
    let _ = writeln!(
        s,
        "wire     query {} B, answer {} B, public {} B (payload bytes; equal to the cost columns: {wire_ok})",
        rep.wire.0, rep.wire.1, rep.wire.2
    );
    let _ = writeln!(
        s,
        "drift    e: planned {:.4} vs built {:.4}   rho: planned {} vs built {}   cells: planned {} vs built {}",
        rep.plan.cost.expansion,
        rep.built.expansion,
        rep.plan
            .cost
            .rho
            .map_or("-".to_string(), |v| group(u64::from(v))),
        rep.built
            .rho
            .map_or("-".to_string(), |v| group(u64::from(v))),
        group(rep.plan.cost.n_cells),
        group(rep.built.n_cells)
    );
    let _ = writeln!(
        s,
        "rng      fixed seed (reproducible check; a client's query randomness must be fresh and secret)"
    );
    let _ = writeln!(
        s,
        "timing   query {:.3} ms, answer {:.3} ms, recover {:.3} ms (means over {} lookups; indicative)",
        mean_ms(&rep.query_ns),
        mean_ms(&rep.answer_ns),
        mean_ms(&rep.recover_ns),
        rep.answer_ns.len()
    );
    if let Some(out) = &a.out {
        let doc = sidecar(ctx, &r, &rep, &pins, insecure);
        let text =
            serde_json::to_string_pretty(&doc).map_err(|e| Failure::internal(e.to_string()))?;
        let replaced = out.exists();
        std::fs::write(out, format!("{text}\n"))
            .map_err(|e| Failure::internal(format!("{}: {e}", out.display())))?;
        let _ = writeln!(
            s,
            "wrote    {} (schema {RESULT_SCHEMA}, path={}, contract=false{})",
            out.display(),
            rep.path,
            if replaced {
                ", replaced an existing file"
            } else {
                ""
            }
        );
    }
    let failed = failed_checks(rep.present, rep.absent, wire_ok, pins_ok, delta_missed);
    // The failure summary goes to stderr, as the one of `docs --check` does; the report stays on stdout.
    let err = if failed.is_empty() {
        String::new()
    } else {
        format!("FAILED   {} (exit 3)\n", failed.join(", "))
    };
    Ok(Output {
        text: s,
        err,
        code: if failed.is_empty() {
            exit::OK
        } else {
            exit::CHECK
        },
    })
}

// ---------------------------------------------------------------------------------------------------------
// trace
// ---------------------------------------------------------------------------------------------------------

fn trace_scheme<S: Scheme>(
    s: &S,
    r: &ResolvedRecipe,
    store: &SyntheticKv,
    key: &[u8],
    server: bool,
) -> Result<TraceTree, Failure> {
    let mut ctx = BuildCtx::new(r.seed.clone());
    let mut rng = ChaCha20Rng::seed_from_u64(TRACE_RNG_SEED);
    let b = s.setup(store, &mut ctx, &mut rng)?;
    let mut tree = s.describe(&b.pp, server.then_some(&b.db), key)?;
    let c = s.cost(&b.pp)?;
    tree = tree
        .field("n_cells", c.n_cells)
        .field("expansion", format!("{:.4}", c.expansion));
    Ok(tree)
}

/// The adapter alone, built with the recipe's seed: where the key's probes land, and what the client decodes.
fn adapter_tree(
    reg: &Registry,
    r: &ResolvedRecipe,
    store: &SyntheticKv,
    key: &[u8],
    server: bool,
) -> Result<TraceTree, Failure> {
    let expr = to_registry_expr(
        r.adapter
            .as_ref()
            .ok_or_else(|| Failure::usage("a sweep has no adapter"))?,
    )?;
    let value = assemble_adapter(reg, &expr).map_err(|e| Failure::incompatible(e.to_string()))?;
    let p = r
        .pir
        .as_ref()
        .ok_or_else(|| Failure::usage("a sweep has no PIR"))?;
    let space = PlainSpace::pow2(p.kappa)?;
    let vb = r.store.value_bytes.unwrap_or(0);
    let ctx = BuildCtx::new(r.seed.clone());
    match value {
        AdapterValue::Probe(a) => {
            use keyword_pir_core::Adapter;
            let codec = PayloadCodec::new(a.fingerprint_bits(), vb, space)?;
            let mut child = ctx.child(keyword_pir_core::seed::labels::ADAPTER);
            let enc = a.erased().encode(store, &codec, &mut child)?;
            let geo = a.erased().geometry(&enc.public)?;
            let mut probes = Vec::new();
            a.erased().locate(&enc.public, key, &mut probes)?;
            let mut t = TraceTree::new("adapter (alone, the recipe's seed)")
                .field("name", a.erased().name())
                .field("probes", probes.len())
                .field("parts", geo.part_lens.len())
                .field("cell_width_elements", geo.cell_width)
                .field("capabilities", a.caps().names().join(","));
            let mut coeffs = vec![0u16; probes.len()];
            let sums = a
                .caps()
                .contains(keyword_pir_erased::AdapterCaps::SUM_DECODE)
                && a.erased()
                    .coefficients(&enc.public, key, &mut coeffs)
                    .is_ok();
            for (j, pr) in probes.iter().enumerate() {
                let len = geo.part_lens.get(pr.part as usize).copied().unwrap_or(0);
                let mut c = TraceTree::new(format!("probe {j}"))
                    .field("part", pr.part)
                    .field("position", pr.pos)
                    .field("part_cells", len);
                if sums {
                    c = c.field("decode_coefficient", coeffs[j]);
                }
                t = t.child(c);
            }
            if server {
                t = t.field("server_cells", geo.part_lens.iter().sum::<u64>());
            }
            Ok(t)
        }
        AdapterValue::Linear(l) => {
            use keyword_pir_core::LinearAdapter;
            let codec = PayloadCodec::new(l.fingerprint_bits(), vb, space)?;
            let mut child = ctx.child(keyword_pir_core::seed::labels::ADAPTER);
            let enc = l.erased().encode(store, &codec, &mut child)?;
            let g = l.erased().geometry(&enc.public)?;
            let q = l.erased().locate(&enc.public, key)?;
            let support = match &q {
                keyword_pir_core::QueryVector::Unit(row) => format!("unit vector at row {row}"),
                keyword_pir_core::QueryVector::Sparse(v) => format!("sparse, {} rows", v.len()),
                keyword_pir_core::QueryVector::Dense(v) => {
                    format!("dense, {} coefficients", v.len())
                }
                _ => "unknown".to_string(),
            };
            let mut t = TraceTree::new("adapter (alone, the recipe's seed)")
                .field("name", l.erased().name())
                .field("rows", g.rows)
                .field("lanes", g.lanes)
                .field("cell_width_elements", g.cell_width)
                .field("query_vector", support);
            if let keyword_pir_core::QueryVector::Unit(row) = q {
                t = t.child(TraceTree::new("query support").field("row", row));
            }
            if server {
                t = t.field(
                    "server_matrix_elements",
                    u64::from(g.rows) * u64::from(g.lanes) * u64::from(g.cell_width),
                );
            }
            Ok(t)
        }
        AdapterValue::Lane(..) => Err(Failure::usage("a bare lane structure is not a composition")),
    }
}

fn tree_json(t: &TraceTree) -> Value {
    let mut fields = Map::new();
    for (k, v) in &t.fields {
        fields.insert(k.clone(), Value::String(v.clone()));
    }
    json!({
        "node": t.node,
        "fields": fields,
        "children": t.children.iter().map(tree_json).collect::<Vec<_>>(),
    })
}

fn tree_ascii(t: &TraceTree, depth: usize, out: &mut String) {
    let pad = "  ".repeat(depth);
    let _ = writeln!(out, "{pad}{}", t.node);
    for (k, v) in &t.fields {
        let _ = writeln!(out, "{pad}  {k}: {v}");
    }
    for c in &t.children {
        tree_ascii(c, depth + 1, out);
    }
}

/// `trace`.
///
/// # Errors
/// A [`Failure`] with its exit code: usage (4) for a bad argument, incompatible (2) for a refused combination, internal (1) otherwise.
pub fn trace(ctx: &Ctx, a: &TraceArgs) -> CmdResult {
    let key = parse_key(&a.key)?;
    let r = prepare(
        ctx,
        &a.variant,
        a.m,
        Some(TRACE_DEFAULT_M),
        a.allow_insecure,
    )?;
    let store = synthetic_store(&r)?;
    let job = Job::Trace {
        recipe: &r,
        store: &store,
        key: &key,
        server: a.server,
    };
    let Done::Trace(mut tree) = execute_job(&ctx.reg, &r, &job)? else {
        return Err(Failure::internal("trace produced a run"));
    };
    let adapter = adapter_tree(&ctx.reg, &r, &store, &key, a.server)?;
    tree.children.push(adapter);
    let present = store_has(&store, &key);
    tree.fields
        .push(("key_in_store".to_string(), present.to_string()));
    let text = match a.format {
        TraceFormat::Json => format!(
            "{}\n",
            serde_json::to_string_pretty(&tree_json(&tree)).unwrap_or_default()
        ),
        TraceFormat::Ascii => {
            let mut s = String::new();
            tree_ascii(&tree, 0, &mut s);
            s
        }
    };
    Ok(Output::ok(text))
}

fn store_has(store: &SyntheticKv, key: &[u8]) -> bool {
    store.index_of(key).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;
    use keyword_pir_core::CostOrigin;
    use keyword_pir_recipe::PinValue;

    fn built() -> CostReport {
        CostReport {
            schema: 1,
            construction: ConstructionKind::Linear,
            pir: "simple".into(),
            adapter: "pla".into(),
            origin: CostOrigin::Built,
            m: 1_000_000,
            value_bytes: 256,
            kappa: 9,
            w: 235,
            instances: 1,
            queries: 1,
            answers: 1,
            n_cells: 1_180_000,
            expansion: 1.18,
            rho: Some(1000),
            lanes: Some(7),
            answer_cells: 1,
            work_multiple: 1.0,
            server_extra_ops: 0,
            padding_cells: 0,
            query_bytes: 8,
            answer_bytes: 16,
            hint_bytes: 0,
            pir_public_bytes: 0,
            client_key_bytes: 0,
            adapter_seed_bytes: 0,
            client_map_bytes: 311_280,
            server_storage_bytes: 0,
        }
    }

    fn pins() -> PinTable {
        PinFacts::from_cost(&built()).to_table()
    }

    #[test]
    fn matching_pins_are_ok_and_missing_pins_are_unpinned() {
        assert_eq!(
            judge_pins(Some(&pins()), &built()),
            ("ok".to_string(), true)
        );
        assert_eq!(judge_pins(None, &built()), ("unpinned".to_string(), true));
        assert_eq!(
            judge_pins(Some(&PinTable::new()), &built()),
            ("unpinned".to_string(), true)
        );
    }

    #[test]
    fn a_difference_in_any_pin_key_alone_is_drift() {
        // the bench's five keys: each differing alone, including the two the CLI used to skip
        for (key, value) in [
            ("map_bytes", PinValue::Int(311_281)),
            ("expansion", PinValue::Float(1.19)),
            ("n_cells", PinValue::Int(1)),
            ("rho", PinValue::Int(1)),
            ("lanes", PinValue::Int(1)),
        ] {
            let mut t = pins();
            t.insert(key.into(), value);
            let (text, ok) = judge_pins(Some(&t), &built());
            assert!(!ok && text.starts_with("drift"), "{key}: {text}");
            assert!(text.contains(key), "{key}: {text}");
        }
    }

    #[test]
    fn a_pin_that_is_not_a_number_of_the_right_type_is_drift() {
        let mut t = PinTable::new();
        t.insert("expansion".into(), PinValue::Str("1.18".into()));
        assert!(!judge_pins(Some(&t), &built()).1);
        let mut t = PinTable::new();
        t.insert("n_cells".into(), PinValue::Float(1_180_000.0));
        assert!(!judge_pins(Some(&t), &built()).1);
    }

    /// The verdict of a paper-scale recipe, without building one: what `run` prints as `pins ..` and turns into
    /// exit 3 through `failed_checks`.
    #[test]
    fn a_paper_scale_run_compares_its_pins_and_a_dev_scale_run_does_not() {
        let text = |m: &str, pin: &str| {
            format!(
                r#"schema = "keyword-pir/recipe/v1"
[recipe]
id = "pinned"
title = "t"
construction = "linear"
tables = []
paper = "test"
tags = ["dev"]
[pir]
id = "simple"
kappa = 9
[adapter]
expr = "anylane(ribbon{{beta=128,f=64}})"
[store]
m = {m}
workload = "synthetic"
[variants]
value_bytes = [32]
[seeds]
master = "label:keyword-pir/pinned"
[profile]
name = "reference"
[checks]
present = 4
absent = 4
delta_target = "none"
[expect."32"]
n_cells = {pin}
"#
            )
        };
        let ctx_of = |m: &str, pin: u64| {
            let r = keyword_pir_recipe::Recipe::parse_named("pinned", &text(m, &pin.to_string()))
                .unwrap();
            let resolved = r.resolve_default().unwrap();
            let mut reg = keyword_pir_catalogue::builtin();
            keyword_pir_catalogue::register_recipes(&mut reg, std::slice::from_ref(&r)).unwrap();
            (
                Ctx {
                    reg,
                    recipes: vec![r],
                },
                resolved,
            )
        };
        let cells = built().n_cells;
        // paper scale: the pin matches, or it drifts
        let (ctx, r) = ctx_of("1_000_000", cells);
        assert!(r.is_paper_scale());
        let (verdict, ok) = pin_status(&ctx, &r, &built());
        assert_eq!((verdict.as_str(), ok), ("ok", true));
        let (ctx, r) = ctx_of("1_000_000", cells + 1);
        let (verdict, ok) = pin_status(&ctx, &r, &built());
        assert!(
            !ok && verdict.starts_with("drift") && verdict.contains("n_cells"),
            "{verdict}"
        );
        assert_eq!(failed_checks((4, 4), (4, 4), true, ok, false), ["pins"]);
        // off paper scale the pins do not apply, whatever they say
        let (ctx, r) = ctx_of("1000", cells + 1);
        let (verdict, ok) = pin_status(&ctx, &r, &built());
        assert!(ok && verdict.starts_with("n/a"), "{verdict}");
    }

    #[test]
    fn a_wire_size_that_differs_from_the_cost_columns_fails_the_run() {
        assert!(failed_checks((4, 4), (4, 4), true, true, false).is_empty());
        let f = failed_checks((4, 4), (4, 4), false, true, false);
        assert_eq!(f, ["wire bytes differ from the cost columns"]);
        let f = failed_checks((3, 4), (4, 4), true, false, true);
        assert_eq!(f, ["present keys", "pins", "delta target"]);
    }
}

//! The report of one run, the job and its checks, and the visitor of the typed dispatcher.

use super::scheme::*;
use super::trace::*;
use crate::Failure;
use keyword_pir_catalogue::assemble_recipe;
use keyword_pir_core::num::{sat_u32, u64_of};
use keyword_pir_core::rand_core::SeedableRng;
use keyword_pir_core::{Bounds, BuildCtx, CostReport, KeywordPlan, Stopwatch, StoreShape, Wire};
use keyword_pir_erased::TraceTree;
use keyword_pir_recipe::ResolvedRecipe;
use keyword_pir_registry::Registry;
use keyword_pir_zoo::{
    ArmInfo, BenchKeyword, KeywordVisitor, SyntheticKv, absent_key_bytes, dispatch, key_bytes,
};
use rand_chacha::ChaCha20Rng;
use std::collections::BTreeMap;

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
pub(super) const RUN_RNG_SEED: u64 = 0x6b65_7977_6f72_6421;

/// The seed of the generator `trace` gives to Setup (it makes no query).
pub(super) const TRACE_RNG_SEED: u64 = 0x7472_6163_6521;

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
pub(super) fn execute_job(
    reg: &Registry,
    r: &ResolvedRecipe,
    job: &Job<'_>,
) -> Result<Done, Failure> {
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

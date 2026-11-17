// PORTED-FROM: LanePIR crates/lanepir-bench/src/instance.rs @ 13b6a5a4cc3f17970893baf998638be9bd0509ad (Apache-2.0)
// Changed: the build-a-pool-and-self-check flow of `instance::build` is now a `KeywordVisitor` over any typed arm of the zoo (the timed call is the typed `K::answer`); the pool is 64 keyword queries, the self-check is 16 present (evenly spaced) and 16 absent keys, `LanePirServer` and the lane representatives are gone; sizes are asserted against the built cost report (D51); Sigma_hom times `d` partial answers plus the aggregation and records the aggregation alone with `measure_pooled`; added the setup, probe and params visitors.

//! The visitors that drive a typed arm: `answer` (pool, self-check, size assertion, Criterion contract), `setup`
//! (wall-clock trials with phases), `probe` (the adapter alone, for pins) and `params` (plans only).
//!
//! Each visitor does its whole job inside `visit`, where the scheme's type is known, and returns plain data
//! (a row, a measurement) that the caller writes to a sink.

use std::hint::black_box;
use std::time::Instant;

use keyword_pir_core::rand_core::SeedableRng;
use keyword_pir_core::{BuildCtx, KvSource, StoreShape, Wire};
use keyword_pir_recipe::{PinTable, Profile, ResolvedRecipe};
use keyword_pir_zoo::{ArmInfo, BenchKeyword, KeywordVisitor, ShapeProbe};
use rand_chacha::ChaCha20Rng;
use sha2::{Digest, Sha256};

use crate::analytic::memory_estimate;
use crate::csv::{Kind, RowBuilder, RowSource};
use crate::env::{BuildInfo, RunMeta, SetupMode};
use crate::error::BenchError;
use crate::guard::{self, ThreadVerdict};
use crate::measure::{self, ContractKnobs, Measured};
use crate::phases;
use crate::pins::PinFacts;
use crate::rows::{self, RunFlags};
use crate::workload::{MaterializedKv, SyntheticKv, absent_key_bytes, key_bytes};
use keyword_pir_recipe::result::Bench;

/// The pool of the Answer bench: 64 pre-built keyword queries, cycled (`docs/bench.md`).
pub const POOL_SIZE: usize = 64;
/// Present keys of the self-check (D40).
pub const SELFCHECK_PRESENT: usize = 16;
/// Absent keys of the self-check (D40).
pub const SELFCHECK_ABSENT: usize = 16;
/// How far a pinned `rho` or `lanes` may sit from the plan's model and still count as consistent with it
/// (relative, 5 percent): the model fits the shape, the pin records what was built.
const PIN_MODEL_TOLERANCE: f64 = 0.05;
/// How many present and how many absent keys a self-check runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SelfCheckKeys {
    /// Present keys (at least 1 for a check that decodes something).
    pub present: usize,
    /// Absent keys.
    pub absent: usize,
}

impl SelfCheckKeys {
    /// The constants of D40, used by every paper run.
    pub const PAPER: Self = Self {
        present: SELFCHECK_PRESENT,
        absent: SELFCHECK_ABSENT,
    };
    /// The check after a Setup trial: small, because it repeats for every trial that asks for one.
    pub const SETUP: Self = Self {
        present: 4,
        absent: 4,
    };
}

/// When a Setup run verifies the instance end to end (`--selfcheck`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SelfCheckMode {
    /// After the last trial only.
    Last,
    /// After every trial.
    Every,
    /// Never.
    Never,
}

impl SelfCheckMode {
    /// The mode of a `--selfcheck` value; an unknown word is `last`, the default (clap restricts the values).
    #[must_use]
    pub fn from_arg(s: &str) -> Self {
        match s {
            "every" => Self::Every,
            "none" => Self::Never,
            _ => Self::Last,
        }
    }

    /// The text the `selfcheck` column and the flag carry.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Last => "last",
            Self::Every => "every",
            Self::Never => "none",
        }
    }

    /// True when `trial` (1-based) of `trials` is verified.
    #[must_use]
    pub fn checks(self, trial: u32, trials: u32) -> bool {
        match self {
            Self::Last => trial == trials,
            Self::Every => true,
            Self::Never => false,
        }
    }
}

/// Warm-up and sample count of the aggregation measurement (`measure_pooled`).
const AGG_WARMUP: u32 = 10;
const AGG_REPS: u32 = 100;

/// `sha256:<hex>` of `bytes` (D83).
#[must_use]
pub fn sha256_hex(bytes: &[u8]) -> String {
    hex(&Sha256::digest(bytes))
}

/// `sha256:<hex>` of a raw digest.
#[must_use]
pub fn hex(digest: &[u8]) -> String {
    let mut s = String::with_capacity(7 + 2 * digest.len());
    s.push_str("sha256:");
    for b in digest {
        s.push_str(&format!("{b:02x}"));
    }
    s
}

/// The seed label of the harness RNG (the untimed preamble and the pool); the parity check uses it too.
pub const RNG_LABEL: &str = "bench/rng";

/// The RNG of the untimed preamble and of the pool: derived from the recipe's seed, which is public. A client's
/// query randomness must be fresh and secret (`SECURITY.md`; the paper's coins), and this one is neither: it is a
/// reproducibility choice of a measurement harness, so that two runs build the same queries and the digests and
/// pins can be compared. It is never a client RNG, and nothing here is a privacy claim (F-SEC-03).
fn rng_of(r: &ResolvedRecipe) -> ChaCha20Rng {
    ChaCha20Rng::from_seed(*r.seed.derive(RNG_LABEL).as_bytes())
}

fn store_of(r: &ResolvedRecipe) -> Result<(StoreShape, SyntheticKv), BenchError> {
    let vb = r.store.value_bytes.ok_or_else(|| BenchError::InvalidArgs {
        what: "a sweep has no store".into(),
    })?;
    let m = usize::try_from(r.store.m).map_err(|_| BenchError::InvalidArgs {
        what: "m does not fit usize".into(),
    })?;
    Ok((
        StoreShape {
            m: r.store.m,
            value_bytes: vb,
        },
        SyntheticKv::new(&r.seed, m, vb as usize),
    ))
}

/// Index of the `t`-th of `n` evenly spaced present keys of a store of `m` pairs.
fn spaced(t: usize, n: usize, m: usize) -> usize {
    (t.saturating_mul((m / n.max(1)).max(1))).min(m.saturating_sub(1))
}

/// What a self-check runs against: the scheme, the public, the server's database, the store the values come from
/// and the cost report the message sizes are checked against.
struct SelfCheckTarget<'a, K: BenchKeyword> {
    k: &'a K,
    pp: &'a K::Public,
    db: &'a K::ServerDb,
    kv: &'a SyntheticKv,
    built: &'a keyword_pir_core::CostReport,
}

/// Query, answer and recover `n_present` present and `n_absent` absent keys end to end, and check the payload
/// size of every query and of every answer, the absent ones too, against the built cost report (D51). Returns the
/// number of messages whose size was checked (`2 * (n_present + n_absent)`).
///
/// # Errors
/// [`BenchError::InvalidArgs`] for `n_present = 0` (nothing would be decoded or sized);
/// [`BenchError::SelfCheckFailed`] for a wrong value; [`BenchError::SizeMismatch`] for a message whose size is
/// not the planned one.
fn self_check<K: BenchKeyword>(
    target: &SelfCheckTarget<'_, K>,
    cpriv: &mut K::ClientPriv,
    rng: &mut ChaCha20Rng,
    keys: SelfCheckKeys,
) -> Result<usize, BenchError> {
    let SelfCheckTarget {
        k,
        pp,
        db,
        kv,
        built,
    } = *target;
    let SelfCheckKeys {
        present: n_present,
        absent: n_absent,
    } = keys;
    if n_present == 0 {
        return Err(BenchError::InvalidArgs {
            what: "the self-check needs at least one present key".into(),
        });
    }
    let m = kv.len();
    let fail = |what: String| BenchError::SelfCheckFailed { what };
    let mut sized = 0;
    for t in 0..n_present {
        let i = spaced(t, n_present, m);
        let (q, st) = k.query(pp, cpriv, &key_bytes(i as u64), rng)?;
        let a = k.answer(pp, db, &q)?;
        check_message_sizes(built, q.payload_len() as u64, a.payload_len() as u64)?;
        sized += 2;
        let got = k.recover(pp, cpriv, st, &a)?;
        let want = kv.value(i as u64);
        if got.as_deref() != Some(want.as_slice()) {
            return Err(fail(format!("present key {i}: wrong value or bottom")));
        }
    }
    for j in 0..n_absent {
        let (q, st) = k.query(pp, cpriv, &absent_key_bytes(m as u64, j as u64), rng)?;
        let a = k.answer(pp, db, &q)?;
        check_message_sizes(built, q.payload_len() as u64, a.payload_len() as u64)?;
        sized += 2;
        if k.recover(pp, cpriv, st, &a)?.is_some() {
            return Err(fail(format!("absent key {j}: decoded to a value")));
        }
    }
    Ok(sized)
}

fn size_mismatch(column: &str, planned: u64, measured: u64) -> BenchError {
    BenchError::SizeMismatch {
        column: column.to_string(),
        planned,
        measured,
    }
}

/// D51: the payload bytes of one query and of one answer equal the analytic columns of the built cost report.
fn check_message_sizes(
    c: &keyword_pir_core::CostReport,
    wire_query: u64,
    wire_answer: u64,
) -> Result<(), BenchError> {
    if c.query_bytes != wire_query {
        return Err(size_mismatch("query_bytes", c.query_bytes, wire_query));
    }
    if c.answer_bytes != wire_answer {
        return Err(size_mismatch("answer_bytes", c.answer_bytes, wire_answer));
    }
    Ok(())
}

/// D51: the payload bytes of the public parameters equal the analytic columns of the built cost report.
fn check_public_size(c: &keyword_pir_core::CostReport, wire_public: u64) -> Result<(), BenchError> {
    let public = c
        .hint_bytes
        .saturating_add(c.pir_public_bytes)
        .saturating_add(c.adapter_seed_bytes)
        .saturating_add(c.client_map_bytes);
    if public != wire_public {
        return Err(size_mismatch("public_bytes", public, wire_public));
    }
    Ok(())
}

/// What a run knows about its scale and pins, for [`run_reasons`].
#[derive(Clone, Copy, Debug)]
pub struct ScaleFacts {
    /// A scale flag (`--dev`, `--m`, `--value-bytes`) was given.
    pub dev: bool,
    /// The pins live in the recipe file (the recipe as written, at the paper scale).
    pub pins_in_recipe: bool,
    /// The built instance was checked against existing pins.
    pub pinned: bool,
    /// This binary was built as the contract says (no codegen `RUSTFLAGS`, no `CARGO_PROFILE_*`, opt-level 3).
    pub build_ok: bool,
    /// The index PIR's parameters carry a security claim (`PirInfo::security`).
    pub security_claim: bool,
}

impl ScaleFacts {
    /// The build and security facts of a run of `k`: this binary's [`BuildInfo`] and the PIR's metadata.
    #[must_use]
    pub fn of_build<K: BenchKeyword>(k: &K, dev: bool, pins_in_recipe: bool, pinned: bool) -> Self {
        let deviations = BuildInfo::current().deviations();
        if !deviations.is_empty() {
            eprintln!(
                "bench: this binary was not built as the contract says ({}); its rows are not contract rows \
                 (reason `build`)",
                deviations.join("; ")
            );
        }
        Self {
            dev,
            pins_in_recipe,
            pinned,
            build_ok: deviations.is_empty(),
            security_claim: k.pir_info().security.is_some(),
        }
    }
}

/// The reasons a run is not a contract run (the `non_contract` column), besides the Criterion knobs: the
/// caller's overrides, then `insecure` (a MockPir arm), `no-security-claim` (an LWE dimension or centering the
/// PIR makes no security claim for), `dev` (a scale flag, or a recipe that is not at the paper scale), `fast`
/// (the `fast` kernel profile), `build` (a binary not built as the contract says, F-BENA-27) and `unpinned` (a
/// recipe pinned in the recipe file that has no pins yet). `docs/design.md` and `REPRODUCIBILITY.md` say rows of a dev or fast run are not contract rows
/// (F-BENA-10); the paper's configurations (no scale flag, `m = 10^6`, the reference profile) get none of them.
#[must_use]
pub fn run_reasons(
    overrides: &[&'static str],
    insecure: bool,
    scale: &ScaleFacts,
    r: &ResolvedRecipe,
) -> Vec<&'static str> {
    let mut reasons = overrides.to_vec();
    if insecure {
        reasons.push("insecure");
    }
    if !insecure && !scale.security_claim {
        reasons.push("no-security-claim");
    }
    if scale.dev || !r.is_paper_scale() {
        reasons.push("dev");
    }
    if r.profile == Profile::Fast {
        reasons.push("fast");
    }
    if !scale.build_ok {
        reasons.push("build");
    }
    if scale.pins_in_recipe && !scale.pinned {
        reasons.push("unpinned");
    }
    reasons
}

// ---------------------------------------------------------------------------------------------------------
// answer
// ---------------------------------------------------------------------------------------------------------

/// Everything the answer visitor needs besides the recipe.
#[derive(Debug, Clone)]
pub struct AnswerSpec {
    /// Run-level provenance.
    pub meta: RunMeta,
    /// The `table` column.
    pub table: String,
    /// True for a rescaled run (`dev = 1`).
    pub dev: bool,
    /// Criterion tunables.
    pub knobs: ContractKnobs,
    /// Overrides the caller applied (`seed`, `selfcheck-keys`, `allow-unpinned`, ...), for `non_contract`.
    pub overrides: Vec<&'static str>,
    /// Present and absent keys of the self-check.
    pub selfcheck: SelfCheckKeys,
    /// Pins to verify after setup; `None` when the recipe is not pinned at this scale.
    pub pins: Option<PinTable>,
    /// True if the pins live in the recipe file (the recipe as written, at the paper scale): a missing pin then
    /// makes the run `unpinned`.
    pub pins_in_recipe: bool,
    /// Memory ceiling in GiB.
    pub max_mem_gb: f64,
    /// Threads of the untimed preamble (`setup_mode = parallel` when above 1).
    pub setup_threads: usize,
    /// Require exactly one thread right before the timed region (off in unit tests).
    pub require_single_thread: bool,
    /// Skip the Criterion run (a pipeline test of everything else).
    pub dry_run: bool,
}

/// The result of one answer run: the row, the proof for the sink, and the facts for the pin cache.
#[derive(Debug)]
pub struct AnswerOutcome {
    /// The finished row (all 77 columns).
    pub row: RowBuilder,
    /// The Criterion measurement and its contract proof (`None` for a dry run).
    pub measured: Option<Measured>,
    /// The pinned facts of the built instance.
    pub facts: PinFacts,
    /// A one-line summary for the console.
    pub summary: String,
    /// What the CPU-time watch of the timed region found (`unchecked` for a dry run).
    pub threads_check: ThreadVerdict,
    /// The Answer kernel's dispatch arm for an LWE PIR: `(rows per pass, answer width omega)`; `None` for
    /// another PIR. The CSV has no column for it (schema v1 is frozen), so it goes to `run.json`.
    pub kernel: Option<(u32, u64)>,
}

/// The register-blocking factor of the Answer kernel for the answer width `omega = answer_bytes / (4 *
/// answers)` of an LWE PIR (`keyword_pir_lwe::answer_rows_per_pass`, F-LWEB-08). The kernel is taken per
/// instance, and every instance of a reduction has the same width.
fn kernel_arm(arm: &ArmInfo, built: &keyword_pir_core::CostReport) -> Option<(u32, u64)> {
    use keyword_pir_recipe::PirKind;
    if !matches!(arm.pir, PirKind::Frodo | PirKind::Simple) {
        return None;
    }
    let omega = built.answer_bytes / (4 * u64::from(built.answers.max(1)));
    let width = usize::try_from(omega).ok()?;
    let rows = u32::try_from(keyword_pir_lwe::answer_rows_per_pass(width)).ok()?;
    Some((rows, omega))
}

/// The visitor of the `answer` bench.
#[derive(Debug)]
pub struct AnswerVisitor {
    /// The run's specification.
    pub spec: AnswerSpec,
}

impl KeywordVisitor for AnswerVisitor {
    type Out = Result<AnswerOutcome, BenchError>;

    fn visit<K: BenchKeyword>(self, k: K, arm: &ArmInfo, r: &ResolvedRecipe) -> Self::Out {
        let spec = self.spec;
        let (store, kv) = store_of(r)?;
        let m = kv.len();
        // Analytic phase: nothing is allocated yet.
        let plan = k.plan(&store)?;
        let est = memory_estimate(&plan.cost);
        guard::preflight_memory(est.peak_bytes, spec.max_mem_gb)?;

        // Untimed preamble (D13): setup with the parallel twins, then the pool and the self-check.
        let mut ctx = BuildCtx::new(r.seed.clone()).with_threads(spec.setup_threads);
        let mut rng = rng_of(r);
        let setup = k.setup(&kv as &dyn KvSource, &mut ctx, &mut rng)?;
        let (pp, mut cpriv, db) = (setup.public, setup.client, setup.server);
        let built = k.cost(&pp)?;
        let bounds = k.bounds(&pp)?;
        rows::check_delta_target(r, &bounds)?;
        let facts = PinFacts::from_cost(&built);
        let pinned = if let Some(p) = &spec.pins {
            let drift = facts.drift(p);
            if !drift.is_empty() {
                return Err(BenchError::PinDrift {
                    variant: r.variant.to_string(),
                    details: drift,
                });
            }
            true
        } else {
            false
        };

        let SelfCheckKeys {
            present: n_present,
            absent: n_absent,
        } = spec.selfcheck;
        self_check(
            &SelfCheckTarget {
                k: &k,
                pp: &pp,
                db: &db,
                kv: &kv,
                built: &built,
            },
            &mut cpriv,
            &mut rng,
            spec.selfcheck,
        )?;
        let public_bytes = pp.payload_len() as u64;
        check_public_size(&built, public_bytes)?;

        let mut pool = Vec::with_capacity(POOL_SIZE);
        for t in 0..POOL_SIZE {
            let i = spaced(t, POOL_SIZE, m);
            let (q, _state) = k.query(&pp, &mut cpriv, &key_bytes(i as u64), &mut rng)?;
            pool.push(q);
        }
        drop(cpriv);

        let reasons = run_reasons(
            &spec.overrides,
            arm.insecure,
            &ScaleFacts::of_build(&k, spec.dev, spec.pins_in_recipe, pinned),
            r,
        );

        if spec.require_single_thread {
            guard::assert_single_threaded()?;
        }
        let label = format!("answer/{}", r.variant);
        let mut first_err: Option<keyword_pir_core::Error> = None;
        let measured = if spec.dry_run {
            None
        } else {
            let mut idx = 0usize;
            let m = measure::criterion_contract_watched(
                &label,
                &spec.knobs,
                &reasons,
                spec.require_single_thread,
                || {
                    let q = black_box(&pool[idx]);
                    match k.answer(&pp, &db, q) {
                        Ok(a) => {
                            black_box(a);
                        }
                        Err(e) => {
                            first_err.get_or_insert(e);
                        }
                    }
                    idx = (idx + 1) % POOL_SIZE;
                },
            )?;
            if let Some(e) = first_err.take() {
                return Err(e.into());
            }
            Some(m)
        };

        // Sigma_hom: the aggregation alone, in microseconds, measured pooled (D70).
        let agg = match (&measured, k.agg_probe(&pp, &db, &pool[0])) {
            (Some(_), Some(mut probe)) => {
                let err: std::cell::RefCell<Option<keyword_pir_core::Error>> =
                    std::cell::RefCell::new(None);
                let note = |e: keyword_pir_core::Error| {
                    err.borrow_mut().get_or_insert(e);
                };
                let stats = measure::measure_pooled(
                    AGG_WARMUP,
                    AGG_REPS,
                    || match (probe.prepare)() {
                        Ok(v) => Some(v),
                        Err(e) => {
                            note(e);
                            None
                        }
                    },
                    |input| {
                        if let Some(v) = input {
                            if let Err(e) = (probe.run)(v) {
                                note(e);
                            }
                        }
                    },
                )?;
                if let Some(e) = err.into_inner() {
                    return Err(e.into());
                }
                Some(stats)
            }
            _ => None,
        };

        let (contract, non_contract): (bool, Vec<&'static str>) = match &measured {
            Some(m) => (m.contract(), m.non_contract().to_vec()),
            None => (false, {
                let mut v = reasons.clone();
                v.push("dry-run");
                v
            }),
        };
        let mut row = RowBuilder::new(Kind::Bench(Bench::Answer));
        let mode = if spec.setup_threads > 1 {
            SetupMode::Parallel
        } else {
            SetupMode::Reference
        };
        row.provenance(
            &spec.meta,
            &RowSource {
                recipe: r,
                arm,
                table: &spec.table,
                setup_mode: mode,
            },
        )?;
        rows::fill_config(
            &mut row,
            r,
            arm,
            &built,
            &RunFlags {
                dev: spec.dev,
                contract,
                non_contract: &non_contract,
            },
        )?;
        row.set("pool", POOL_SIZE)?;
        row.set("selfcheck_present", n_present)?;
        row.set("selfcheck_absent", n_absent)?;
        match &measured {
            Some(mm) => {
                for (column, text) in mm.columns() {
                    row.set(column, text)?;
                }
            }
            None => {
                row.set("sample_size", spec.knobs.sample_size)?;
                row.set("warmup_s", spec.knobs.warmup_secs)?;
                row.set("measurement_s", spec.knobs.measurement_secs)?;
                for c in [
                    "samples_total",
                    "answer_mean_ns",
                    "answer_min_ns",
                    "answer_max_ns",
                    "answer_stddev_ns",
                    "answer_median_ns",
                    "answer_meas_mean_ns",
                    "answer_meas_stddev_ns",
                ] {
                    row.blank(c)?;
                }
            }
        }
        match &agg {
            Some(a) => {
                row.set("agg_mean_ns", a.mean_ns)?;
                row.set("agg_min_ns", a.min_ns)?;
                row.set("agg_max_ns", a.max_ns)?;
                row.set("agg_stddev_ns", a.stddev_ns)?;
                row.set("agg_samples", a.reps)?;
            }
            None => {
                for c in [
                    "agg_mean_ns",
                    "agg_min_ns",
                    "agg_max_ns",
                    "agg_stddev_ns",
                    "agg_samples",
                ] {
                    row.blank(c)?;
                }
            }
        }
        rows::fill_cost(
            &mut row,
            r,
            &built,
            &bounds,
            public_bytes,
            if pinned { "pinned" } else { "fit" },
        )?;
        row.blank("db_digest")?;
        row.set("hint_digest", sha256_hex(&pp.to_bytes()))?;

        let mean = measured.as_ref().map_or_else(
            || "dry run".to_string(),
            |mm| format!("{} ms", crate::fmt::time_ms(mm.stats().all.mean_ns / 1e6)),
        );
        let summary = format!(
            "{}: {} (rho={:?} lanes={:?} cells={} e={:.4}), contract={}",
            r.variant, mean, built.rho, built.lanes, built.n_cells, built.expansion, contract
        );
        let threads_check = measured
            .as_ref()
            .map_or(ThreadVerdict::Unchecked, Measured::thread_check);
        Ok(AnswerOutcome {
            row,
            measured,
            facts,
            summary,
            threads_check,
            kernel: kernel_arm(arm, &built),
        })
    }
}

// ---------------------------------------------------------------------------------------------------------
// setup
// ---------------------------------------------------------------------------------------------------------

/// What the setup visitor needs besides the recipe.
#[derive(Debug, Clone)]
pub struct SetupSpec {
    /// Run-level provenance.
    pub meta: RunMeta,
    /// The `table` column.
    pub table: String,
    /// True for a rescaled run.
    pub dev: bool,
    /// Wall-clock trials (3 for the contract).
    pub trials: u32,
    /// Overrides the caller applied, for `non_contract`.
    pub overrides: Vec<&'static str>,
    /// Pins to verify; `None` when unpinned.
    pub pins: Option<PinTable>,
    /// True if the pins live in the recipe file (see [`AnswerSpec::pins_in_recipe`]).
    pub pins_in_recipe: bool,
    /// Memory ceiling in GiB.
    pub max_mem_gb: f64,
    /// Verify end to end after the last trial (`last`), after every trial (`every`) or never (`none`).
    pub selfcheck: SelfCheckMode,
    /// Compare the CPU time of each timed Setup with its wall time and mark a trial that used more than one
    /// thread can with the reason `threads` (off in unit tests, whose siblings share the process).
    pub check_threads: bool,
}

/// The result of one setup run: the rows, the pinned facts, and what the sidecar records about it.
#[derive(Debug)]
pub struct SetupOutcome {
    /// One row per trial.
    pub rows: Vec<RowBuilder>,
    /// The pinned facts of the built instance.
    pub facts: PinFacts,
    /// Per trial, the seconds of the phases that `setup.csv` has no column for (`PhaseSeconds::other`).
    pub other_s: Vec<f64>,
    /// The CPU-time verdict over the trials: `violated` if any trial was, `single` if every trial was compared,
    /// else `unchecked`.
    pub threads_check: ThreadVerdict,
}

/// `violated` if any verdict is, `single` if all are, else `unchecked`.
fn combine_verdicts(v: &[ThreadVerdict]) -> ThreadVerdict {
    if v.contains(&ThreadVerdict::Violated) {
        ThreadVerdict::Violated
    } else if !v.is_empty() && v.iter().all(|x| *x == ThreadVerdict::Single) {
        ThreadVerdict::Single
    } else {
        ThreadVerdict::Unchecked
    }
}

/// The visitor of the `setup` bench.
#[derive(Debug)]
pub struct SetupVisitor {
    /// The run's specification.
    pub spec: SetupSpec,
}

impl KeywordVisitor for SetupVisitor {
    type Out = Result<SetupOutcome, BenchError>;

    fn visit<K: BenchKeyword>(self, k: K, arm: &ArmInfo, r: &ResolvedRecipe) -> Self::Out {
        let spec = self.spec;
        let (store, kv) = store_of(r)?;
        let plan = k.plan(&store)?;
        // The timed trials set up on a materialised store: its bytes are live next to the Setup's own peak.
        let store_bytes = u64::from(store.value_bytes).saturating_mul(store.m);
        guard::preflight_memory(
            memory_estimate(&plan.cost)
                .peak_bytes
                .saturating_add(store_bytes),
            spec.max_mem_gb,
        )?;
        if spec.trials == 0 {
            return Err(BenchError::InvalidArgs {
                what: "setup needs at least one trial".into(),
            });
        }
        // The store the trials set up on has its values built here, untimed (see `MaterializedKv`): the bytes
        // are those of `kv`, so Setup, its digests and its pins are unchanged; only the generation of the
        // synthetic values is no longer inside the timed Setup.
        let t_mat = Instant::now();
        let mat = MaterializedKv::from_synthetic(&kv)?;
        println!(
            "setup: the synthetic store ({} MB) is materialised in {:.3} s, untimed",
            mat.value_total_bytes() / 1_000_000,
            t_mat.elapsed().as_secs_f64()
        );
        // Untimed, once: the digest of the relaxed database of one encode, a pure function of (config, store,
        // seed). It is the same string in every row of the run by construction; the determinism of the timed
        // trials is checked on `hint_digest`, which each trial computes from its own public parameters.
        let probe: ShapeProbe =
            k.probe_shape(&mat as &dyn KvSource, &mut BuildCtx::new(r.seed.clone()))?;
        let db_digest = hex(&probe.db_digest);

        let mut rows_out = Vec::new();
        let mut facts_out = None;
        let mut overrides = spec.overrides.clone();
        if spec.trials != 3 {
            overrides.push("trials");
        }
        let mut pinned = false;
        let base_facts = ScaleFacts::of_build(&k, spec.dev, spec.pins_in_recipe, false);
        let mut other_s = Vec::new();
        let mut verdicts = Vec::new();
        for trial in 1..=spec.trials {
            // Reference setup: one thread, no parallel twin (`docs/bench.md`).
            let mut ctx = BuildCtx::new(r.seed.clone()).with_threads(1);
            let mut rng = rng_of(r);
            let mut watch = guard::CpuWatch::new(spec.check_threads);
            let cpu0 = watch.before();
            let t0 = Instant::now();
            let s = k.setup(&mat as &dyn KvSource, &mut ctx, &mut rng)?;
            let wall = t0.elapsed();
            let total = wall.as_secs_f64();
            watch.after(cpu0, wall);
            verdicts.push(watch.verdict());
            // Untimed from here on.
            let built = k.cost(&s.public)?;
            let bounds = k.bounds(&s.public)?;
            let facts = PinFacts::from_cost(&built);
            if trial == 1 {
                if let Some(p) = &spec.pins {
                    let drift = facts.drift(p);
                    if !drift.is_empty() {
                        return Err(BenchError::PinDrift {
                            variant: r.variant.to_string(),
                            details: drift,
                        });
                    }
                    pinned = true;
                }
            }
            let ph = phases::summarize(&s.report);
            other_s.push(ph.other);
            let hint_digest = sha256_hex(&s.public.to_bytes());
            if trial == 1 {
                // D119 for setup rows too: no row of an instance that misses its target is written.
                rows::check_delta_target(r, &bounds)?;
            }
            let check_now = spec.selfcheck.checks(trial, spec.trials);
            let mut cpriv = s.client;
            if check_now {
                self_check(
                    &SelfCheckTarget {
                        k: &k,
                        pp: &s.public,
                        db: &s.server,
                        kv: &kv,
                        built: &built,
                    },
                    &mut cpriv,
                    &mut rng,
                    SelfCheckKeys::SETUP,
                )?;
            }
            let mut trial_overrides = overrides.clone();
            if watch.violated() {
                let (cpu, wall) = watch.totals();
                eprintln!(
                    "setup: trial {trial} of {}: {cpu:.2} s of CPU time in {wall:.2} s of wall time: a thread ran \
                     inside the timed Setup; the row is marked `threads` and is not a contract row",
                    r.variant
                );
                trial_overrides.push("threads");
            }
            let all_reasons = run_reasons(
                &trial_overrides,
                arm.insecure,
                &ScaleFacts {
                    pinned,
                    ..base_facts
                },
                r,
            );
            let contract = all_reasons.is_empty();
            let mut row = RowBuilder::new(Kind::Bench(Bench::Setup));
            row.provenance(
                &spec.meta,
                &RowSource {
                    recipe: r,
                    arm,
                    table: &spec.table,
                    setup_mode: SetupMode::Reference,
                },
            )?;
            rows::fill_config(
                &mut row,
                r,
                arm,
                &built,
                &RunFlags {
                    dev: spec.dev,
                    contract,
                    non_contract: &all_reasons,
                },
            )?;
            row.set("trial", trial)?;
            row.set("trials", spec.trials)?;
            row.set("fit_s", ph.fit)?;
            row.set("place_s", ph.place)?;
            row.set("solve_s", ph.solve)?;
            row.set("peel_s", ph.peel)?;
            row.set("hint_s", ph.hint)?;
            row.set("encode_s", ph.encode())?;
            row.set("total_s", total)?;
            row.set("db_digest", &db_digest)?;
            row.set("hint_digest", hint_digest)?;
            row.set("attempts", s.report.attempts)?;
            row.set("selfcheck", spec.selfcheck.as_str())?;
            rows_out.push(row);
            facts_out = Some(facts);
        }
        let facts = facts_out.ok_or_else(|| BenchError::Invariant {
            what: "setup ran no trial".into(),
        })?;
        Ok(SetupOutcome {
            rows: rows_out,
            facts,
            other_s,
            threads_check: combine_verdicts(&verdicts),
        })
    }
}

// ---------------------------------------------------------------------------------------------------------
// probe (pins) and params
// ---------------------------------------------------------------------------------------------------------

/// The visitor of `pins`: the adapter alone, no PIR.
#[derive(Debug)]
pub struct ProbeVisitor;

impl KeywordVisitor for ProbeVisitor {
    type Out = Result<ShapeProbe, BenchError>;

    fn visit<K: BenchKeyword>(self, k: K, _arm: &ArmInfo, r: &ResolvedRecipe) -> Self::Out {
        let (_, kv) = store_of(r)?;
        let mut ctx = BuildCtx::new(r.seed.clone());
        Ok(k.probe_shape(&kv as &dyn KvSource, &mut ctx)?)
    }
}

/// The visitor of `params`: plans only, nothing is allocated and no Setup runs.
#[derive(Debug)]
pub struct ParamsVisitor {
    /// Run-level provenance.
    pub meta: RunMeta,
    /// The `table` column.
    pub table: String,
    /// True for a rescaled run.
    pub dev: bool,
    /// Existing pins at this scale.
    pub pins: Option<PinTable>,
}

impl KeywordVisitor for ParamsVisitor {
    type Out = Result<(RowBuilder, String), BenchError>;

    fn visit<K: BenchKeyword>(self, k: K, arm: &ArmInfo, r: &ResolvedRecipe) -> Self::Out {
        let (store, _) = store_of(r)?;
        let plan = k.plan(&store)?;
        let c = &plan.cost;
        let mut row = RowBuilder::new(Kind::Bench(Bench::Params));
        row.provenance(
            &self.meta,
            &RowSource {
                recipe: r,
                arm,
                table: &self.table,
                setup_mode: SetupMode::None,
            },
        )?;
        // `contract = 1` on a params row means "analytic, exact".
        let reasons: Vec<&'static str> = if arm.insecure {
            vec!["insecure"]
        } else {
            Vec::new()
        };
        rows::fill_config(
            &mut row,
            r,
            arm,
            c,
            &RunFlags {
                dev: self.dev,
                contract: reasons.is_empty(),
                non_contract: &reasons,
            },
        )?;
        // The PIR's wire total: hint, PIR public part, adapter seed and map.
        let public = c
            .hint_bytes
            .saturating_add(c.pir_public_bytes)
            .saturating_add(c.adapter_seed_bytes)
            .saturating_add(c.client_map_bytes);
        rows::fill_cost(&mut row, r, c, &plan.bounds, public, "analytic")?;
        let bc = rows::bound_columns(&plan.bounds);
        let p = r.pir.as_ref().map(|p| {
            (
                1u64 << p.kappa,
                p.kind == keyword_pir_recipe::PirKind::Simple,
            )
        });
        row.set_opt("p", p.map(|x| x.0))?;
        row.set_opt(
            "sigma",
            p.filter(|x| x.1).map(|_| keyword_pir_lwe::Simple::SIGMA),
        )?;
        row.set("log2_fp_present", rows::fin(bc.log2_delta_r)?)?;
        row.set("log2_fp_absent", rows::fin(bc.log2_xi_r)?)?;
        row.blank("log2_delta_col")?;
        let pin_int = |k: &str| match self.pins.as_ref().and_then(|t| t.get(k)) {
            Some(keyword_pir_recipe::PinValue::Int(i)) => Some(*i),
            _ => None,
        };
        row.set_opt("pin_rho", pin_int("rho"))?;
        row.set_opt("pin_lanes", pin_int("lanes"))?;
        // The plan models the fitted shape; a pin within 5 percent of the model is consistent with it.
        let status = match &self.pins {
            None => "unpinned",
            Some(_) => {
                let near = |pinned: Option<i64>, model: Option<u32>| match (pinned, model) {
                    (Some(a), Some(b)) => {
                        let (a, b) = (a as f64, f64::from(b));
                        (a - b).abs() <= PIN_MODEL_TOLERANCE * a.abs().max(1.0)
                    }
                    _ => true,
                };
                if near(pin_int("rho"), c.rho) && near(pin_int("lanes"), c.lanes) {
                    "ok"
                } else {
                    "drift"
                }
            }
        };
        row.set("pin_status", status)?;
        let line = format!(
            "{:<24} N={} e={:.3} q={}B a={}B hint={}B work={:.2}",
            r.variant.to_string(),
            c.n_cells,
            c.expansion,
            c.query_bytes,
            c.answer_bytes,
            c.hint_bytes,
            c.work_multiple
        );
        Ok((row, line))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spaced_keys_cover_the_store_and_stay_in_range() {
        assert_eq!(spaced(0, 16, 1600), 0);
        assert_eq!(spaced(15, 16, 1600), 1500);
        assert_eq!(spaced(63, 64, 10), 9);
        assert_eq!(spaced(5, 16, 3), 2);
    }

    #[test]
    fn the_papers_configuration_has_no_scale_reason_and_every_other_has_one() {
        let c = crate::catalog::Catalog::load(None).unwrap();
        let paper = c.find("lanepir-s@256").unwrap().resolved;
        let pinned = ScaleFacts {
            dev: false,
            pins_in_recipe: true,
            pinned: true,
            build_ok: true,
            security_claim: true,
        };
        assert!(run_reasons(&[], false, &pinned, &paper).is_empty());
        // `--allow-unpinned` on a recipe without pins is the `unpinned` reason, after the caller's overrides.
        let unpinned = ScaleFacts {
            pinned: false,
            ..pinned
        };
        assert_eq!(
            run_reasons(&["allow-debug"], false, &unpinned, &paper),
            ["allow-debug", "unpinned"]
        );
        // A scale flag, a recipe not at the paper scale, the fast profile, MockPir.
        let dev = ScaleFacts {
            dev: true,
            pins_in_recipe: false,
            pinned: false,
            build_ok: true,
            security_claim: true,
        };
        assert_eq!(run_reasons(&[], false, &dev, &paper), ["dev"]);
        let dev_recipe = c.find("dev-s@32").unwrap().resolved;
        assert!(!dev_recipe.is_paper_scale());
        let cache = ScaleFacts {
            dev: false,
            pins_in_recipe: false,
            pinned: true,
            build_ok: true,
            security_claim: true,
        };
        assert_eq!(run_reasons(&[], false, &cache, &dev_recipe), ["dev"]);
        let mut fast = paper.clone();
        fast.profile = Profile::Fast;
        assert_eq!(run_reasons(&[], false, &pinned, &fast), ["fast"]);
        assert_eq!(
            run_reasons(&["seed"], true, &dev, &paper),
            ["seed", "insecure", "dev"]
        );
        // A build that is not the contract's, and an LWE dimension without a security claim (F-BENA-27,
        // F-PAPER-07): each is its own reason, and neither is added for a MockPir row (`insecure` says it).
        let off_build = ScaleFacts {
            build_ok: false,
            ..pinned
        };
        assert_eq!(run_reasons(&[], false, &off_build, &paper), ["build"]);
        let no_claim = ScaleFacts {
            security_claim: false,
            ..pinned
        };
        assert_eq!(
            run_reasons(&[], false, &no_claim, &paper),
            ["no-security-claim"]
        );
        assert_eq!(run_reasons(&[], true, &no_claim, &paper), ["insecure"]);
    }

    #[test]
    fn hex_digests_carry_the_prefix() {
        assert_eq!(
            sha256_hex(b""),
            "sha256:e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
    }

    #[test]
    fn size_mismatch_is_named_by_column() {
        use keyword_pir_core::{ConstructionKind, CostOrigin, PlanBasis};
        let c = keyword_pir_core::CostReport {
            schema: 1,
            construction: ConstructionKind::Linear,
            pir: "frodo".into(),
            adapter: "x".into(),
            origin: CostOrigin::Planned {
                shape_basis: PlanBasis::Model,
            },
            m: 1,
            value_bytes: 1,
            kappa: 9,
            w: 1,
            instances: 1,
            queries: 1,
            answers: 1,
            n_cells: 1,
            expansion: 1.0,
            rho: Some(1),
            lanes: Some(1),
            answer_cells: 1,
            work_multiple: 1.0,
            server_extra_ops: 0,
            padding_cells: 0,
            query_bytes: 8,
            answer_bytes: 16,
            hint_bytes: 100,
            pir_public_bytes: 52,
            client_key_bytes: 0,
            upload_bytes: 0,
            adapter_seed_bytes: 40,
            client_map_bytes: 0,
            server_storage_bytes: 0,
        };
        assert!(check_message_sizes(&c, 8, 16).is_ok());
        assert!(check_public_size(&c, 192).is_ok());
        let e = check_message_sizes(&c, 9, 16).unwrap_err();
        assert!(matches!(&e, BenchError::SizeMismatch { column, .. } if column == "query_bytes"));
        let e = check_message_sizes(&c, 8, 15).unwrap_err();
        assert!(matches!(&e, BenchError::SizeMismatch { column, .. } if column == "answer_bytes"));
        let e = check_public_size(&c, 191).unwrap_err();
        assert!(matches!(&e, BenchError::SizeMismatch { column, .. } if column == "public_bytes"));
    }

    /// Runs `self_check` on a real typed arm: once on the honest cost report, once on reports that are wrong in
    /// one message size each.
    struct SelfCheckProbe;

    impl KeywordVisitor for SelfCheckProbe {
        type Out = Result<(usize, [BenchError; 2], BenchError), BenchError>;

        fn visit<K: BenchKeyword>(self, k: K, _arm: &ArmInfo, r: &ResolvedRecipe) -> Self::Out {
            let (_, kv) = store_of(r)?;
            let mut rng = rng_of(r);
            let s = k.setup(
                &kv as &dyn KvSource,
                &mut BuildCtx::new(r.seed.clone()),
                &mut rng,
            )?;
            let built = k.cost(&s.public)?;
            let mut cpriv = s.client;
            let mut run = |present: usize, absent: usize, c: &keyword_pir_core::CostReport| {
                self_check(
                    &SelfCheckTarget {
                        k: &k,
                        pp: &s.public,
                        db: &s.server,
                        kv: &kv,
                        built: c,
                    },
                    &mut cpriv,
                    &mut rng,
                    SelfCheckKeys { present, absent },
                )
            };
            let sized = run(2, 3, &built)?;
            let (mut q, mut a) = (built.clone(), built.clone());
            q.query_bytes += 1;
            a.answer_bytes += 1;
            let bad = [run(1, 0, &q).unwrap_err(), run(1, 0, &a).unwrap_err()];
            let none = run(0, 2, &built).unwrap_err();
            Ok((sized, bad, none))
        }
    }

    #[test]
    fn the_self_check_sizes_every_message_and_needs_a_present_key() {
        let c = crate::catalog::Catalog::load(None).unwrap();
        let r = c.find("dev-s@32").unwrap().resolved;
        let (sized, bad, none) = keyword_pir_zoo::dispatch(&r, SelfCheckProbe)
            .expect("a typed arm")
            .expect("built")
            .expect("ran");
        assert_eq!(
            sized,
            2 * (2 + 3),
            "a query and an answer per key, absent keys included"
        );
        assert!(
            matches!(&bad[0], BenchError::SizeMismatch { column, .. } if column == "query_bytes")
        );
        assert!(
            matches!(&bad[1], BenchError::SizeMismatch { column, .. } if column == "answer_bytes")
        );
        assert!(matches!(none, BenchError::InvalidArgs { .. }));
    }
}

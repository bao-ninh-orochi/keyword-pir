// PORTED-FROM: LanePIR crates/lanepir-bench/src/measure.rs @ 13b6a5a4cc3f17970893baf998638be9bd0509ad (Apache-2.0)
// Changed: crate paths and error type; `criterion_contract` returns `Measured` (statistics, contract flag, reasons and a `ContractToken` that only this module can mint, D37); the contract-vs-measurement warning threshold is 2 percent (`docs/bench.md`); `measure_sequential` and the qps statistics are dropped; integer narrowing uses `try_from` and a new test module checks the D40 constants and the token.

//! The Criterion measurement contract ([`crate::measure::criterion_contract`],
//! [`crate::measure::ContractStats`]) shared with the RisePIR (IKPIR), KPIR-index and
//! ChalametPIR baselines, and the calibrated harness ([`crate::measure::measure`],
//! [`crate::measure::measure_pooled`], [`crate::measure::Stats`]) for operations
//! under 10 µs, such as the aggregation of Sigma_hom (`docs/paper-numbers.md`, `HOM-AGG`).
//!
//! # The Criterion contract
//!
//! [`crate::measure::criterion_contract`] follows IKPIR's `run_criterion_throughput`
//! (`ikpir-server/benches/helpers.rs`) and KPIR-index's `measure`
//! (`kpir-index/benches/helpers.rs`) closely and keeps the same semantics:
//! a `Criterion` pinned to
//! [`crate::measure::CRIT_SAMPLE_SIZE`]/[`crate::measure::CRIT_WARMUP_SECS`]/[`crate::measure::CRIT_MEASUREMENT_SECS`] (the
//! Auto sampling mode — no `.sampling_mode()` call, exactly as all three
//! baselines leave it), one `bench_function` driven by `iter_custom`, and a
//! hand reduction over every pushed ns/iter sample.
//!
//! Criterion's own `warm_up` (`criterion-0.5.1/src/routine.rs`) calls that
//! same `iter_custom` closure, with `iters` doubling (1, 2, 4, …) until the
//! warm-up duration elapses, so the closure below pushes a sample on *every*
//! call — warm-up calls included. This is bug-compatible with the
//! baselines' own hand-rolled reduction (none of them separate warm-up
//! samples from measurement ones), which is why [`crate::measure::reduce_contract_samples`]
//! computes the *contract* statistics over every pushed sample. Criterion
//! then runs exactly [`crate::measure::ContractKnobs`]'s `sample_size` further calls during
//! its own measurement phase (`ActualSamplingMode::iteration_counts`
//! returns a vector of exactly `sample_size` elements in both `Flat` and
//! `Linear` mode), so the last `sample_size` pushed samples are exactly the
//! measurement-only ones — an exact split, not an approximation.
//!
//! `criterion_contract` never calls `.output_directory(…)` (only the unit tests of this module do, with a private
//! directory each, issue #350), so Criterion's
//! own default resolution applies: `$CRITERION_HOME` if set (which
//! `scripts/lib.sh`'s `export_provenance` does, pointing it at
//! `$KWPIR_RESULTS_DIR/criterion`), else the workspace `target/criterion`
//! (`criterion-0.5.1/src/lib.rs`, `DEFAULT_OUTPUT_DIRECTORY`). There is
//! nothing else for this module to do to "respect" it.
//!
//! The reduction itself ([`crate::measure::reduce_contract_samples`]) is a pure function of
//! the pushed samples and the configured `sample_size`, independent of
//! Criterion and of wall-clock timing, so its unit tests run on synthetic
//! data in microseconds rather than driving a real (multi-second) Criterion
//! run.
//!
//! # The calibrated harness
//!
//! [`crate::measure::measure`]/[`crate::measure::measure_pooled`] serve operations
//! Criterion cannot: a call of a few microseconds, such as the aggregation, is fast enough that
//! Apple Silicon's `Instant` (a 24 MHz counter, ticking every 41.67 ns)
//! would quantize a single sample, or Criterion's own Auto sampling would
//! pick an iteration count large enough to make a bounded input pool
//! unbounded. Every sample must span at least [`crate::measure::MIN_SAMPLE_NS`]:
//! [`crate::measure::measure`] and [`crate::measure::measure_pooled`] each calibrate the smallest
//! power-of-two batch size `k` (starting at `k = 1`, doubling) whose
//! back-to-back calls clear that floor, then report `elapsed(k calls) / k`
//! as one sample — an operation already at or above [`crate::measure::MIN_SAMPLE_NS`] on
//! its own stops at `k = 1` after the first probe, so a slow operation is
//! never batched. [`crate::measure::measure_pooled`] additionally never holds more than
//! [`crate::measure::MAX_POOL`] fresh inputs alive at once (built by a `setup` closure,
//! untimed), which matters for an operation that needs a distinct input
//! per call rather than reusing one read-only value — an unbounded
//! `warmup + reps` pool would hold every input alive simultaneously, which
//! is the failure mode this caps. Every
//! output is [`std::hint::black_box`]ed only *after* its batch's timer
//! stops, so a `Drop` impl on the output is never charged to the timed
//! region and the compiler cannot elide the call as dead code.

use std::hint::black_box;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use criterion::{Criterion, Throughput};

use crate::error::BenchError;
use crate::guard::{CpuWatch, ThreadVerdict};

// ---------------------------------------------------------------------
// The Criterion contract
// ---------------------------------------------------------------------

/// Criterion sample size (measured iterations per bench), pinned to match
/// the RisePIR/KPIR-index/ChalametPIR baselines.
pub const CRIT_SAMPLE_SIZE: usize = 100;
/// Criterion warm-up duration, in seconds.
pub const CRIT_WARMUP_SECS: f64 = 3.0;
/// Criterion measurement duration, in seconds.
pub const CRIT_MEASUREMENT_SECS: f64 = 5.0;

/// Whether every sample is finite (rules out NaN and ±∞, which would
/// otherwise make a `partial_cmp`-based sort or a variance computation
/// meaningless). Shared by [`reduce_contract_samples`] and
/// [`Stats::from_samples`] so neither ever sorts or reduces non-finite
/// caller-supplied data.
fn all_finite(samples: &[f64]) -> bool {
    samples.iter().all(|x| x.is_finite())
}

/// The Criterion contract's tunables. The `Default` impl is the contract
/// itself; a caller that overrides any field produces a "non-contract" run
/// (`docs/bench.md`, "The measurement contract") — still measured correctly, just excluded
/// from the paper's `\est` map by the report generator.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ContractKnobs {
    /// Criterion `sample_size`.
    pub sample_size: usize,
    /// Criterion `warm_up_time`, in seconds.
    pub warmup_secs: f64,
    /// Criterion `measurement_time`, in seconds.
    pub measurement_secs: f64,
}

/// Criterion asserts `sample_size >= 10`.
pub const MIN_SAMPLE_SIZE: usize = 10;
/// The longest warm-up or measurement time accepted, in seconds (a sanity cap; the contract is 3 s and 5 s).
pub const MAX_KNOB_SECS: f64 = 3600.0;

impl ContractKnobs {
    /// Check what Criterion would otherwise assert on (`sample_size >= 10`, a positive warm-up and measurement
    /// time) or `Duration::from_secs_f64` would panic on (a negative or NaN number of seconds), plus a cap on
    /// the times, so a bad flag is an error before any setup instead of a panic after it (F-BENA-05).
    ///
    /// # Errors
    /// [`BenchError::InvalidArgs`] naming the flag.
    pub fn validate(&self) -> Result<(), BenchError> {
        let bad = |what: String| Err(BenchError::InvalidArgs { what });
        if self.sample_size < MIN_SAMPLE_SIZE {
            return bad(format!(
                "--samples must be at least {MIN_SAMPLE_SIZE} (Criterion's minimum), got {}",
                self.sample_size
            ));
        }
        for (flag, x) in [
            ("--warmup-secs", self.warmup_secs),
            ("--measurement-secs", self.measurement_secs),
        ] {
            if !(x.is_finite() && x > 0.0 && x <= MAX_KNOB_SECS) {
                return bad(format!(
                    "{flag} must be a finite number of seconds in (0, {MAX_KNOB_SECS}], got {x}"
                ));
            }
        }
        Ok(())
    }
}

impl Default for ContractKnobs {
    fn default() -> Self {
        Self {
            sample_size: CRIT_SAMPLE_SIZE,
            warmup_secs: CRIT_WARMUP_SECS,
            measurement_secs: CRIT_MEASUREMENT_SECS,
        }
    }
}

/// ns/iter statistics over one set of pushed samples (either every
/// sample Criterion collected, or only the measurement-phase ones —
/// [`ContractStats`] carries one of each).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SampleStats {
    /// Arithmetic mean of the per-sample nanoseconds/iteration.
    pub mean_ns: f64,
    /// Smallest per-sample nanoseconds/iteration.
    pub min_ns: f64,
    /// Largest per-sample nanoseconds/iteration.
    pub max_ns: f64,
    /// Median per-sample nanoseconds/iteration (the mean of the two middle
    /// samples on an even count).
    pub median_ns: f64,
    /// Population standard deviation (divides by `n`, not `n - 1`) of the
    /// per-sample nanoseconds/iteration.
    pub stddev_ns: f64,
}

impl SampleStats {
    /// Reduce a non-empty slice of per-sample nanoseconds/iteration into
    /// `SampleStats`. Private: the only way to obtain one is through
    /// [`reduce_contract_samples`], which has already checked
    /// non-emptiness and finiteness.
    fn from_ns_samples(ns_samples: &[f64]) -> Self {
        debug_assert!(
            !ns_samples.is_empty(),
            "SampleStats::from_ns_samples: empty"
        );
        debug_assert!(
            all_finite(ns_samples),
            "SampleStats::from_ns_samples: non-finite sample"
        );
        let n = ns_samples.len() as f64;

        let mut sorted = ns_samples.to_vec();
        sorted.sort_by(|a, b| {
            // `all_finite` above already rejects NaN/±∞ for the real
            // caller (`reduce_contract_samples`); `unwrap_or(Equal)` is a
            // harmless fallback rather than a panic if that invariant is
            // ever broken by a future edit upstream of this function.
            debug_assert!(
                a.is_finite() && b.is_finite(),
                "sort saw a non-finite sample"
            );
            a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal)
        });
        let min_ns = sorted[0];
        let max_ns = sorted[sorted.len() - 1];
        let median_ns = if sorted.len() % 2 == 0 {
            (sorted[sorted.len() / 2 - 1] + sorted[sorted.len() / 2]) / 2.0
        } else {
            sorted[sorted.len() / 2]
        };
        let mean_ns = ns_samples.iter().sum::<f64>() / n;
        let variance_ns = ns_samples
            .iter()
            .map(|x| (x - mean_ns).powi(2))
            .sum::<f64>()
            / n;
        let stddev_ns = variance_ns.sqrt();

        Self {
            mean_ns,
            min_ns,
            max_ns,
            median_ns,
            stddev_ns,
        }
    }
}

/// The full reduction of one [`criterion_contract`] run: the *contract*
/// statistics (over every pushed sample, warm-up included — bug-compatible
/// with the baselines) and the *measurement-only* statistics (over the
/// last `sample_size` samples, which Criterion guarantees are exactly its
/// measurement-phase calls). The paper's own number is `all.mean_ns`; the
/// report warns when `all.mean_ns` and `measurement.mean_ns` differ by more
/// than 2 % (`docs/09` section 2, [`WARN_MEAN_GAP`]), which this type does not do
/// itself — it only carries the two numbers.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ContractStats {
    /// How many samples were pushed in total, including warm-up calls.
    pub total_samples: usize,
    /// Statistics over every pushed sample (the contract statistics).
    pub all: SampleStats,
    /// Statistics over the last `sample_size` pushed samples only.
    pub measurement: SampleStats,
}

/// Reduce raw per-sample nanoseconds/iteration (in push order: warm-up
/// calls first, then exactly `sample_size` measurement calls) into
/// [`ContractStats`]. Pure and independent of Criterion, so this is where
/// the contract reduction's correctness is unit-tested, on synthetic data.
///
/// # Errors
///
/// [`BenchError::Invariant`] if `sample_size` is `0`; if `samples` holds
/// fewer than `sample_size` entries (Criterion's own contract guarantees at
/// least `sample_size` measurement-phase calls —
/// `ActualSamplingMode::iteration_counts` always returns `sample_size`
/// entries — so this can only happen if `samples` was not actually
/// produced by a full [`criterion_contract`] run); or if any sample is NaN
/// or infinite.
///
/// # Panics
///
/// None: every sample is validated as finite before sorting or computing a
/// variance, both of which would otherwise be meaningless on NaN input.
pub fn reduce_contract_samples(
    samples: &[f64],
    sample_size: usize,
) -> Result<ContractStats, BenchError> {
    if sample_size == 0 {
        return Err(BenchError::Invariant {
            what: "reduce_contract_samples: sample_size must be at least 1".to_string(),
        });
    }
    if samples.len() < sample_size {
        return Err(BenchError::Invariant {
            what: format!(
                "reduce_contract_samples: {} samples is fewer than sample_size {sample_size}; \
                 criterion guarantees at least sample_size measurement calls",
                samples.len()
            ),
        });
    }
    if !all_finite(samples) {
        return Err(BenchError::Invariant {
            what: "reduce_contract_samples: samples must all be finite (no NaN or infinity)"
                .to_string(),
        });
    }
    let measurement_start = samples.len() - sample_size;
    Ok(ContractStats {
        total_samples: samples.len(),
        all: SampleStats::from_ns_samples(samples),
        measurement: SampleStats::from_ns_samples(&samples[measurement_start..]),
    })
}

/// Run `body` under the shared Criterion contract (module docs), label it
/// `label` in Criterion's own report, and reduce every pushed sample with
/// [`reduce_contract_samples`].
///
/// `body` is called once per Criterion iteration and is responsible for
/// `black_box`ing its own input and output (`docs/bench.md`, "The measurement contract");
/// this function only times `body`'s calls and pushes one ns/iter sample
/// per `iter_custom` invocation — including Criterion's warm-up calls, by
/// construction (module docs). `extra_reasons` are the overrides the caller
/// applied (`seed`, `selfcheck-keys`, `allow-unpinned`, ...); together with
/// the knobs they decide [`Measured::contract`].
///
/// # Errors
///
/// [`BenchError::InvalidArgs`] for knobs Criterion would panic on ([`ContractKnobs::validate`]); propagates
/// [`reduce_contract_samples`]'s errors, which are in practice unreachable
/// given a genuine `Criterion` run, since Criterion always drives at least
/// `knobs.sample_size` measurement calls through `body`.
///
/// # Panics
///
/// Only if the internal sample-collection mutex is poisoned, which would
/// require a prior panic while it was locked; since the lock is held only
/// after each `iter_custom` call's own timed region has already returned
/// (never across a `body()` call), a panic inside `body` unwinds past this
/// function without ever reaching that lock. A panic inside `body` itself
/// propagates as usual.
pub fn criterion_contract<F>(
    label: &str,
    knobs: &ContractKnobs,
    extra_reasons: &[&'static str],
    body: F,
) -> Result<Measured, BenchError>
where
    F: FnMut(),
{
    criterion_contract_watched(label, knobs, extra_reasons, false, body)
}

/// [`criterion_contract`] that, when `watch_threads` is set, also compares the CPU time of the process with the
/// wall time of the timed regions and adds the reason `threads` when the CPU time is more than one thread can
/// use (a thread spawned and joined inside `body`, which the thread count taken before the run cannot see,
/// F-BENA-12; Linux only, elsewhere nothing is recorded). The CPU time is read just before each timed region
/// starts and just after it stops, outside the timer and outside the `body` loop, so the timed code is the
/// same. Off in the unit tests, whose siblings share the process.
///
/// # Errors
/// As [`criterion_contract`].
///
/// # Panics
/// As [`criterion_contract`].
pub fn criterion_contract_watched<F>(
    label: &str,
    knobs: &ContractKnobs,
    extra_reasons: &[&'static str],
    watch_threads: bool,
    body: F,
) -> Result<Measured, BenchError>
where
    F: FnMut(),
{
    run_contract(None, label, knobs, extra_reasons, watch_threads, body)
}

/// The body of [`criterion_contract_watched`]. `output_dir` is `None` on every non-test path, so Criterion's
/// own default directory applies (module docs); the unit tests pass a private directory each, so no two of them
/// (and no earlier run, or other process, on the same `target/`) share Criterion's `<group>/<id>/{new,base}` files
/// (issue #350).
fn run_contract<F>(
    output_dir: Option<&std::path::Path>,
    label: &str,
    knobs: &ContractKnobs,
    extra_reasons: &[&'static str],
    watch_threads: bool,
    mut body: F,
) -> Result<Measured, BenchError>
where
    F: FnMut(),
{
    knobs.validate()?;
    let mut watch = CpuWatch::new(watch_threads);
    let samples: Arc<Mutex<Vec<f64>>> = Arc::new(Mutex::new(Vec::new()));
    {
        let mut c = Criterion::default()
            .sample_size(knobs.sample_size)
            .warm_up_time(Duration::from_secs_f64(knobs.warmup_secs))
            .measurement_time(Duration::from_secs_f64(knobs.measurement_secs));
        if let Some(dir) = output_dir {
            c = c.output_directory(dir);
        }
        // No `.sampling_mode(...)` call: Auto, as in every baseline.
        let mut group = c.benchmark_group(label);
        group.throughput(Throughput::Elements(1));
        group.bench_function(label, |b| {
            b.iter_custom(|iters| {
                let cpu0 = watch.before();
                let t0 = Instant::now();
                for _ in 0..iters {
                    body();
                }
                let dt = t0.elapsed();
                watch.after(cpu0, dt);
                // ns per iteration: both operands are far below 2^53 (documented f64 casts).
                let ns_per_iter = ns_f64(dt.as_nanos()) / iters as f64;
                samples
                    .lock()
                    .expect("samples mutex poisoned by a panic in body()")
                    .push(ns_per_iter);
                dt
            });
        });
        group.finish();
    }
    let raw = std::mem::take(
        &mut *samples
            .lock()
            .expect("samples mutex poisoned by a panic in body()"),
    );
    let stats = reduce_contract_samples(&raw, knobs.sample_size)?;
    let mut non_contract = knob_reasons(knobs);
    non_contract.extend_from_slice(extra_reasons);
    if watch.violated() {
        let (cpu, wall) = watch.totals();
        eprintln!(
            "{label}: the timed regions used {cpu:.2} s of CPU time in {wall:.2} s of wall time: a thread ran \
             inside the timed body; the row is marked `threads` and is not a contract row"
        );
        non_contract.push("threads");
    }
    Ok(Measured {
        stats,
        knobs: *knobs,
        contract: non_contract.is_empty(),
        non_contract,
        thread_check: watch.verdict(),
        token: ContractToken(()),
    })
}

/// The reasons (in the spelling of `docs/bench.md`) for which `knobs` differ from the contract.
#[must_use]
pub fn knob_reasons(knobs: &ContractKnobs) -> Vec<&'static str> {
    let d = ContractKnobs::default();
    let mut v = Vec::new();
    if knobs.sample_size != d.sample_size {
        v.push("samples");
    }
    if knobs.warmup_secs.to_bits() != d.warmup_secs.to_bits() {
        v.push("warmup-secs");
    }
    if knobs.measurement_secs.to_bits() != d.measurement_secs.to_bits() {
        v.push("measurement-secs");
    }
    v
}

/// Proof that a number came out of [`criterion_contract`] (D37). The field is private to this module, so no
/// other code can build one: the paper CSV sink ([`crate::csv::PaperSink`]) asks for a [`Measured`], which owns a
/// token, and the CLI crate has no way to produce either.
///
/// ```compile_fail
/// // The field is private: no code outside `measure` can build a token.
/// let _forged = keyword_pir_bench::measure::ContractToken(());
/// ```
#[derive(Debug)]
pub struct ContractToken(());

/// What [`criterion_contract`] returns: the statistics, whether the run meets the contract, and the reasons when
/// it does not (`non_contract` column, `;`-joined).
///
/// The fields are private and only [`criterion_contract_watched`] fills them, so the verdict cannot be edited
/// after the run: a holder of a non-contract `Measured` has no way to turn it into a contract one. The paper
/// sink also compares the knob and timing columns of the row with [`Measured::columns`], so the row must be the
/// run that the proof vouches for.
///
/// ```compile_fail
/// // The verdict is private: it cannot be assigned.
/// fn forge(m: &mut keyword_pir_bench::measure::Measured) {
///     m.contract = true;
/// }
/// ```
///
/// ```
/// // Control of the case above: the same value is readable through its getter.
/// fn verdict(m: &keyword_pir_bench::measure::Measured) -> bool {
///     m.contract()
/// }
/// ```
#[derive(Debug)]
pub struct Measured {
    stats: ContractStats,
    knobs: ContractKnobs,
    contract: bool,
    non_contract: Vec<&'static str>,
    thread_check: ThreadVerdict,
    token: ContractToken,
}

impl Measured {
    /// A `Measured` with the given verdict and no timing, for unit tests of the sinks (test builds only).
    #[cfg(test)]
    #[must_use]
    pub(crate) fn fake_for_tests(contract: bool) -> Self {
        let stats = reduce_contract_samples(&[1.0, 2.0], 1).expect("two finite samples");
        Self {
            stats,
            knobs: ContractKnobs::default(),
            contract,
            non_contract: if contract {
                Vec::new()
            } else {
                vec!["samples"]
            },
            thread_check: ThreadVerdict::Unchecked,
            token: ContractToken(()),
        }
    }

    /// The token that lets a row into the paper sink.
    #[must_use]
    pub fn token(&self) -> &ContractToken {
        &self.token
    }

    /// The contract and measurement-only statistics.
    #[must_use]
    pub fn stats(&self) -> &ContractStats {
        &self.stats
    }

    /// The knobs the run used.
    #[must_use]
    pub fn knobs(&self) -> &ContractKnobs {
        &self.knobs
    }

    /// True when the knobs are the contract's and no override was given.
    #[must_use]
    pub fn contract(&self) -> bool {
        self.contract
    }

    /// Why not, when [`contract`](Self::contract) is false.
    #[must_use]
    pub fn non_contract(&self) -> &[&'static str] {
        &self.non_contract
    }

    /// What the CPU-time watch of the timed regions found (`run.json` `threads_check`).
    #[must_use]
    pub fn thread_check(&self) -> ThreadVerdict {
        self.thread_check
    }

    /// The knob and timing columns of an `answer` row that this run produced, as the exact text the row carries
    /// (`Display` of the number). The answer visitor writes the row from this list and the paper sink compares
    /// the row with it, so a row cannot carry numbers other than the proof's.
    #[must_use]
    pub fn columns(&self) -> [(&'static str, String); 11] {
        let (k, s) = (&self.knobs, &self.stats);
        [
            ("sample_size", k.sample_size.to_string()),
            ("warmup_s", k.warmup_secs.to_string()),
            ("measurement_s", k.measurement_secs.to_string()),
            ("samples_total", s.total_samples.to_string()),
            ("answer_mean_ns", s.all.mean_ns.to_string()),
            ("answer_min_ns", s.all.min_ns.to_string()),
            ("answer_max_ns", s.all.max_ns.to_string()),
            ("answer_stddev_ns", s.all.stddev_ns.to_string()),
            ("answer_median_ns", s.all.median_ns.to_string()),
            ("answer_meas_mean_ns", s.measurement.mean_ns.to_string()),
            ("answer_meas_stddev_ns", s.measurement.stddev_ns.to_string()),
        ]
    }
}

/// The report warns when the contract mean and the measurement-only mean differ by more than this fraction.
pub const WARN_MEAN_GAP: f64 = 0.02;

// ---------------------------------------------------------------------
// The calibrated harness
// ---------------------------------------------------------------------

/// Minimum wall-clock span, in nanoseconds, one calibrated sample must
/// cover: at 41.67 ns/tick (Apple Silicon's 24 MHz `Instant`), 10 µs is at
/// least 240 ticks, keeping quantization error under 0.42 %. Harmless on a
/// nanosecond-resolution clock (Linux): a real operation at or above this
/// cost clears it on the first, unbatched calibration probe.
pub const MIN_SAMPLE_NS: u64 = 10_000;

/// Upper bound on how many fresh inputs [`measure_pooled`] ever builds
/// ahead of one timed batch. Large enough that a genuinely sub-microsecond
/// operation still calibrates into a real sample; small enough that even a
/// sizeable input (a prepared aggregation input) pools only to a bounded,
/// known memory cost. Matches the query pool size used throughout this
/// crate ([`crate::instance::POOL_SIZE`]).
pub const MAX_POOL: u32 = 64;

/// Upper bound on the batch size [`measure`]'s calibration will grow to
/// before timing whatever batch it has, even if that batch has not yet
/// cleared [`MIN_SAMPLE_NS`]. [`measure`] has no per-input memory cost to
/// bound (unlike [`measure_pooled`]), so this is far larger than
/// [`MAX_POOL`] — only a backstop against looping forever.
const MAX_ITERS: u32 = 1 << 16;

/// Summary statistics, in nanoseconds, of one calibrated operation's timed
/// repetitions.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Stats {
    /// Number of timed repetitions this summary was computed from
    /// (calibration and warm-up calls are not included).
    pub reps: u32,
    /// The middle sample (or the mean of the two middle samples, for an
    /// even sample count) — the primary, outlier-robust figure.
    pub median_ns: f64,
    /// Arithmetic mean of the samples.
    pub mean_ns: f64,
    /// Smallest sample.
    pub min_ns: f64,
    /// Largest sample.
    pub max_ns: f64,
    /// Population standard deviation (divides by `n`, not `n - 1`) of the
    /// samples.
    pub stddev_ns: f64,
}

impl Stats {
    /// Reduce raw nanosecond samples into [`Stats`].
    ///
    /// # Errors
    ///
    /// [`BenchError::Invariant`] if `samples` is empty, or if any sample is
    /// NaN or infinite.
    ///
    /// # Panics
    ///
    /// None: every sample is validated as finite before sorting, which
    /// would otherwise be meaningless on NaN input.
    pub fn from_samples(samples: &[f64]) -> Result<Self, BenchError> {
        if samples.is_empty() {
            return Err(BenchError::Invariant {
                what: "Stats::from_samples: no samples".to_string(),
            });
        }
        if !all_finite(samples) {
            return Err(BenchError::Invariant {
                what: "Stats::from_samples: samples must all be finite (no NaN or infinity)"
                    .to_string(),
            });
        }
        let mut sorted = samples.to_vec();
        sorted.sort_by(|a, b| {
            // The `all_finite` check above already rejects NaN/±∞ for the
            // real caller; `unwrap_or(Equal)` is a harmless fallback
            // rather than a panic if that invariant is ever broken by a
            // future edit upstream of this function.
            debug_assert!(
                a.is_finite() && b.is_finite(),
                "sort saw a non-finite sample"
            );
            a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal)
        });
        let n = sorted.len();
        let min_ns = sorted[0];
        let max_ns = sorted[n - 1];
        let mean_ns = sorted.iter().sum::<f64>() / n as f64;
        let median_ns = if n % 2 == 0 {
            (sorted[n / 2 - 1] + sorted[n / 2]) / 2.0
        } else {
            sorted[n / 2]
        };
        let variance = sorted.iter().map(|x| (x - mean_ns).powi(2)).sum::<f64>() / n as f64;
        Ok(Self {
            reps: u32::try_from(n).unwrap_or(u32::MAX),
            median_ns,
            mean_ns,
            min_ns,
            max_ns,
            stddev_ns: variance.sqrt(),
        })
    }
}

/// Nanoseconds as `f64` (a documented lossy cast: a batch is far below 2^53 ns).
fn ns_f64(ns: u128) -> f64 {
    ns as f64
}

/// Time one batch of `k` back-to-back calls to `op`, holding every output
/// alive until the whole batch's timer stops (so a `Drop` impl is never
/// charged to the timed region), then `black_box`ing the batch as a whole.
/// Returns the batch's total elapsed nanoseconds.
fn time_batch<T>(k: u32, op: &mut impl FnMut() -> T) -> u128 {
    let mut outputs = Vec::with_capacity(k as usize);
    let t0 = Instant::now();
    for _ in 0..k {
        outputs.push(op());
    }
    let dt = t0.elapsed();
    black_box(outputs);
    dt.as_nanos()
}

/// Grow `k` from 1, doubling, until one batch of `k` calls to `op` spans at
/// least [`MIN_SAMPLE_NS`], or `k` reaches `cap`. An operation already at
/// or above [`MIN_SAMPLE_NS`] on its own stops at `k = 1`.
fn calibrate<T>(cap: u32, op: &mut impl FnMut() -> T) -> u32 {
    let mut k: u32 = 1;
    loop {
        let elapsed_ns = time_batch(k, op);
        if elapsed_ns >= u128::from(MIN_SAMPLE_NS) || k >= cap {
            return k;
        }
        k = k.saturating_mul(2).min(cap);
    }
}

/// Run `op` `warmup` times (discarded), calibrate a batch size, then take
/// `reps` samples, each `elapsed(k calls) / k` for the calibrated `k`
/// (module docs).
///
/// # Contract
///
/// `op` must be repeatable: every call does the same work, reading no
/// state that a previous call consumed. Calibration may call it any number
/// of times at or above `warmup + reps`.
///
/// # Errors
///
/// [`BenchError::Invariant`] if `reps` is `0`.
///
/// # Panics
///
/// None from this function's own logic; a panic inside `op` propagates as
/// usual.
pub fn measure<T>(warmup: u32, reps: u32, mut op: impl FnMut() -> T) -> Result<Stats, BenchError> {
    for _ in 0..warmup {
        black_box(op());
    }
    let k = calibrate(MAX_ITERS, &mut op);
    let mut samples = Vec::with_capacity(reps as usize);
    for _ in 0..reps {
        let elapsed_ns = time_batch(k, &mut op);
        samples.push(ns_f64(elapsed_ns) / f64::from(k));
    }
    Stats::from_samples(&samples)
}

/// Like [`time_batch`], but for an operation that needs a fresh input per
/// call: build `k` inputs with `setup` (untimed, in call order), then time
/// consuming all `k` of them with `op` in that same order, holding every
/// output alive until the timer stops. At most `k` inputs are ever alive
/// at once.
fn time_batch_pooled<I, T>(
    k: u32,
    setup: &mut impl FnMut() -> I,
    op: &mut impl FnMut(I) -> T,
) -> u128 {
    let mut inputs = Vec::with_capacity(k as usize);
    for _ in 0..k {
        inputs.push(setup());
    }
    let mut outputs = Vec::with_capacity(k as usize);
    let t0 = Instant::now();
    // `drain`, not `for input in inputs`: consuming the Vec by value would
    // free its (by-then-empty) buffer inside the timed region; draining
    // keeps that buffer alive until after `dt` is captured.
    for input in inputs.drain(..) {
        outputs.push(op(input));
    }
    let dt = t0.elapsed();
    black_box(outputs);
    drop(inputs);
    dt.as_nanos()
}

/// Like [`calibrate`], capped at [`MAX_POOL`] rather than an iteration
/// count, since every step here holds a real input alive rather than just
/// repeating a call.
fn calibrate_pooled<I, T>(setup: &mut impl FnMut() -> I, op: &mut impl FnMut(I) -> T) -> u32 {
    let mut k: u32 = 1;
    loop {
        let elapsed_ns = time_batch_pooled(k, setup, op);
        if elapsed_ns >= u128::from(MIN_SAMPLE_NS) || k >= MAX_POOL {
            return k;
        }
        k = k.saturating_mul(2).min(MAX_POOL);
    }
}

/// Like [`measure`], but for an operation that needs a fresh input per call
/// rather than reusing one read-only value: `setup` builds each input
/// (untimed), then `op` consumes it (timed). Calibrated as [`measure`],
/// over a pool capped at [`MAX_POOL`] (module docs): at most one input is
/// ever alive when `op` alone already clears [`MIN_SAMPLE_NS`], otherwise
/// at most `MAX_POOL` — never the unbounded `warmup + reps` a hand-built
/// pool would hold.
///
/// # Contract
///
/// `op` must be repeatable given a fresh input each time. `setup` may be
/// called more than `warmup + reps` times.
///
/// # Errors
///
/// [`BenchError::Invariant`] if `reps` is `0`.
///
/// # Panics
///
/// None from this function's own logic; a panic inside `setup` or `op`
/// propagates as usual.
pub fn measure_pooled<I, T>(
    warmup: u32,
    reps: u32,
    mut setup: impl FnMut() -> I,
    mut op: impl FnMut(I) -> T,
) -> Result<Stats, BenchError> {
    for _ in 0..warmup {
        let input = setup();
        black_box(op(input));
    }
    let k = calibrate_pooled(&mut setup, &mut op);
    let mut samples = Vec::with_capacity(reps as usize);
    for _ in 0..reps {
        let elapsed_ns = time_batch_pooled(k, &mut setup, &mut op);
        samples.push(ns_f64(elapsed_ns) / f64::from(k));
    }
    Stats::from_samples(&samples)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// D40: the numbers of the contract, unchanged from the baselines.
    #[test]
    fn the_contract_constants_are_those_of_d40() {
        assert_eq!(CRIT_SAMPLE_SIZE, 100);
        assert!((CRIT_WARMUP_SECS - 3.0).abs() < f64::EPSILON);
        assert!((CRIT_MEASUREMENT_SECS - 5.0).abs() < f64::EPSILON);
        let k = ContractKnobs::default();
        assert_eq!(
            (
                k.sample_size,
                k.warmup_secs.to_bits(),
                k.measurement_secs.to_bits()
            ),
            (100, 3.0f64.to_bits(), 5.0f64.to_bits())
        );
        assert!(knob_reasons(&k).is_empty());
        assert!((WARN_MEAN_GAP - 0.02).abs() < f64::EPSILON);
        assert_eq!(MAX_POOL, 64);
        assert_eq!(MIN_SAMPLE_NS, 10_000);
    }

    /// F-BENA-12: a body that spawns a scoped thread doing work is not a contract measurement (Linux, where the
    /// CPU time is readable); a single-threaded body of the same length is not flagged by the same gate.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_thread_spawned_inside_the_timed_body_clears_the_contract() {
        fn burn(ms: u64) {
            let t = Instant::now();
            let mut x = 1u64;
            while t.elapsed() < Duration::from_millis(ms) {
                x = black_box(x.wrapping_mul(6364136223846793005).wrapping_add(1));
            }
        }
        if std::thread::available_parallelism().map_or(1, std::num::NonZeroUsize::get) < 2 {
            return; // one core: threads cannot use more CPU time than wall time
        }
        // The gate fires when `cpu > 1.05 * wall + 0.1 s` (`guard::cpu_exceeds_wall`). The absolute 0.1 s is a
        // fixed share of a short run: at a timed wall of 0.3 s the run needs 1.4 busy cores on average, which a
        // two-core runner with a noisy neighbour does not always give (issue #350); at 1 s it needs 1.15. So the
        // measurement is long enough to make that share small. The CPU time is the process's, so the siblings
        // of this test only add to it.
        let knobs = ContractKnobs {
            sample_size: 10,
            warmup_secs: 0.05,
            measurement_secs: 1.0,
        };
        // A private output directory per Criterion run (see `run_contract`).
        let out = tempfile::tempdir().unwrap();
        let m = run_contract(Some(out.path()), "threads", &knobs, &[], true, || {
            std::thread::scope(|s| {
                for _ in 0..3 {
                    s.spawn(|| burn(5));
                }
                burn(5);
            });
        })
        .unwrap();
        assert!(m.non_contract.contains(&"threads"), "{:?}", m.non_contract);
        assert!(!m.contract);
        // not watched: the same body is measured as before (short: nothing is compared)
        let short = ContractKnobs {
            sample_size: 10,
            warmup_secs: 0.05,
            measurement_secs: 0.2,
        };
        let out = tempfile::tempdir().unwrap();
        let m = run_contract(Some(out.path()), "unwatched", &short, &[], false, || {
            std::thread::scope(|s| {
                s.spawn(|| burn(5));
            });
        })
        .unwrap();
        assert!(!m.non_contract.contains(&"threads"));
    }

    #[test]
    fn knobs_criterion_would_panic_on_are_typed_errors() {
        let ok = ContractKnobs::default();
        assert!(ok.validate().is_ok());
        let tiny = ContractKnobs {
            sample_size: 10,
            warmup_secs: 0.02,
            measurement_secs: 0.05,
        };
        assert!(tiny.validate().is_ok());
        let cases = [
            (
                "--samples",
                ContractKnobs {
                    sample_size: 5,
                    ..ok
                },
            ),
            (
                "--samples",
                ContractKnobs {
                    sample_size: 0,
                    ..ok
                },
            ),
            (
                "--warmup-secs",
                ContractKnobs {
                    warmup_secs: 0.0,
                    ..ok
                },
            ),
            (
                "--warmup-secs",
                ContractKnobs {
                    warmup_secs: -1.0,
                    ..ok
                },
            ),
            (
                "--warmup-secs",
                ContractKnobs {
                    warmup_secs: f64::NAN,
                    ..ok
                },
            ),
            (
                "--measurement-secs",
                ContractKnobs {
                    measurement_secs: -1.0,
                    ..ok
                },
            ),
            (
                "--measurement-secs",
                ContractKnobs {
                    measurement_secs: f64::INFINITY,
                    ..ok
                },
            ),
            (
                "--measurement-secs",
                ContractKnobs {
                    measurement_secs: MAX_KNOB_SECS * 2.0,
                    ..ok
                },
            ),
        ];
        for (flag, k) in cases {
            match k.validate() {
                Err(BenchError::InvalidArgs { what }) => assert!(what.contains(flag), "{what}"),
                other => panic!("{k:?}: {other:?}"),
            }
            // the measurement itself refuses too, before Criterion's asserts or `from_secs_f64` can panic
            assert!(matches!(
                criterion_contract("bad", &k, &[], || {}),
                Err(BenchError::InvalidArgs { .. })
            ));
        }
    }

    #[test]
    fn any_other_knob_is_named_as_a_reason() {
        let k = ContractKnobs {
            sample_size: 10,
            warmup_secs: 0.5,
            measurement_secs: 1.0,
        };
        assert_eq!(
            knob_reasons(&k),
            ["samples", "warmup-secs", "measurement-secs"]
        );
    }

    /// The reduction: contract statistics over every pushed sample, measurement-only over the last
    /// `sample_size` (an exact split).
    #[test]
    fn the_reduction_splits_warm_up_from_measurement() {
        let samples: Vec<f64> = (1..=15).map(f64::from).collect();
        let s = reduce_contract_samples(&samples, 10).unwrap();
        assert_eq!(s.total_samples, 15);
        assert!((s.all.mean_ns - 8.0).abs() < 1e-12);
        assert!((s.measurement.mean_ns - 10.5).abs() < 1e-12);
        assert!((s.all.median_ns - 8.0).abs() < 1e-12);
        assert!((s.all.min_ns - 1.0).abs() < 1e-12 && (s.all.max_ns - 15.0).abs() < 1e-12);
        let var: f64 = samples.iter().map(|x| (x - 8.0).powi(2)).sum::<f64>() / 15.0;
        assert!((s.all.stddev_ns - var.sqrt()).abs() < 1e-12);
        assert!(reduce_contract_samples(&samples, 0).is_err());
        assert!(reduce_contract_samples(&samples[..5], 10).is_err());
        assert!(reduce_contract_samples(&[1.0, f64::NAN], 1).is_err());
    }

    /// A tiny Criterion run (milliseconds): the closure runs, every call pushes a sample, the last
    /// `sample_size` are the measurement phase, and the non-default knobs make the run non-contract.
    #[test]
    fn a_tiny_run_pushes_warm_up_and_measurement_samples() {
        let knobs = ContractKnobs {
            sample_size: 10,
            warmup_secs: 0.02,
            measurement_secs: 0.05,
        };
        let mut calls = 0u64;
        let out = tempfile::tempdir().unwrap();
        let m = run_contract(Some(out.path()), "tiny", &knobs, &["seed"], false, || {
            calls += 1;
            black_box(calls);
        })
        .unwrap();
        assert!(calls > 0);
        assert!(m.stats.total_samples > 10, "warm-up calls are included");
        assert!(!m.contract);
        assert_eq!(
            m.non_contract,
            ["samples", "warmup-secs", "measurement-secs", "seed"]
        );
        let _ = m.token();
    }

    /// Issue #350: Criterion keeps `<group>/<id>/{new,base}` under one output directory and reads `base/sample.json`
    /// back when `base/` exists. A run in its own directory writes only there, and a `base/` left without its
    /// files (an earlier run cut off while copying `new/` to `base/`, or a run of another process in the same
    /// directory) in another directory does not reach it. Runs on every host (no CPU-time reading).
    #[test]
    fn a_run_in_its_own_directory_is_independent_of_every_other_directory() {
        let knobs = ContractKnobs {
            sample_size: 10,
            warmup_secs: 0.02,
            measurement_secs: 0.05,
        };
        let stale = tempfile::tempdir().unwrap();
        // what a concurrent or interrupted run leaves: `base/` exists, `sample.json` does not
        std::fs::create_dir_all(stale.path().join("iso").join("iso").join("base")).unwrap();
        let fresh = tempfile::tempdir().unwrap();
        let run = |dir: &std::path::Path| {
            run_contract(Some(dir), "iso", &knobs, &[], false, || {
                black_box(1u64);
            })
            .unwrap()
        };
        let m = run(fresh.path());
        assert!(m.stats.total_samples > 10);
        let base = fresh.path().join("iso").join("iso").join("base");
        assert!(base.join("sample.json").is_file(), "{base:?}");
        assert!(
            !stale.path().join("iso").join("iso").join("new").exists(),
            "the run wrote into another run's directory"
        );
        // Criterion logs `Failed to access file .../base/sample.json` for the stale directory and carries on: the
        // error is not fatal and the measurement is complete (the line in the log of issue #350 is this one)
        let m = run(stale.path());
        assert!(m.stats.total_samples > 10);
    }
}

//! The drivers behind the bench targets and the subcommands: recipe lookup, scale, pins, guards, dispatch through
//! the zoo, sinks and the sidecar. Bench targets and the binary both call these, so the timed call is the typed
//! `K::answer` in either.

use std::path::Path;

use keyword_pir_core::Seed;
use keyword_pir_recipe::result::Bench;
use keyword_pir_recipe::{ResolvedRecipe, Sweep};
use keyword_pir_zoo::{KeywordVisitor, dispatch};

use crate::appb;
use crate::catalog::{Catalog, Variant, table_tag};
use crate::cli::{AnswerArgs, Common, ParityArgs, Select, SetupArgs, parse_seeds};
use crate::csv::{self, Kind, PaperSink, PlainSink, RowBuilder};
use crate::env::RunMeta;
use crate::error::BenchError;
use crate::expand;
use crate::guard;
use crate::instance::{
    AnswerSpec, AnswerVisitor, ParamsVisitor, ProbeVisitor, SELFCHECK_ABSENT, SELFCHECK_PRESENT,
    SelfCheckKeys, SelfCheckMode, SetupSpec, SetupVisitor,
};
use crate::measure::ContractKnobs;
use crate::pins::{PinFacts, PinMode, PinStatus, PinStore};
use crate::sidecar::{self, RunRecord};

/// Threads of the untimed preamble: `$KWPIR_SETUP_THREADS`, else the cores up to 8 (output is identical for any
/// value, D13; `setup_mode` records which regime ran).
///
/// # Errors
/// [`BenchError::InvalidArgs`] for a `KWPIR_SETUP_THREADS` that is not a whole number of at least 1: a typo
/// would otherwise silently run with the default regime and record `setup_mode = parallel` (F-BENA-30).
fn setup_threads() -> Result<usize, BenchError> {
    parse_setup_threads(std::env::var("KWPIR_SETUP_THREADS").ok().as_deref())
}

fn parse_setup_threads(value: Option<&str>) -> Result<usize, BenchError> {
    match value {
        None | Some("") => Ok(std::thread::available_parallelism()
            .map_or(1, std::num::NonZeroUsize::get)
            .min(8)),
        Some(v) => match v.trim().parse::<usize>() {
            Ok(n) if n >= 1 => Ok(n),
            _ => Err(BenchError::InvalidArgs {
                what: format!("KWPIR_SETUP_THREADS={v:?} is not a whole number of at least 1"),
            }),
        },
    }
}

fn max_mem(c: &Common) -> Result<f64, BenchError> {
    match c.max_mem_gb {
        Some(x) if x > 0.0 => Ok(x),
        Some(_) => Err(BenchError::InvalidArgs {
            what: "--max-mem-gb must be positive".into(),
        }),
        None => guard::default_max_mem_gb(),
    }
}

fn catalog_of(c: &Common) -> Result<Catalog, BenchError> {
    Catalog::load(Some(&c.recipes_dir))
}

/// Dispatch `r` to `visitor`; a missing arm and a construction failure become errors (an expected failure is
/// named as such).
fn dispatch_or_err<V: KeywordVisitor>(r: &ResolvedRecipe, v: V) -> Result<V::Out, BenchError> {
    match dispatch(r, v) {
        None => Err(BenchError::InvalidArgs {
            what: format!(
                "{} has no typed arm (a sweep, an unsupported value, or MockPir without feature `mock`)",
                r.variant
            ),
        }),
        Some(Err(e)) => match &r.expect_failure {
            Some(code) => Err(BenchError::ExpectedFailure {
                code: code.clone(),
                message: e.to_string(),
            }),
            None => Err(e.into()),
        },
        Some(Ok(out)) => Ok(out),
    }
}

/// The distinct reasons of the `non_contract` columns of `rows`, in order of first appearance.
fn reasons_of<'a>(rows: impl Iterator<Item = &'a RowBuilder>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for row in rows {
        for reason in row.get("non_contract").unwrap_or("").split(';') {
            if !reason.is_empty() && !out.iter().any(|x| x == reason) {
                out.push(reason.to_string());
            }
        }
    }
    out
}

fn pin_label(existing: bool, in_recipe: bool) -> &'static str {
    match (existing, in_recipe) {
        (true, _) => "ok",
        (false, true) => "unpinned",
        (false, false) => "written",
    }
}

// ---------------------------------------------------------------------------------------------------------
// answer
// ---------------------------------------------------------------------------------------------------------

/// The `answer` bench: one variant, one contract row.
///
/// # Errors
/// Any [`BenchError`]; no row is written for a failed guard, self-check, size assertion or pin check.
pub fn answer(a: &AnswerArgs) -> Result<(), BenchError> {
    guard::refuse_debug_build(a.common.allow_debug)?;
    let spec_knobs = ContractKnobs {
        sample_size: a.knobs.samples,
        warmup_secs: a.knobs.warmup_secs,
        measurement_secs: a.knobs.measurement_secs,
    };
    let mut overrides: Vec<&'static str> = Vec::new();
    if a.common.allow_debug {
        overrides.push("allow-debug");
    }
    if a.seed.is_some() {
        overrides.push("seed");
    }
    let selfcheck = match a.selfcheck_keys {
        Some(n) => {
            if n != SELFCHECK_PRESENT {
                overrides.push("selfcheck-keys");
            }
            SelfCheckKeys {
                present: n,
                absent: n,
            }
        }
        None => SelfCheckKeys::PAPER,
    };
    answer_with(
        &a.common,
        &a.recipe,
        AnswerOptions {
            knobs: spec_knobs,
            seed: a.seed,
            selfcheck,
            overrides,
            dry_run: false,
            require_single_thread: true,
        },
    )
}

/// `[checks] present/absent` are hashed into the recipe but the self-check runs the constants of D40; a recipe
/// that says otherwise would be benchmarked as if it did not, so it is refused (F-TOOLB-02).
///
/// # Errors
/// [`BenchError::Recipe`] when the recipe's counts differ from `SELFCHECK_PRESENT` and `SELFCHECK_ABSENT`.
pub fn check_recipe_selfcheck(r: &ResolvedRecipe) -> Result<(), BenchError> {
    let want = (SELFCHECK_PRESENT, SELFCHECK_ABSENT);
    let got = (r.checks.present as usize, r.checks.absent as usize);
    if got == want {
        Ok(())
    } else {
        Err(BenchError::Recipe {
            message: format!(
                "{}: [checks] present/absent = {}/{}, but the self-check runs {}/{} keys (D40); the bench reads only the constants (override with --selfcheck-keys, which clears `contract`)",
                r.variant, got.0, got.1, want.0, want.1
            ),
        })
    }
}

/// The D70 gate band is the constant of the report; the recipe's `gate_band` must agree with it.
///
/// # Errors
/// [`BenchError::Recipe`] when they differ.
pub fn check_gate_band(sweep: &keyword_pir_recipe::recipe::ExpandSweep) -> Result<(), BenchError> {
    if (sweep.gate_band - crate::report::expansion::GATE_BAND).abs() > f64::EPSILON {
        return Err(BenchError::Recipe {
            message: format!(
                "expansion-figure: sweep.gate_band = {} but the report gates with {} (D70)",
                sweep.gate_band,
                crate::report::expansion::GATE_BAND
            ),
        });
    }
    Ok(())
}

/// What [`answer_with`] needs besides the common flags and the variant.
#[derive(Clone, Debug)]
pub struct AnswerOptions {
    /// Criterion tunables.
    pub knobs: ContractKnobs,
    /// A seed replacing the recipe's.
    pub seed: Option<u64>,
    /// Present and absent keys of the self-check.
    pub selfcheck: SelfCheckKeys,
    /// The overrides the caller applied, for `non_contract`.
    pub overrides: Vec<&'static str>,
    /// Plan and check without measuring.
    pub dry_run: bool,
    /// Refuse a run whose timed region is not single-threaded (off in unit tests, whose siblings share the process).
    pub require_single_thread: bool,
}

/// The body of [`answer`], with the dry-run and thread-check switches the unit tests need.
///
/// # Errors
/// As [`answer`].
pub fn answer_with(common: &Common, recipe: &str, opts: AnswerOptions) -> Result<(), BenchError> {
    let AnswerOptions {
        knobs,
        seed,
        selfcheck,
        overrides,
        dry_run,
        require_single_thread,
    } = opts;
    // Everything a row or a knob can be refused for is checked before the first allocation of the run.
    knobs.validate()?;
    if selfcheck.present == 0 {
        return Err(BenchError::InvalidArgs {
            what: "--selfcheck-keys must be at least 1".into(),
        });
    }
    let catalog = catalog_of(common)?;
    let variant = catalog.find(recipe)?;
    let scale = common.scale();
    let mut r = scale.apply(&variant.resolved)?;
    if selfcheck == SelfCheckKeys::PAPER {
        check_recipe_selfcheck(&r)?;
    }
    if let Some(s) = seed {
        // The recipe hash covers the seed source, so it follows.
        r.seed = Seed::from_u64(s);
        r.seed_source = format!("u64:{s}");
    }
    let scaled = scale.is_scaled();
    let results = common.results();
    let store = PinStore::new(&catalog, &results);
    let existing = store.lookup(&variant, &r)?;
    let in_recipe = PinStore::in_recipe(&variant, &r);
    if in_recipe && existing.is_none() && !common.allow_unpinned {
        return Err(BenchError::Unpinned {
            variant: variant.id.to_string(),
        });
    }
    let meta = RunMeta::from_env();
    let table = table_tag(&meta.table, &r, scaled)?;
    csv::check_meta(&meta, &table)?;
    csv::preflight(&results, Kind::Bench(Bench::Answer))?;
    let spec = AnswerSpec {
        meta: meta.clone(),
        table: table.clone(),
        dev: scaled,
        knobs,
        overrides,
        selfcheck,
        pins: existing.clone(),
        pins_in_recipe: in_recipe,
        max_mem_gb: max_mem(common)?,
        setup_threads: setup_threads()?,
        require_single_thread,
        dry_run,
    };
    println!("answer: {} (m = {}, table {table})", r.variant, r.store.m);
    let out = dispatch_or_err(&r, AnswerVisitor { spec })??;
    println!("answer: {}", out.summary);
    let contract = out.row.get("contract") == Some("1");
    match &out.measured {
        Some(m) if m.contract() => PaperSink::open(&results)?.append(&out.row, m)?,
        _ => PlainSink::open(&results, Kind::Bench(Bench::Answer))?.append(&out.row)?,
    }
    // After the append: a row that is refused leaves no pin behind.
    if existing.is_none() && !in_recipe {
        store.store(&variant, &r, &out.facts)?;
    }
    let mut run = RunRecord::new("answer", &meta, &r, &table, scaled);
    run.contract = contract;
    run.non_contract = reasons_of(std::iter::once(&out.row));
    run.threads_check = out.threads_check.as_str().to_string();
    if let Some((rows, omega)) = out.kernel {
        run.kernel_rows_per_pass = Some(rows);
        run.kernel_omega = Some(omega);
    }
    sidecar::record(
        &results,
        &meta,
        &r,
        pin_label(existing.is_some(), in_recipe),
        &table,
        contract,
        &run,
    )?;
    println!("answer: row appended to {}/answer.csv", results.display());
    Ok(())
}

// ---------------------------------------------------------------------------------------------------------
// setup
// ---------------------------------------------------------------------------------------------------------

/// The `setup` bench: wall-clock trials of Setup with their phases, one row per trial.
///
/// # Errors
/// Any [`BenchError`].
pub fn setup(a: &SetupArgs) -> Result<(), BenchError> {
    setup_with(a, true)
}

/// The body of [`setup`], with the switch of the CPU-time check of the timed Setup (off in unit tests, whose
/// sibling threads share the process).
///
/// # Errors
/// As [`setup`].
pub fn setup_with(a: &SetupArgs, check_threads: bool) -> Result<(), BenchError> {
    guard::refuse_debug_build(a.common.allow_debug)?;
    if a.trials == 0 {
        return Err(BenchError::InvalidArgs {
            what: "--trials must be at least 1".into(),
        });
    }
    let catalog = catalog_of(&a.common)?;
    let variant = catalog.find(&a.recipe)?;
    let scale = a.common.scale();
    let r = scale.apply(&variant.resolved)?;
    let scaled = scale.is_scaled();
    let results = a.common.results();
    let store = PinStore::new(&catalog, &results);
    let existing = store.lookup(&variant, &r)?;
    let in_recipe = PinStore::in_recipe(&variant, &r);
    if in_recipe && existing.is_none() && !a.common.allow_unpinned {
        return Err(BenchError::Unpinned {
            variant: variant.id.to_string(),
        });
    }
    let selfcheck = SelfCheckMode::from_arg(&a.selfcheck);
    let mut overrides = Vec::new();
    if a.common.allow_debug {
        overrides.push("allow-debug");
    }
    let meta = RunMeta::from_env();
    let table = table_tag(&meta.table, &r, scaled)?;
    csv::check_meta(&meta, &table)?;
    csv::preflight(&results, Kind::Bench(Bench::Setup))?;
    let spec = SetupSpec {
        meta: meta.clone(),
        table: table.clone(),
        dev: scaled,
        trials: a.trials,
        overrides,
        pins: existing.clone(),
        pins_in_recipe: in_recipe,
        max_mem_gb: max_mem(&a.common)?,
        selfcheck,
        check_threads,
    };
    println!(
        "setup: {} (m = {}, {} trials)",
        r.variant, r.store.m, a.trials
    );
    let out = dispatch_or_err(&r, SetupVisitor { spec })??;
    let contract = write_setup_rows(&results, &r.variant.to_string(), &out.rows)?;
    // After the append: a refused row leaves no pin behind.
    if existing.is_none() && !in_recipe {
        store.store(&variant, &r, &out.facts)?;
    }
    let mut run = RunRecord::new("setup", &meta, &r, &table, scaled);
    run.contract = contract;
    run.non_contract = reasons_of(out.rows.iter());
    run.threads_check = out.threads_check.as_str().to_string();
    run.other_s = Some(out.other_s.clone());
    sidecar::record(
        &results,
        &meta,
        &r,
        pin_label(existing.is_some(), in_recipe),
        &table,
        contract,
        &run,
    )
}

/// Write the rows of one setup run to `setup.csv`, after SETUP-DET: a non-deterministic setup leaves no row
/// behind (F-BENA-18). Returns whether every row met the contract.
///
/// # Errors
/// [`BenchError::Invariant`] from [`check_setup_det`]; the sink's errors.
pub fn write_setup_rows(
    results: &Path,
    variant: &str,
    rows: &[RowBuilder],
) -> Result<bool, BenchError> {
    let det = check_setup_det(variant, rows);
    println!("setup: DET (digests equal across trials): {}", det.is_ok());
    det?;
    let mut sink = PlainSink::open(results, Kind::Bench(Bench::Setup))?;
    let mut contract = true;
    for row in rows {
        contract &= row.get("contract") == Some("1");
        sink.append(row)?;
        println!(
            "setup: trial {}: total {} s (fit {}, place {}, solve {}, peel {}, hint {})",
            row.get("trial").unwrap_or("?"),
            row.get("total_s").unwrap_or("?"),
            row.get("fit_s").unwrap_or("?"),
            row.get("place_s").unwrap_or("?"),
            row.get("solve_s").unwrap_or("?"),
            row.get("peel_s").unwrap_or("?"),
            row.get("hint_s").unwrap_or("?"),
        );
    }
    // PLACE-SHARE = (fit + place) / total of the last trial (D70), for the console; the report derives it per cell.
    if let Some(last) = rows.last() {
        let f = |c: &str| {
            last.get(c)
                .and_then(|x| x.parse::<f64>().ok())
                .unwrap_or(0.0)
        };
        let total = f("total_s");
        if total > 0.0 {
            println!(
                "setup: PLACE-SHARE = {:.3}",
                (f("fit_s") + f("place_s")) / total
            );
        }
    }
    Ok(contract)
}

/// SETUP-DET: the `db_digest` and the `hint_digest` of every row equal those of the first.
///
/// `db_digest` is the digest of one untimed encode of the relaxed database for (config, store, seed), written
/// into every row of a run, so it is equal across the rows by construction and this comparison can only fail
/// for rows that were not made by one run. `hint_digest` is computed per trial from that trial's own public
/// parameters (which contain the hint `A * DB~`), so it is the determinism check of the timed trials: a trial
/// whose database or setup differs fails on it.
///
/// # Errors
/// [`BenchError::Invariant`] naming the column and the trial that differ.
pub fn check_setup_det(variant: &str, rows: &[RowBuilder]) -> Result<(), BenchError> {
    for col in ["db_digest", "hint_digest"] {
        let Some(first) = rows.first().and_then(|r| r.get(col)) else {
            continue;
        };
        for (i, row) in rows.iter().enumerate().skip(1) {
            if row.get(col) != Some(first) {
                return Err(BenchError::Invariant {
                    what: format!(
                        "{variant}: {col} of trial {} differs from trial 1 (SETUP-DET); no row was written",
                        i + 1
                    ),
                });
            }
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------------------
// params
// ---------------------------------------------------------------------------------------------------------

/// The `params` subcommand: plans only.
///
/// # Errors
/// Any [`BenchError`].
pub fn params(common: &Common, select: &Select) -> Result<(), BenchError> {
    let catalog = catalog_of(common)?;
    let scale = common.scale();
    let scaled = scale.is_scaled();
    let results = common.results();
    let store = PinStore::new(&catalog, &results);
    let meta = RunMeta::from_env();
    let mut sink = PlainSink::open(&results, Kind::Bench(Bench::Params))?;
    let mut failures = 0u32;
    for v in catalog.select(&select.selection())? {
        let r = scale.apply(&v.resolved)?;
        let pins = store.lookup(&v, &r)?;
        let visitor = ParamsVisitor {
            meta: meta.clone(),
            table: table_tag(&meta.table, &r, scaled)?,
            dev: scaled,
            pins,
        };
        match dispatch(&r, visitor) {
            Some(Ok(Ok((row, line)))) => {
                println!("{line}");
                sink.append(&row)?;
            }
            Some(Err(e)) if r.expect_failure.is_some() => {
                println!("{:<24} expected failure: {e}", r.variant.to_string());
            }
            Some(Ok(Err(e))) => {
                failures += 1;
                println!("{:<24} FAILED: {e}", r.variant.to_string());
            }
            Some(Err(e)) => {
                failures += 1;
                println!("{:<24} FAILED: {e}", r.variant.to_string());
            }
            None => println!("{:<24} (no typed arm)", r.variant.to_string()),
        }
    }
    if failures > 0 {
        return Err(BenchError::Invariant {
            what: format!("{failures} variants failed to plan"),
        });
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------------------
// pins
// ---------------------------------------------------------------------------------------------------------

/// What `pins` found.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct PinsReport {
    /// One line per variant.
    pub lines: Vec<String>,
    /// Variants whose pins differ from what the adapter fixes.
    pub drifted: usize,
    /// Variants verify-only found unpinned.
    pub unpinned: usize,
    /// Variants that fail as their recipe expects (`expect_failure`): listed, not pinned.
    pub expected_failures: usize,
}

/// The `pins` subcommand. Returns the report; the caller exits 3 if `drifted > 0`.
///
/// # Errors
/// Any [`BenchError`] other than drift (drift is reported, so every variant is visited).
pub fn pins(common: &Common, select: &Select, mode: PinMode) -> Result<PinsReport, BenchError> {
    let catalog = catalog_of(common)?;
    let scale = common.scale();
    let results = common.results();
    let store = PinStore::new(&catalog, &results);
    let mut report = PinsReport::default();
    for v in catalog.select(&select.selection())? {
        let r = scale.apply(&v.resolved)?;
        let probe = match dispatch_or_err(&r, ProbeVisitor).and_then(|p| p) {
            Ok(probe) => probe,
            // A recipe that is expected to fail (D113) is reported, like `params` does, and the selection goes on.
            Err(BenchError::ExpectedFailure { code, message }) => {
                let line = format!("{}: expected failure {code}: {message}", v.id);
                println!("{line}");
                report.lines.push(line);
                report.expected_failures += 1;
                continue;
            }
            Err(e) if r.expect_failure.is_some() => {
                let line = format!(
                    "{}: expected failure {}: {e}",
                    v.id,
                    r.expect_failure.as_deref().unwrap_or_default()
                );
                println!("{line}");
                report.lines.push(line);
                report.expected_failures += 1;
                continue;
            }
            Err(e) => return Err(e),
        };
        let facts = PinFacts::from_probe(&probe);
        let status = store.apply(&v, &r, &facts, mode)?;
        let place = if PinStore::in_recipe(&v, &r) {
            "recipe"
        } else {
            "dev cache"
        };
        let line = match &status {
            PinStatus::Written => format!("{}: pins written ({place})", v.id),
            PinStatus::Ok => format!("{}: ok", v.id),
            PinStatus::Unpinned => {
                report.unpinned += 1;
                format!("{}: UNPINNED", v.id)
            }
            PinStatus::Drift(d) => {
                report.drifted += 1;
                format!("{}: DRIFT {}", v.id, d.join("; "))
            }
        };
        println!("{line}");
        report.lines.push(line);
    }
    Ok(report)
}

// ---------------------------------------------------------------------------------------------------------
// expand and appb
// ---------------------------------------------------------------------------------------------------------

fn sweep_recipe(c: &Catalog, base: &str) -> Result<(ResolvedRecipe, Sweep), BenchError> {
    let sweep = c.sweep(base)?;
    let v: Variant = c.find(base)?;
    Ok((v.resolved, sweep))
}

/// Arguments of [`expand`] after defaults are applied.
#[derive(Debug, Clone)]
pub struct ExpandRun {
    /// The study.
    pub study: expand::Study,
    /// Lane counts.
    pub lanes: Vec<u32>,
    /// Seeds.
    pub seeds: Vec<u64>,
    /// Layouts.
    pub variants: Vec<expand::Variant>,
    /// Workers.
    pub jobs: u32,
}

/// The study knobs of the `expand` subcommand; `None` and empty slices take the recipe's own grid.
#[derive(Clone, Copy, Debug)]
pub struct ExpandKnobs<'a> {
    /// Ribbon band width `beta`.
    pub beta: u32,
    /// Interleaving factor `eta`.
    pub eta: Option<u32>,
    /// Lane counts to study.
    pub lanes: &'a [u32],
    /// The seed list (`1,2` or `1..5`).
    pub seeds: Option<&'a str>,
    /// The layouts to study (`any-lane`, `hash-lane`).
    pub variants: &'a [String],
    /// Worker threads of the study.
    pub jobs: Option<u32>,
}

/// The `expand` subcommand.
///
/// # Errors
/// Any [`BenchError`].
pub fn expand_cmd(common: &Common, knobs: &ExpandKnobs<'_>) -> Result<Vec<RowBuilder>, BenchError> {
    let ExpandKnobs {
        beta,
        eta,
        lanes,
        seeds,
        variants,
        jobs,
    } = *knobs;
    let catalog = catalog_of(common)?;
    let (recipe, sweep) = sweep_recipe(&catalog, "expansion-figure")?;
    let Sweep::Expand(es) = sweep else {
        return Err(BenchError::InvalidArgs {
            what: "expansion-figure is not an expand sweep".into(),
        });
    };
    check_gate_band(&es)?;
    let m = common
        .m
        .unwrap_or(if common.dev { 16_384 } else { recipe.store.m });
    let lanes = if !lanes.is_empty() {
        lanes.to_vec()
    } else if common.dev {
        vec![1, 4, 16]
    } else {
        es.lanes.clone()
    };
    let seeds = match seeds {
        Some(s) => parse_seeds(s)?,
        None if common.dev => vec![1, 2],
        None => es.seeds.clone(),
    };
    let jobs = jobs.unwrap_or(if common.dev { 2 } else { es.jobs });
    let variants: Result<Vec<_>, _> = variants.iter().map(|v| expand::Variant::parse(v)).collect();
    let run = ExpandRun {
        study: expand::Study {
            m,
            beta,
            eta: eta.unwrap_or(es.eta),
        },
        lanes,
        seeds,
        variants: variants?,
        jobs,
    };
    let meta = RunMeta::from_env();
    let recipe_beta = recipe
        .adapter
        .as_ref()
        .and_then(|e| e.param("beta"))
        .and_then(keyword_pir_recipe::Value::as_int);
    let canonical = expand_is_canonical(&es, recipe_beta, &run);
    let table = study_table(common.dev, m, recipe.store.m, canonical).to_string();
    let list = expand::jobs_for(&run.lanes, &run.seeds, &run.variants);
    println!(
        "expand: m = {m}, beta = {beta}, eta = {}, {} jobs on {} workers",
        run.study.eta,
        list.len(),
        run.jobs
    );
    csv::check_meta(&meta, &table)?;
    csv::preflight(&common.results(), Kind::Bench(Bench::Expansion))?;
    let outcomes = expand::run(&list, &run.study, run.jobs)?;
    let rows: Vec<RowBuilder> = outcomes
        .iter()
        .map(|o| expand::row_of(o, &run.study, run.jobs, &meta, &recipe, &table))
        .collect::<Result<_, _>>()?;
    let mut sink = PlainSink::open(&common.results(), Kind::Bench(Bench::Expansion))?;
    for r in &rows {
        sink.append(r)?;
    }
    Ok(rows)
}

/// The `table` tag of a sweep row (`expand`, `appb`): `exp` only for the sweep recipe's own study, `dev` for
/// everything else. A study is the recipe's when `--dev` is off, the key count is the recipe's (passing `--m`
/// equal to `store.m`, as the paper step does, stays `exp`) and every study parameter (`canonical`) is the
/// recipe's. The report keeps only the latest `exp` run per group, so a study with another beta, eta, arity,
/// lane grid, seed set or layout set must never carry the tag (F-BENA-03).
fn study_table(dev: bool, m: u64, recipe_m: u64, canonical: bool) -> &'static str {
    if dev || m != recipe_m || !canonical {
        "dev"
    } else {
        "exp"
    }
}

/// True if `a` and `b` hold the same values, whatever their order or repeats.
fn same_set<T: Ord + Clone>(a: &[T], b: &[T]) -> bool {
    let norm = |x: &[T]| {
        let mut v = x.to_vec();
        v.sort();
        v.dedup();
        v
    };
    norm(a) == norm(b)
}

/// True if `run` is the expansion recipe's own study: its band width, window, lane grid, seeds and layouts.
/// `single` is implied at `L = 1` (D70) and is not a layout choice.
fn expand_is_canonical(
    es: &keyword_pir_recipe::recipe::ExpandSweep,
    beta: Option<i64>,
    run: &ExpandRun,
) -> bool {
    let layouts = |v: &[expand::Variant]| -> Vec<&'static str> {
        v.iter()
            .filter(|v| **v != expand::Variant::Single)
            .map(|v| v.name())
            .collect()
    };
    let recipe_layouts: Vec<expand::Variant> = es
        .policies
        .iter()
        .filter_map(|p| expand::Variant::parse(p).ok())
        .collect();
    beta == Some(i64::from(run.study.beta))
        && run.study.eta == es.eta
        && same_set(&run.lanes, &es.lanes)
        && same_set(&run.seeds, &es.seeds)
        && same_set(&layouts(&run.variants), &layouts(&recipe_layouts))
}

/// The `appb` subcommand.
///
/// # Errors
/// Any [`BenchError`].
pub fn appb_cmd(
    common: &Common,
    lanes: &[u32],
    seeds: Option<&str>,
    arity: Option<u32>,
) -> Result<Vec<RowBuilder>, BenchError> {
    let catalog = catalog_of(common)?;
    let (recipe, sweep) = sweep_recipe(&catalog, "appb-servable")?;
    let Sweep::Appb(ap) = sweep else {
        return Err(BenchError::InvalidArgs {
            what: "appb-servable is not an appb sweep".into(),
        });
    };
    let m = common
        .m
        .unwrap_or(if common.dev { 20_000 } else { recipe.store.m });
    let lanes = if !lanes.is_empty() {
        lanes.to_vec()
    } else if common.dev {
        vec![7]
    } else {
        ap.lanes.clone()
    };
    let seeds = match seeds {
        Some(s) => parse_seeds(s)?,
        None if common.dev => vec![1],
        None => ap.seeds.clone(),
    };
    let arity = match arity {
        Some(a) => a,
        None => recipe
            .adapter
            .as_ref()
            .and_then(|e| e.param("arity"))
            .and_then(keyword_pir_recipe::Value::as_int)
            .and_then(|a| u32::try_from(a).ok())
            .unwrap_or(3),
    };
    let meta = RunMeta::from_env();
    let recipe_arity = recipe
        .adapter
        .as_ref()
        .and_then(|e| e.param("arity"))
        .and_then(keyword_pir_recipe::Value::as_int)
        .and_then(|a| u32::try_from(a).ok());
    let canonical =
        recipe_arity == Some(arity) && same_set(&lanes, &ap.lanes) && same_set(&seeds, &ap.seeds);
    let table = study_table(common.dev, m, recipe.store.m, canonical);
    csv::check_meta(&meta, table)?;
    csv::preflight(&common.results(), Kind::Appb)?;
    let rows = appb::run(m, arity, &lanes, &seeds, &meta, &recipe, table)?;
    let mut sink = PlainSink::open(&common.results(), Kind::Appb)?;
    for r in &rows {
        sink.append(r)?;
    }
    Ok(rows)
}

// ---------------------------------------------------------------------------------------------------------
// kernel_parity
// ---------------------------------------------------------------------------------------------------------

/// The `kernel_parity` bench (manual gate, author's machine): the typed Sigma_lane `answer` against the PIR's
/// own `answer` on the same database and query, both under the Criterion contract.
///
/// # Errors
/// Any [`BenchError`]; [`BenchError::InvalidArgs`] for a recipe that is not a linear construction.
pub fn kernel_parity(a: &ParityArgs) -> Result<(), BenchError> {
    guard::refuse_debug_build(a.common.allow_debug)?;
    let knobs = ContractKnobs {
        sample_size: a.knobs.samples,
        warmup_secs: a.knobs.warmup_secs,
        measurement_secs: a.knobs.measurement_secs,
    };
    knobs.validate()?;
    let catalog = catalog_of(&a.common)?;
    let variant = catalog.find(&a.recipe)?;
    let r = a.common.scale().apply(&variant.resolved)?;
    let max_mem_gb = max_mem(&a.common)?;
    let out = dispatch_or_err(
        &r,
        crate::parity::ParityVisitor {
            knobs,
            max_mem_gb,
            setup_threads: setup_threads()?,
        },
    )??;
    println!("{out}");
    Ok(())
}

/// Where a sweep driver writes, for messages.
#[must_use]
pub fn csv_path(dir: &Path, kind: Kind) -> std::path::PathBuf {
    dir.join(format!("{}.csv", kind.name()))
}

#[cfg(test)]
mod tests {
    use super::{parse_setup_threads, study_table};

    #[test]
    fn the_setup_thread_variable_is_a_count_or_an_error() {
        assert_eq!(parse_setup_threads(Some("1")).unwrap(), 1);
        assert_eq!(parse_setup_threads(Some(" 4 ")).unwrap(), 4);
        let default = parse_setup_threads(None).unwrap();
        assert!((1..=8).contains(&default));
        assert_eq!(parse_setup_threads(Some("")).unwrap(), default);
        for bad in ["0", "-1", "two", "1.5"] {
            assert!(parse_setup_threads(Some(bad)).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_sweep_at_the_recipe_key_count_is_exp_even_when_m_is_passed() {
        assert_eq!(study_table(false, 1_000_000, 1_000_000, true), "exp");
        assert_eq!(study_table(false, 16_384, 1_000_000, true), "dev");
        assert_eq!(study_table(true, 1_000_000, 1_000_000, true), "dev");
        assert_eq!(study_table(false, 1_000_000, 1_000_000, false), "dev");
    }
}

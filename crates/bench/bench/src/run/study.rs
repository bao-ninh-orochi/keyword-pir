//! The `expand` and `appb` study drivers.

use super::*;
use crate::appb;
use crate::catalog::{Catalog, Variant};
use crate::cli::{Common, parse_seeds};
use crate::csv::{self, Kind, PlainSink, RowBuilder};
use crate::env::RunMeta;
use crate::error::BenchError;
use crate::expand;
use keyword_pir_recipe::result::Bench;
use keyword_pir_recipe::{ResolvedRecipe, Sweep};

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
pub(super) fn study_table(dev: bool, m: u64, recipe_m: u64, canonical: bool) -> &'static str {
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

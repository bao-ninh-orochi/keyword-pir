//! Pin judgement, the cost map and the JSON sidecar of a run.

use super::job::*;
use crate::args::MAX_RUN_M;
use crate::explain::group;
use crate::target::{is_insecure, resolve_variant};
use crate::{Ctx, Failure, provenance};
use keyword_pir_core::CostReport;
use keyword_pir_recipe::result::{
    ChecksInfo, CostInfo, DriftEntry, Execution, RESULT_SCHEMA, RecipeRef, ResolvedInfo,
    ResultKind, ResultSidecar, Scalar, ShapeInfo, StoreRef, Timing,
};
use keyword_pir_recipe::{DeltaTarget, PinTable, ResolvedRecipe};
use keyword_pir_zoo::PinFacts;
use std::collections::BTreeMap;
use std::fmt::Write as _;

pub(super) fn prepare(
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

pub(super) fn pin_status(ctx: &Ctx, r: &ResolvedRecipe, built: &CostReport) -> (String, bool) {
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

pub(super) fn secs(ns: u64) -> String {
    // Nanosecond counts of a run are far below 2^53.
    let s = ns as f64 / 1e9;
    format!("{s:.3} s")
}

pub(super) fn mean_ms(v: &[u64]) -> f64 {
    if v.is_empty() {
        return 0.0;
    }
    // See `secs`.
    let m = v.iter().sum::<u64>() as f64 / v.len() as f64 / 1e6;
    m
}

pub(super) fn stats(v: &[u64]) -> (f64, f64, f64, f64) {
    if v.is_empty() {
        return (0.0, 0.0, 0.0, 0.0);
    }
    let xs: Vec<f64> = v.iter().map(|x| *x as f64).collect();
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

pub(super) fn cost_map(c: &CostReport) -> BTreeMap<String, Scalar> {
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
    // Only a client-keyed PIR (`Caps::CLIENT_KEYS`, D144) has an upload; run.json of the others is unchanged.
    if c.upload_bytes > 0 {
        m.insert("upload_bytes".into(), scalar_u(c.upload_bytes));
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

pub(super) fn catalogue_hash(ctx: &Ctx) -> String {
    use sha2::{Digest, Sha256};
    let text = crate::docs::catalogue_markdown(&ctx.reg);
    let d = Sha256::digest(text.as_bytes());
    let mut s = String::from("sha256:");
    for b in &d {
        let _ = write!(s, "{b:02x}");
    }
    s
}

pub(super) fn sidecar(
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

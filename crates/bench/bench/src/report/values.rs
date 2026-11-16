//! The value of every ID from the selected data (`docs/paper-numbers.md`).
//!
//! [`compute`] returns, for each ID it can compute, the printed text in plain
//! digits (no LaTeX), formatted by [`super::print`] so that it is directly
//! comparable with the *current* string of [`super::ids`]. An ID whose inputs were
//! not run is simply absent. Nothing is invented: a ratio needs both of its rows,
//! and a value the data does not carry (no `m`, no `params` row) is absent.

use super::csv::{Rec, RecExt};
use super::drift::DriftTable;
use super::expansion::ExpSummary;
use super::model::{
    self, Model, PHASE_ROWS, SIZES, SetupModel, Vals, phase_field, t2_field, t3_field, t4_field,
    t5_field,
};
use super::print;
use super::select::{Cell, Selection};
use std::collections::BTreeMap;

/// Everything the values are computed from.
#[derive(Debug)]
pub struct Ctx<'a> {
    /// The selected answer rows.
    pub sel: &'a Selection,
    /// Tables II to IV as printed.
    pub m: &'a Model,
    /// The selected setup rows.
    pub setup: &'a Selection,
    /// Table V as printed.
    pub sm: &'a SetupModel,
    /// Analytic rows.
    pub params: &'a Selection,
    /// The expansion study.
    pub exp: &'a ExpSummary,
    /// `appb.csv` rows.
    pub appb: &'a [Rec],
    /// The drift table.
    pub drift: &'a DriftTable,
}

type Out = BTreeMap<String, String>;

impl Ctx<'_> {
    /// A cell of the analytic rows, else of the answer rows.
    fn p(&self, variant: &str) -> Option<&Cell> {
        self.params.get(variant).or_else(|| self.sel.get(variant))
    }

    /// The complete values of a row at `SIZES[i]`.
    fn v(&self, id: &str, i: usize) -> Option<&Vals> {
        self.m.v(id, i)
    }
}

fn put(out: &mut Out, id: &str, v: Option<String>) {
    if let Some(v) = v {
        out.insert(id.to_string(), v);
    }
}

fn ratio(a: Option<f64>, b: Option<f64>) -> Option<f64> {
    match (a, b) {
        (Some(a), Some(b)) if b != 0.0 => Some(a / b),
        _ => None,
    }
}

/// `f(0)` and `f(1)` (the two value sizes), joined with `, `.
fn both(f: impl Fn(usize) -> Option<String>) -> Option<String> {
    Some(format!("{}, {}", f(0)?, f(1)?))
}

/// `x / y` of a value of two rows at one size.
fn ratio_at(
    c: &Ctx<'_>,
    num: &str,
    den: &str,
    i: usize,
    get: impl Fn(&Vals) -> f64,
) -> Option<f64> {
    ratio(c.v(num, i).map(&get), c.v(den, i).map(&get))
}

fn min_max(xs: &[f64]) -> Option<(f64, f64)> {
    if xs.is_empty() {
        return None;
    }
    Some((
        xs.iter().copied().fold(f64::INFINITY, f64::min),
        xs.iter().copied().fold(f64::NEG_INFINITY, f64::max),
    ))
}

fn range_with(xs: &[f64], f: impl Fn(f64) -> String) -> Option<String> {
    let (lo, hi) = min_max(xs)?;
    Some(print::range(&f(lo), &f(hi)))
}

/// Compute every value.
pub fn compute(c: &Ctx<'_>) -> Out {
    let mut out = Out::new();
    constants(c, &mut out);
    tables(c, &mut out);
    steps(c, &mut out);
    sota(c, &mut out);
    expansion(c, &mut out);
    appb(c, &mut out);
    setup(c, &mut out);
    for r in &c.drift.rows {
        let text = match (r.measure, r.quantity) {
            (Some(m), "TIME") => Some(format!("{m:.3}")),
            (Some(m), _) => Some(format!("{:+.2} %", 100.0 * m)),
            (None, _) => None,
        };
        put(&mut out, &r.id, text);
    }
    out
}

fn constants(c: &Ctx<'_>, out: &mut Out) {
    let ls256 = c.p("lanepir-s@256");
    let ls1k = c.p("lanepir-s@1024");
    let lf256 = c.p("lanepir-f@256");
    put(
        out,
        "S-M",
        ls256.and_then(|x| x.u("m")).map(|m| {
            if m == 1_000_000 {
                "10^6".to_string()
            } else {
                m.to_string()
            }
        }),
    );
    let mut sizes: Vec<u64> = [
        "lanepir-s@256",
        "lanepir-s@1024",
        "lanepir-f@256",
        "lanepir-f@1024",
    ]
    .iter()
    .filter_map(|v| c.p(v).and_then(|x| x.u("value_bytes")))
    .collect();
    sizes.sort_unstable();
    sizes.dedup();
    if !sizes.is_empty() {
        put(
            out,
            "S-VAL",
            Some(
                sizes
                    .iter()
                    .map(u64::to_string)
                    .collect::<Vec<_>>()
                    .join(", "),
            ),
        );
    }
    put(
        out,
        "S-N-SQ",
        ls256.and_then(|x| x.u("n")).map(|n| n.to_string()),
    );
    put(
        out,
        "S-N-TALL",
        lf256.and_then(|x| x.u("n")).map(|n| n.to_string()),
    );
    // The distinct kappa of the selected rows, ascending.
    let mut kappas: Vec<u64> = c.sel.cells.values().filter_map(|x| x.u("kappa")).collect();
    kappas.sort_unstable();
    kappas.dedup();
    if !kappas.is_empty() {
        put(
            out,
            "S-KAPPA",
            Some(
                kappas
                    .iter()
                    .map(u64::to_string)
                    .collect::<Vec<_>>()
                    .join(", "),
            ),
        );
    }
    put(
        out,
        "S-SIGMA",
        ls256.and_then(|x| x.f("sigma")).map(|s| format!("{s:.1}")),
    );
    put(
        out,
        "S-BETA",
        ls256.and_then(|x| x.u("beta")).map(|v| v.to_string()),
    );
    put(
        out,
        "S-ETA",
        ls256.and_then(|x| x.u("eta")).map(|v| v.to_string()),
    );
    put(
        out,
        "S-F",
        ls256.and_then(|x| x.u("f")).map(|v| v.to_string()),
    );
    put(
        out,
        "S-W-256",
        ls256.and_then(|x| x.u("w")).map(|v| v.to_string()),
    );
    put(
        out,
        "S-W-1K",
        ls1k.and_then(|x| x.u("w")).map(|v| v.to_string()),
    );
    let lanes = |v: &str| {
        c.sel
            .get(v)
            .and_then(|x| x.u("lanes"))
            .map(|v| v.to_string())
    };
    put(out, "S-L-S256", lanes("lanepir-s@256"));
    put(out, "S-L-S1K", lanes("lanepir-s@1024"));
    put(out, "S-L-F", lanes("lanepir-f@256"));
    let lane_cells: Vec<&Cell> = [
        "lanepir-s@256",
        "lanepir-s@1024",
        "lanepir-f@256",
        "lanepir-f@1024",
    ]
    .iter()
    .filter_map(|v| c.p(v))
    .collect();
    let worst = |cols: &[&str]| -> Option<f64> {
        let xs: Vec<f64> = lane_cells
            .iter()
            .flat_map(|x| cols.iter().filter_map(|col| x.f(col)))
            .collect();
        xs.iter().copied().reduce(f64::max)
    };
    if let Some(w) = worst(&["log2_delta_pi"]) {
        put(
            out,
            "S-DLIN",
            Some(if w <= -40.0 {
                "below 2^-40".to_string()
            } else {
                format!("NOT below 2^-40 (worst {w:.1})")
            }),
        );
    }
    put(
        out,
        "S-FPTERM",
        worst(&["log2_fp_present", "log2_fp_absent"]).map(|w| format!("{w:.1}")),
    );
    put(
        out,
        "S-E-BFF",
        c.sel
            .get("kpir-kvs-s@256,d3")
            .and_then(|k| k.f("expansion"))
            .map(print::expansion),
    );
    let rho = |i: usize, id: &str| c.v(id, i).map(|v| v.rho.to_string());
    put(out, "S-RHO-S256", rho(0, "LANE-S"));
    put(out, "S-RHO-S1K", rho(1, "LANE-S"));
    put(out, "S-RHO-F", rho(0, "LANE-F"));
    put(
        out,
        "S-PPR",
        c.sel
            .get("lanepir-s@256")
            .and_then(|x| x.u("public_bytes"))
            .map(|v| format!("{v} B")),
    );
    put(
        out,
        "S-NRUNS",
        c.sel
            .get("lanepir-s@256")
            .and_then(|x| x.u("sample_size"))
            .map(|v| v.to_string()),
    );
    put(
        out,
        "S-CHECK",
        c.sel
            .get("lanepir-s@256")
            .and_then(|x| x.u("selfcheck_absent"))
            .map(|v| v.to_string()),
    );
    // Spread of the timed runs: the worst mean-to-median gap and the worst relative sd.
    let rel = |num: &dyn Fn(&Cell) -> Option<f64>| -> Option<f64> {
        c.sel.cells.values().filter_map(num).reduce(f64::max)
    };
    let gap = rel(&|x| {
        let (m, med) = (x.f("answer_mean_ns")?, x.f("answer_median_ns")?);
        ratio(Some((m - med).abs()), Some(med))
    });
    put(out, "S-MEDIAN", gap.map(|g| print::percent1(100.0 * g)));
    let rsd = rel(&|x| ratio(x.f("answer_stddev_ns"), x.f("answer_mean_ns")));
    put(out, "S-RSD", rsd.map(|g| print::percent1(100.0 * g)));
}

fn tables(c: &Ctx<'_>, out: &mut Out) {
    for r in &c.m.rows {
        let id = r.def.id;
        for f in ["Q", "A", "E", "WORK", "QRY", "ANS", "HINT", "T256", "T1K"] {
            put(out, &format!("T2-{id}-{f}"), t2_field(r, f));
        }
        for f in ["QRY", "ANS", "HINT", "E", "WORK", "TIME"] {
            put(out, &format!("T3-{id}-{f}"), t3_field(r, f));
        }
        for (i, size) in ["256", "1K"].iter().enumerate() {
            for f in ["KAPPA", "W", "N", "E", "DL", "RHO", "OMEGA", "DELTA"] {
                put(out, &format!("T4-{id}-{size}-{f}"), t4_field(r, i, f));
            }
        }
    }
    for r in &c.sm.rows {
        let id = r.def.id;
        for (i, size) in ["256", "1K"].iter().enumerate() {
            for f in ["TOTAL", "SD", "HINT"] {
                put(out, &format!("T5-{id}-{size}-{f}"), t5_field(r, i, f));
            }
        }
    }
    for (key, id, size) in PHASE_ROWS {
        if let Some(s) = c.sm.s(id, size) {
            for f in ["SEARCH", "PLACE", "SOLVE", "HINT", "OTHER"] {
                put(out, &format!("PH-{key}-{f}"), phase_field(s, f));
            }
        }
    }
}

fn steps(c: &Ctx<'_>, out: &mut Out) {
    // The time that the BFF with d = 3 saves: kvs over part, per shape and size.
    let gen_over_part = |shape: &str, i: usize| {
        ratio_at(
            c,
            &format!("KVS-{shape}"),
            &format!("PART-{shape}"),
            i,
            |v| v.time_ms,
        )
    };
    let mut devs = Vec::new();
    for key in ["S", "F"] {
        let shape = key;
        for (i, size) in ["256", "1K"].iter().enumerate() {
            let r = gen_over_part(shape, i);
            put(
                out,
                &format!("GEN-OVER-PART-{key}{size}"),
                r.map(print::ratio2),
            );
            if let Some(r) = r {
                devs.push((format!("{key}{size}"), 100.0 * (r / 3.0 - 1.0)));
            }
        }
    }
    // The paper: within 1.4 percent of d except FrodoPIR at 256 B.
    let others: Vec<f64> = devs
        .iter()
        .filter(|(k, _)| k != "F256")
        .map(|(_, d)| d.abs())
        .collect();
    put(
        out,
        "WITHIN-D",
        others.iter().copied().reduce(f64::max).map(print::percent1),
    );
    put(
        out,
        "F256-ABOVE-D",
        devs.iter()
            .find(|(k, _)| k == "F256")
            .map(|(_, d)| print::int(*d)),
    );
    put(
        out,
        "QSHRINK-S",
        ratio_at(c, "KVS-S", "PART-S", 0, |v| v.qry_kb).map(print::ratio2),
    );
    put(
        out,
        "QSHRINK-F",
        ratio_at(c, "KVS-F", "PART-F", 0, |v| v.qry_kb).map(print::ratio2),
    );
    if let (Some(s), Some(f)) = (
        ratio_at(c, "PART-S", "KVS-S", 0, |v| v.hint_mb),
        ratio_at(c, "PART-F", "KVS-F", 0, |v| v.hint_mb),
    ) {
        put(
            out,
            "HINT-GROW",
            Some(format!("{}, {}", print::ratio2(s), print::ratio2(f))),
        );
    }
    if let (Some(h), Some(p)) = (c.v("HOM-F", 0), c.v("PART-F", 0)) {
        put(
            out,
            "HOM-ANS",
            Some(format!(
                "{} against {}",
                print::size(h.ans_kb),
                print::size(p.ans_kb)
            )),
        );
        put(
            out,
            "HOM-SLOWER",
            Some(print::percent1(100.0 * (h.time_ms / p.time_ms - 1.0))),
        );
        put(out, "HOM-AGG", h.agg_ns.map(|a| format!("{:.2}", a / 1e3)));
    }
    put(
        out,
        "LANE-S-WORK",
        ratio_at(c, "KVS-S", "LANE-S", 0, |v| v.work_m).map(print::ratio2),
    );
    let comm = |v: &Vals| v.qry_kb + v.ans_kb;
    put(
        out,
        "LANE-S-COMM",
        ratio_at(c, "KVS-S", "LANE-S", 0, comm).map(print::ratio2),
    );
    put(
        out,
        "LANE-S-TIME",
        both(|i| ratio_at(c, "LANE-S", "KVS-S", i, |v| v.time_ms).map(print::percent_less1)),
    );
    put(
        out,
        "LANE-F-QRY",
        ratio_at(c, "CHL-F", "LANE-F", 0, |v| v.qry_kb).map(print::ratio2),
    );
    if let (Some(l), Some(e)) = (
        c.v("LANE-F", 0).and_then(|v| v.lanes),
        ratio_at(c, "CHL-F", "LANE-F", 0, |v| v.e),
    ) {
        put(
            out,
            "LANE-F-QRY-SPLIT",
            Some(format!("{l}, {}", print::ratio2(e))),
        );
    }
    if let (Some(a), Some(h)) = (
        ratio_at(c, "LANE-F", "CHL-F", 0, |v| v.ans_kb),
        ratio_at(c, "LANE-F", "CHL-F", 0, |v| v.hint_mb),
    ) {
        put(
            out,
            "LANE-F-ANS-HINT",
            Some(format!(
                "{}, {}",
                print::multiplier(a),
                print::multiplier(h)
            )),
        );
    }
}

fn sota(c: &Ctx<'_>, out: &mut Out) {
    let e = |id: &str, i: usize| c.v(id, i).map(|v| print::expansion(v.e));
    if let (Some(a), Some(b), Some(x), Some(y)) = (
        e("INDEX-S", 0),
        e("INDEX-S", 1),
        e("LANE-S", 0),
        e("LANE-S", 1),
    ) {
        let lane = if x == y { x } else { format!("{x}, {y}") };
        put(out, "KPI-E", Some(format!("{a}, {b} against {lane}")));
    }
    let work = |v: &Vals| v.work_m;
    let time = |v: &Vals| v.time_ms;
    let hint = |v: &Vals| v.hint_mb;
    let pair2 = |num: &str, den: &str, get: &dyn Fn(&Vals) -> f64, f: &dyn Fn(f64) -> String| {
        both(|i| ratio_at(c, num, den, i, get).map(f))
    };
    put(
        out,
        "KPI-WORK",
        pair2("INDEX-S", "LANE-S", &work, &print::ratio2),
    );
    put(
        out,
        "KPI-TIME",
        both(|i| ratio_at(c, "LANE-S", "INDEX-S", i, time).map(print::percent_less1)),
    );
    put(
        out,
        "KPI-HINT",
        both(|i| ratio_at(c, "LANE-S", "INDEX-S", i, hint).map(print::percent_less1)),
    );
    put(
        out,
        "HASH-WORK",
        pair2("HASH-S", "LANE-S", &work, &print::ratio2),
    );
    put(
        out,
        "HASH-TIME",
        both(|i| ratio_at(c, "LANE-S", "HASH-S", i, time).map(print::percent_less1)),
    );
    let comm = |v: &Vals| v.qry_kb + v.ans_kb;
    put(
        out,
        "RISE-COMM",
        ratio_at(c, "RISE-S", "LANE-S", 0, comm).map(print::ratio2),
    );
    put(
        out,
        "RISE-HINT",
        ratio_at(c, "RISE-S", "LANE-S", 0, hint).map(print::ratio2),
    );
    put(
        out,
        "RISE-WORK",
        ratio_at(c, "RISE-S", "LANE-S", 0, work).map(print::ratio2),
    );
    put(
        out,
        "RISE-TIME",
        both(|i| ratio_at(c, "LANE-S", "RISE-S", i, time).map(print::percent_less1)),
    );
    put(
        out,
        "CHL-WORK",
        pair2("LANE-F", "CHL-F", &work, &print::ratio2),
    );
    put(
        out,
        "CHL-TIME",
        both(|i| ratio_at(c, "LANE-F", "CHL-F", i, time).map(print::percent_less1)),
    );
    put(
        out,
        "PART-TIME",
        both(|i| ratio_at(c, "LANE-F", "PART-F", i, time).map(print::percent_less1)),
    );
    put(
        out,
        "RISEF-QRY",
        ratio_at(c, "RISE-F", "LANE-F", 0, |v| v.qry_kb).map(print::ratio2),
    );
    put(
        out,
        "RISEF-WORK",
        ratio_at(c, "RISE-F", "LANE-F", 0, work).map(print::ratio2),
    );
    put(
        out,
        "RISEF-TIME",
        both(|i| ratio_at(c, "LANE-F", "RISE-F", i, time).map(print::percent_less1)),
    );
    put(
        out,
        "HASHF-HINT",
        ratio_at(c, "HASH-F", "LANE-F", 0, hint).map(print::multiplier),
    );
    put(
        out,
        "HASHF-WORK",
        pair2("HASH-F", "LANE-F", &work, &print::ratio2),
    );
    put(
        out,
        "HASHF-TIME",
        both(|i| ratio_at(c, "LANE-F", "HASH-F", i, time).map(print::percent_less1)),
    );
    put(out, "MAP-KPI", model::map_kb(c.m).map(print::size));
    if let (Some(a), Some(b)) = (c.v("LANE-S", 1), c.v("INDEX-S", 1)) {
        put(out, "ROWS-S1K", Some(format!("{}, {}", a.rho, b.rho)));
        #[allow(clippy::cast_precision_loss)]
        put(
            out,
            "QRY-LONGER",
            Some(print::percent1(100.0 * (a.rho as f64 / b.rho as f64 - 1.0))),
        );
    }
    // The client multiplies s*A and s*H: n * (rho + omega) per query; the layout over LanePIR-F.
    #[allow(clippy::cast_precision_loss)]
    let n_rows = |id: &str| c.v(id, 0).map(|v| (v.rho + v.omega) as f64);
    put(
        out,
        "CLIENT-RATIO",
        ratio(n_rows("CHL-F"), n_rows("LANE-F")).map(print::multiplier),
    );
}

#[allow(clippy::too_many_lines)]
fn expansion(c: &Ctx<'_>, out: &mut Out) {
    for r in &c.exp.rows {
        let tag = match r.variant.as_str() {
            "any-lane" => "ANY",
            "hash-lane" => "HASH",
            _ => "SINGLE",
        };
        for (suffix, x) in [("MEAN", r.e_mean), ("MIN", r.e_min), ("MAX", r.e_max)] {
            out.insert(
                format!("EXP-{tag}-L{}-{suffix}", r.lanes),
                format!("{x:.6}"),
            );
        }
    }
    put(
        out,
        "ONE-RIBBON",
        c.exp.get("any-lane", 1).map(|r| print::expansion(r.e_mean)),
    );
    put(
        out,
        "ANY-RANGE",
        range_with(&c.exp.means("any-lane", 4), print::expansion),
    );
    put(
        out,
        "HASH-RANGE",
        range_with(&c.exp.means("hash-lane", 1), print::expansion2),
    );
    // The study records its own m; without it the analytic range is not computed.
    if c.exp.m > 0 {
        #[allow(clippy::cast_precision_loss)]
        let m = c.exp.m as f64;
        let h = |l: f64| 1.0 + (2.0 * l * l.ln() / m).sqrt();
        put(
            out,
            "HASH-ANALYTIC",
            Some(print::range(
                &print::expansion2(h(66.0)),
                &print::expansion2(h(128.0)),
            )),
        );
    }
    put(
        out,
        "BFF-E-LINE",
        c.sel
            .get("kpir-kvs-s@256,d3")
            .and_then(|x| x.f("expansion"))
            .map(print::expansion2),
    );
}

fn appb(c: &Ctx<'_>, out: &mut Out) {
    let counts: Vec<f64> = c
        .appb
        .iter()
        .filter_map(|r| r.f("same_lane").or_else(|| r.f("count")))
        .collect();
    put(out, "APPB-COUNT", range_with(&counts, print::int));
    put(
        out,
        "APPB-LANES",
        c.appb
            .iter()
            .find_map(|r| r.u("lanes"))
            .map(|v| v.to_string()),
    );
    put(
        out,
        "APPB-EXPECT",
        c.appb
            .iter()
            .find_map(|r| r.f("expected_same_lane"))
            .map(print::int),
    );
    let m = c.appb.iter().find_map(|r| r.f("m"));
    if let (Some(m), false) = (m, counts.is_empty()) {
        #[allow(clippy::cast_precision_loss)]
        let mean = counts.iter().sum::<f64>() / counts.len() as f64;
        put(
            out,
            "BFF-NO-SIMPLE",
            Some(format!("{:.3} percent of the keys", 100.0 * mean / m)),
        );
    }
}

fn setup(c: &Ctx<'_>, out: &mut Out) {
    let s = |id: &str, i: usize| c.sm.s(id, i);
    // The four LanePIR setups.
    let mut lane: Vec<&model::SetupStats> = Vec::new();
    for id in ["LANE-S", "LANE-F"] {
        for i in 0..SIZES.len() {
            lane.extend(s(id, i));
        }
    }
    let totals: Vec<f64> = lane.iter().map(|x| x.total).collect();
    put(out, "SETUP-RANGE", range_with(&totals, print::setup_time));
    let shares: Vec<f64> = lane.iter().map(|x| x.hint_share).collect();
    put(out, "SETUP-HINT-SHARE", range_with(&shares, print::int));
    let solve_hint: Vec<f64> = lane
        .iter()
        .filter_map(|x| ratio(Some(x.solve), Some(x.hint)))
        .collect();
    put(
        out,
        "SETUP-SOLVE-OVER-HINT",
        range_with(&solve_hint, print::ratio2),
    );
    // Setup of LanePIR over another scheme, over both sizes.
    let vs = |lane_id: &str, other: &str, decimals: usize| -> Option<String> {
        let rs: Vec<f64> = (0..SIZES.len())
            .filter_map(|i| ratio(s(lane_id, i).map(|x| x.total), s(other, i).map(|x| x.total)))
            .collect();
        if rs.len() == SIZES.len() {
            range_with(&rs, |x| format!("{x:.decimals$}"))
        } else {
            None
        }
    };
    put(out, "SETUP-VS-KPI", vs("LANE-S", "INDEX-S", 2));
    put(out, "SETUP-VS-CHL", vs("LANE-F", "CHL-F", 1));
    // The other adapters: encoding time and the smallest hint share.
    let others: Vec<(&model::SetupRow, usize)> =
        c.sm.rows
            .iter()
            .filter(|r| !r.def.recipe.starts_with("lanepir"))
            .flat_map(|r| (0..SIZES.len()).map(move |i| (r, i)))
            .collect();
    let enc: Vec<f64> = others
        .iter()
        .filter_map(|(r, i)| {
            c.setup
                .get(&r.def.variant(SIZES[*i]))
                .and_then(|x| x.f("encode_s"))
        })
        .collect();
    put(
        out,
        "SETUP-OTHER-ENC",
        enc.iter().copied().reduce(f64::max).map(print::setup_time),
    );
    let min_share = others
        .iter()
        .filter_map(|(r, i)| r.at[*i].ok().map(|x| x.hint_share))
        .reduce(f64::min);
    put(out, "SETUP-OTHER-HINT-MIN", min_share.map(print::percent1));
    // The search for rho and the placement of LanePIR-F take the same time at both sizes.
    let place: Vec<String> = (0..SIZES.len())
        .filter_map(|i| s("LANE-F", i).map(|x| print::int(x.place)))
        .collect();
    if place.len() == SIZES.len() && place[0] == place[1] {
        put(out, "SETUP-PLACE-F", Some(place[0].clone()));
    }
    let hint_vs = |a: &str, b: &str| -> Option<String> {
        Some(format!(
            "{}, {}",
            print::setup_time(s(a, 0)?.hint),
            print::setup_time(s(b, 0)?.hint)
        ))
    };
    put(out, "SETUP-HINT-LANE-S", hint_vs("LANE-S", "INDEX-S"));
    put(out, "SETUP-HINT-LANE-F", hint_vs("LANE-F", "CHL-F"));
    let mut det_all = true;
    let mut det_n = 0;
    for cell in c.setup.cells.values() {
        det_n += 1;
        let same = |col: &str| cell.recs.iter().all(|r| r.s(col) == cell.recs[0].s(col));
        det_all &= same("db_digest") && same("hint_digest");
    }
    if det_n > 0 {
        put(
            out,
            "SETUP-DET",
            Some(if det_all {
                format!("digests equal across the trials in all {det_n} variants")
            } else {
                "digests DIFFER across trials".to_string()
            }),
        );
    }
}

//! The value of every ID from the selected data (design 09 section 9).
//!
//! [`compute`] returns, for each ID it can compute, the printed text in plain
//! digits (no LaTeX), formatted by [`super::print`] so that it is directly
//! comparable with the *current* string of [`super::ids`]. An ID whose inputs were
//! not run is simply absent. Nothing is invented: a ratio needs both of its rows.

use super::csv::{Rec, RecExt};
use super::drift::DriftTable;
use super::expansion::ExpSummary;
use super::model::{T2Model, T3Model, t2_field, t3_field};
use super::print;
use super::select::{Cell, Selection};
use std::collections::BTreeMap;

/// Everything the values are computed from.
pub struct Ctx<'a> {
    /// Table II answer rows.
    pub t2: &'a Selection,
    /// Table III answer rows (native).
    pub t3: &'a Selection,
    /// Table II as printed.
    pub m2: &'a T2Model,
    /// Table III as printed (after the drift rule).
    pub m3: &'a T3Model,
    /// Setup rows.
    pub setup: &'a Selection,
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
        self.params
            .get(variant)
            .or_else(|| self.t3.get(variant))
            .or_else(|| self.t2.get(variant))
    }

    /// A cell of either answer table (Table II first).
    fn a(&self, variant: &str) -> Option<&Cell> {
        self.t2.get(variant).or_else(|| self.t3.get(variant))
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

/// Integer percentages `1 - r` of several ratios, as `a` or `a–b`.
fn percent_range(ratios: &[Option<f64>]) -> Option<String> {
    let vals: Vec<f64> = ratios
        .iter()
        .map(|r| r.map(|r| (100.0 * (1.0 - r)).round()))
        .collect::<Option<Vec<_>>>()?;
    let lo = vals.iter().copied().fold(f64::INFINITY, f64::min);
    let hi = vals.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    Some(print::range(&format!("{lo:.0}"), &format!("{hi:.0}")))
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
    if ls256.is_some() {
        put(out, "S-Q", Some("2^32".into()));
        put(out, "S-BYTES", Some("4".into()));
    }
    let kappa = ls256.and_then(|x| x.u("kappa"));
    put(out, "S-P", kappa.map(|k| format!("2^{k}")));
    let kappa_kpi = c.p("kpir-index-s@1024").and_then(|x| x.u("kappa"));
    put(out, "S-P-KPI-1K", kappa_kpi.map(|k| format!("2^{k}")));
    if let (Some(k), Some(k2)) = (kappa, kappa_kpi) {
        put(
            out,
            "S-KAPPA",
            Some(format!("{k} ({k2} for KPIR-index at 1 kB)")),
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
    if let (Some(f), Some(f2)) = (
        ls256.and_then(|x| x.u("f")),
        c.p("chalamet-f@256").and_then(|x| x.u("f")),
    ) {
        put(out, "S-F", Some(format!("{f} ({f2} Chalamet)")));
    }
    if let (Some(a), Some(b)) = (ls256.and_then(|x| x.u("l0")), lf256.and_then(|x| x.u("l0"))) {
        put(out, "S-L0", Some(format!("{a} (S), {b} (F)")));
    }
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
    put(
        out,
        "S-L-S256",
        c.a("lanepir-s@256")
            .and_then(|x| x.u("lanes"))
            .map(|v| v.to_string()),
    );
    put(
        out,
        "S-L-S1K",
        c.a("lanepir-s@1024")
            .and_then(|x| x.u("lanes"))
            .map(|v| v.to_string()),
    );
    put(
        out,
        "S-L-F",
        c.a("lanepir-f@256")
            .and_then(|x| x.u("lanes"))
            .map(|v| v.to_string()),
    );
    let lane_cells: Vec<&Cell> = [
        "lanepir-s@256",
        "lanepir-s@1024",
        "lanepir-f@256",
        "lanepir-f@1024",
    ]
    .iter()
    .filter_map(|v| c.params.get(v))
    .collect();
    let worst = |cols: &[&str]| -> Option<f64> {
        let xs: Vec<f64> = lane_cells
            .iter()
            .flat_map(|x| cols.iter().filter_map(|col| x.f(col)))
            .collect();
        xs.iter().copied().reduce(f64::max)
    };
    if let Some(w) = worst(&["log2_delta_col"]).or_else(|| worst(&["log2_delta_pi"])) {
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
    if let Some(w) = worst(&["log2_fp_present", "log2_fp_absent"]) {
        put(
            out,
            "S-FPTERM",
            Some(if w <= -57.0 {
                "below 2^-57".to_string()
            } else {
                format!("NOT below 2^-57 (worst {w:.1})")
            }),
        );
    }
    if let Some(k) = c.t2.get("kpir-kvs-s@256,d3") {
        if let (Some(e), Some(n)) = (k.f("expansion"), k.u("cells_total")) {
            put(
                out,
                "S-E-BFF",
                Some(format!("{}, N = {n}", print::expansion2(e))),
            );
        }
    }
    put(
        out,
        "S-RHO-S256",
        c.a("lanepir-s@256")
            .and_then(|x| x.u("rho"))
            .map(|v| v.to_string()),
    );
    put(
        out,
        "S-RHO-S1K",
        c.a("lanepir-s@1024")
            .and_then(|x| x.u("rho"))
            .map(|v| v.to_string()),
    );
    put(
        out,
        "S-RHO-F",
        c.a("lanepir-f@256")
            .and_then(|x| x.u("rho"))
            .map(|v| v.to_string()),
    );
    put(
        out,
        "S-PPR",
        c.a("lanepir-s@256")
            .and_then(|x| x.u("public_bytes"))
            .map(|v| format!("{v} B")),
    );
    put(
        out,
        "S-NRUNS",
        c.a("lanepir-s@256")
            .and_then(|x| x.u("sample_size"))
            .map(|v| v.to_string()),
    );
    put(
        out,
        "S-CHECK",
        c.a("lanepir-s@256")
            .and_then(|x| x.u("selfcheck_absent"))
            .map(|v| v.to_string()),
    );
}

fn tables(c: &Ctx<'_>, out: &mut Out) {
    for r in &c.m2.rows {
        let Some(v) = &r.vals else { continue };
        for f in ["WORK", "Q", "A", "CELLS", "QRY", "ANS", "HINT", "TIME"] {
            put(out, &format!("{}-{f}", r.def.prefix), t2_field(v, f));
        }
    }
    let hom = c.m2.row("T2-F-HOM");
    put(
        out,
        "T2-F-HOM-AGG",
        hom.and_then(|h| h.agg_ns)
            .map(|a| format!("{:.2} us", a / 1e3)),
    );
    put(
        out,
        "T2-F-HOM-VS-PART",
        ratio(
            hom.map(|h| h.time_ms),
            c.m2.row("T2-F-PART").map(|p| p.time_ms),
        )
        .map(|r| format!("{r:.2}")),
    );
    for r in &c.m3.rows {
        for f in ["QRY", "ANS", "HINT", "MAP", "E", "T256", "T1K"] {
            put(out, &format!("{}-{f}", r.def.prefix), t3_field(r, f));
        }
    }
    // The worst difference of a variant measured in both tables.
    let mut worst: Option<f64> = None;
    for (v, cell2) in &c.t2.cells {
        let both = (
            cell2.f("answer_mean_ns"),
            c.t3.get(v).and_then(|x| x.f("answer_mean_ns")),
        );
        if let (Some(a), Some(b)) = both {
            let d = ((a - b) / ((a + b) / 2.0)).abs();
            worst = Some(worst.map_or(d, |w: f64| w.max(d)));
        }
    }
    put(
        out,
        "T3-SESSION-VAR",
        worst.map(|w| format!("{:.1} percent", 100.0 * w)),
    );
}

fn time(c: &Ctx<'_>, v: &str) -> Option<f64> {
    c.t2.get(v)
        .and_then(|x| x.f("answer_mean_ns"))
        .map(|x| x / 1e6)
}

fn bytes(c: &Ctx<'_>, v: &str, col: &str) -> Option<f64> {
    c.t2.get(v).and_then(|x| x.f(col))
}

fn steps(c: &Ctx<'_>, out: &mut Out) {
    // GEN-OVER-PART and WITHIN5 over the settings measured.
    let mut ratios: Vec<(f64, f64)> = Vec::new();
    for shape in ["s", "f"] {
        for vb in [256, 1024] {
            for d in [3_u32, 4] {
                let kvs = time(c, &format!("kpir-kvs-{shape}@{vb},d{d}"));
                let part = time(c, &format!("ibff-{shape}@{vb},d{d}"));
                if let Some(r) = ratio(kvs, part) {
                    ratios.push((r, f64::from(d)));
                }
            }
        }
    }
    if !ratios.is_empty() {
        let xs: Vec<f64> = ratios.iter().map(|(r, _)| *r).collect();
        put(out, "GEN-OVER-PART", range_with(&xs, |x| format!("{x:.2}")));
        let bad = ratios
            .iter()
            .filter(|(r, d)| (r / d - 1.0).abs() > 0.05)
            .count();
        put(
            out,
            "WITHIN5",
            Some(if bad == 0 {
                "yes".to_string()
            } else {
                format!("no ({bad} of {} settings)", ratios.len())
            }),
        );
    }
    put(
        out,
        "QSHRINK-S",
        ratio(
            bytes(c, "kpir-kvs-s@256,d3", "query_bytes"),
            bytes(c, "ibff-s@256,d3", "query_bytes"),
        )
        .map(print::ratio2),
    );
    put(
        out,
        "QSHRINK-F",
        ratio(
            bytes(c, "kpir-kvs-f@256,d3", "query_bytes"),
            bytes(c, "ibff-f@256,d3", "query_bytes"),
        )
        .map(print::ratio2),
    );
    put(
        out,
        "HINT-S",
        c.m2.row("T2-S-PART").map(|v| print::size(v.hint_mb)),
    );
    put(
        out,
        "HINT-F",
        c.m2.row("T2-F-PART").map(|v| print::size(v.hint_mb)),
    );
    if let (Some(h), Some(p)) = (c.m2.row("T2-F-HOM"), c.m2.row("T2-F-PART")) {
        put(
            out,
            "HOM-ANS",
            Some(format!(
                "{} against {}",
                print::size(h.ans_kb),
                print::size(p.ans_kb)
            )),
        );
    }
    if let (Some(ch), Some(p)) = (c.m2.row("T2-F-CHL"), c.m2.row("T2-F-PART")) {
        let within = if (ch.time_ms / p.time_ms - 1.0).abs() <= 0.05 {
            "within 5 percent"
        } else {
            "NOT within 5 percent"
        };
        put(
            out,
            "CHL-VS-PART",
            Some(format!("{}, {within}", print::time_ms(ch.time_ms))),
        );
    }
    put(
        out,
        "CHL-HINT",
        c.m2.row("T2-F-CHL").map(|v| print::size(v.hint_mb)),
    );
    let (gs, ls) = (c.m2.row("T2-S-GEN"), c.m2.row("T2-S-LANE"));
    put(
        out,
        "LANE-S-TIME",
        ratio(ls.map(|v| v.time_ms), gs.map(|v| v.time_ms)).map(print::percent_less),
    );
    if let (Some(g), Some(l)) = (gs, ls) {
        put(
            out,
            "LANE-S-COMM",
            Some(format!(
                "{:.2}, {:.2}",
                l.qry_kb / g.qry_kb,
                l.ans_kb / g.ans_kb
            )),
        );
    }
    let (pf, lf, cf) = (
        c.m2.row("T2-F-PART"),
        c.m2.row("T2-F-LANE"),
        c.m2.row("T2-F-CHL"),
    );
    put(
        out,
        "LANE-F-QRY",
        ratio(pf.map(|v| v.qry_kb), lf.map(|v| v.qry_kb)).map(print::multiplier),
    );
    let lanes = c.a("lanepir-f@256").and_then(|x| x.u("lanes"));
    let e_ratio = ratio(
        c.t2.get("ibff-f@256,d3").and_then(|x| x.f("expansion")),
        c.t2.get("lanepir-f@256").and_then(|x| x.f("expansion")),
    );
    if let (Some(l), Some(e)) = (lanes, e_ratio) {
        put(out, "LANE-F-QRY-SPLIT", Some(format!("{l}, {e:.2}")));
    }
    if let (Some(l), Some(ch)) = (lf, cf) {
        put(
            out,
            "LANE-F-ANS-HINT",
            Some(format!(
                "{}, {}",
                print::multiplier(l.ans_kb / ch.ans_kb),
                print::multiplier(l.hint_mb / ch.hint_mb)
            )),
        );
    }
    if let (Some(l), Some(p)) = (lf, pf) {
        put(
            out,
            "LANE-F-FASTER",
            Some(format!(
                "{}, {}",
                print::cells_m(l.cells_m),
                print::cells_m(p.cells_m)
            )),
        );
    }
    put(
        out,
        "1K-LANE-S-TIME",
        time(c, "lanepir-s@1024").map(print::time_ms),
    );
    put(
        out,
        "1K-KVS-S-TIME",
        time(c, "kpir-kvs-s@1024,d3").map(print::time_ms),
    );
    put(
        out,
        "1K-PART-S-TIME",
        time(c, "ibff-s@1024,d3").map(print::time_ms),
    );
    let comm = |v: &str| -> Option<f64> {
        Some(bytes(c, v, "query_bytes")? + bytes(c, v, "answer_bytes")?)
    };
    put(
        out,
        "1K-COMM",
        ratio(comm("kpir-kvs-s@1024,d3"), comm("lanepir-s@1024")).map(print::multiplier),
    );
}

fn sota(c: &Ctx<'_>, out: &mut Out) {
    let m3 = c.m3;
    let t = |p: &str| m3.v(p).and_then(|v| v.time_ms);
    let t1k = |p: &str| {
        m3.row(p)
            .filter(|r| r.source != super::model::RowSource::Missing)
            .and_then(|r| r.t1k)
    };
    put(
        out,
        "S-TIME-256",
        ratio(t("T3-LANE-S"), t("T3-KPI-S")).map(print::percent_less),
    );
    put(
        out,
        "S-TIME-1K",
        ratio(t1k("T3-LANE-S"), t1k("T3-KPI-S")).map(print::percent_less),
    );
    let hint = |v: &str| c.t3.get(v).and_then(|x| x.f("hint_bytes"));
    put(
        out,
        "S-HINT-256",
        ratio(hint("lanepir-s@256"), hint("kpir-index-s@256")).map(print::percent_less),
    );
    put(
        out,
        "S-HINT-1K",
        ratio(hint("lanepir-s@1024"), hint("kpir-index-s@1024")).map(print::percent_less),
    );
    let e = |v: &str| c.t3.get(v).and_then(|x| x.f("expansion"));
    if let (Some(a), Some(b), Some(x), Some(y)) = (
        e("kpir-index-s@256"),
        e("kpir-index-s@1024"),
        e("lanepir-s@256"),
        e("lanepir-s@1024"),
    ) {
        put(
            out,
            "E-KPI",
            Some(format!(
                "{} / {} against {} / {}",
                print::expansion(a),
                print::expansion(b),
                print::expansion(x),
                print::expansion(y)
            )),
        );
    }
    if let (Some(a), Some(b)) = (
        c.a("lanepir-s@1024").and_then(|x| x.u("w")),
        c.p("kpir-index-s@1024").and_then(|x| x.u("w")),
    ) {
        put(out, "W-KPI", Some(format!("{a} against {b}")));
    }
    put(
        out,
        "MAP-KPI",
        m3.v("T3-KPI-S").and_then(|v| v.map_kb).map(print::map_kb),
    );
    let comm = |p: &str| m3.v(p).and_then(|v| Some(v.qry_kb? + v.ans_kb?));
    put(
        out,
        "RISE-COMM",
        ratio(comm("T3-LANE-S"), comm("T3-RISE-S")).map(|r| format!("{r:.2}")),
    );
    put(
        out,
        "RISE-HINT",
        ratio(
            m3.v("T3-LANE-S").and_then(|v| v.hint_mb),
            m3.v("T3-RISE-S").and_then(|v| v.hint_mb),
        )
        .map(|r| format!("{r:.2}")),
    );
    put(
        out,
        "RISE-TIME",
        percent_range(&[
            ratio(t("T3-LANE-S"), t("T3-RISE-S")),
            ratio(t1k("T3-LANE-S"), t1k("T3-RISE-S")),
        ]),
    );
    put(
        out,
        "F-CHAL-TIME",
        percent_range(&[
            ratio(t("T3-LANE-F"), t("T3-CHAL-F")),
            ratio(t1k("T3-LANE-F"), t1k("T3-CHAL-F")),
        ]),
    );
    let q = |p: &str| m3.v(p).and_then(|v| v.qry_kb);
    put(
        out,
        "F-CHAL-QRY",
        ratio(q("T3-CHAL-F"), q("T3-LANE-F")).map(print::multiplier),
    );
    let lanes = c.a("lanepir-f@256").and_then(|x| x.u("lanes"));
    if let (Some(l), Some(a), Some(h)) = (
        lanes,
        ratio(
            m3.v("T3-LANE-F").and_then(|v| v.ans_kb),
            m3.v("T3-CHAL-F").and_then(|v| v.ans_kb),
        ),
        ratio(
            m3.v("T3-LANE-F").and_then(|v| v.hint_mb),
            m3.v("T3-CHAL-F").and_then(|v| v.hint_mb),
        ),
    ) {
        put(
            out,
            "F-LANE-ANSHINT",
            Some(format!(
                "{}, {}, {l} lanes",
                print::multiplier(a),
                print::multiplier(h)
            )),
        );
    }
    put(
        out,
        "F-RISE-QRY",
        ratio(q("T3-RISE-F"), q("T3-LANE-F")).map(print::multiplier),
    );
    if let (Some(a), Some(h)) = (
        ratio(
            m3.v("T3-RISE-F").and_then(|v| v.ans_kb),
            m3.v("T3-LANE-F").and_then(|v| v.ans_kb),
        ),
        ratio(
            m3.v("T3-RISE-F").and_then(|v| v.hint_mb),
            m3.v("T3-LANE-F").and_then(|v| v.hint_mb),
        ),
    ) {
        put(
            out,
            "F-RISE-ANSHINT",
            Some(format!(
                "{}, {}",
                print::multiplier(a),
                print::multiplier(h)
            )),
        );
    }
}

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
    put(
        out,
        "HASH-128",
        c.exp
            .get("hash-lane", 128)
            .map(|r| print::expansion2(r.e_mean)),
    );
    if !c.exp.rows.is_empty() {
        #[allow(clippy::cast_precision_loss)]
        let m = if c.exp.m > 0 { c.exp.m as f64 } else { 1e6 };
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
    let bff: Vec<f64> =
        c.t2.cells
            .values()
            .filter(|x| {
                (x.recipe.starts_with("kpir-kvs-") || x.recipe.starts_with("ibff-"))
                    && !x.recipe.starts_with("ibff-hom")
            })
            .filter_map(|x| x.f("expansion"))
            .collect();
    put(out, "BFF-E-RANGE", range_with(&bff, print::expansion));
    put(
        out,
        "BFF-E-LINE",
        c.t2.get("kpir-kvs-s@256,d3")
            .and_then(|x| x.f("expansion"))
            .map(print::expansion2),
    );
    put(
        out,
        "BFF-3E",
        c.t2.get("kpir-kvs-s@256,d3")
            .and_then(|x| x.f("expansion"))
            .map(|e| format!("{:.1}", 3.0 * e)),
    );
    put(
        out,
        "RISE-E-APPROX",
        c.t3.get("risepir-s@256")
            .and_then(|x| x.f("expansion"))
            .map(print::expansion2),
    );
    put(
        out,
        "ANYLANE-FULL",
        c.exp.any_lane_fill_pct.map(|p| format!("{p:.1}")),
    );
    let pla: Vec<f64> = ["kpir-index-s@256", "kpir-index-s@1024"]
        .iter()
        .filter_map(|v| c.t3.get(v).and_then(|x| x.f("expansion")))
        .collect();
    put(out, "PLA-E-RANGE", range_with(&pla, print::expansion2));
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
    let mut totals = Vec::new();
    let mut hint_share = Vec::new();
    let mut solve_hint = Vec::new();
    let mut place_share = Vec::new();
    let mut det_all = true;
    let mut det_n = 0;
    for (shape, s) in [("S", "s"), ("F", "f")] {
        for (label, vb) in [("256", 256), ("1K", 1024)] {
            let Some(cell) = c.setup.get(&format!("lanepir-{s}@{vb}")) else {
                continue;
            };
            for (name, col) in [
                ("FIT", "fit_s"),
                ("PLACE", "place_s"),
                ("SOLVE", "solve_s"),
                ("HINT", "hint_s"),
                ("TOTAL", "total_s"),
            ] {
                put(
                    out,
                    &format!("SETUP-{shape}-{label}-{name}"),
                    cell.f(col).map(print::setup_time),
                );
            }
            if let Some(t) = cell.f("total_s") {
                totals.push(t);
                if let Some(h) = cell.f("hint_s") {
                    hint_share.push(h / t);
                }
                if let (Some(f), Some(p)) = (cell.f("fit_s"), cell.f("place_s")) {
                    place_share.push((f + p) / t);
                }
            }
            if let (Some(sv), Some(h)) = (cell.f("solve_s"), cell.f("hint_s")) {
                if h > 0.0 {
                    solve_hint.push(sv / h);
                }
            }
            det_n += 1;
            let same = |col: &str| cell.recs.iter().all(|r| r.s(col) == cell.recs[0].s(col));
            det_all &= same("db_digest") && same("hint_digest");
        }
    }
    put(out, "SETUP-RANGE", range_with(&totals, print::int));
    put(
        out,
        "SETUP-HINT-SHARE",
        range_with(&hint_share, |x| format!("{x:.2}")),
    );
    put(
        out,
        "SETUP-SOLVE-OVER-HINT",
        range_with(&solve_hint, |x| format!("{x:.2}")),
    );
    put(
        out,
        "SETUP-PLACE-SHARE",
        range_with(&place_share, |x| format!("{x:.2}")),
    );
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

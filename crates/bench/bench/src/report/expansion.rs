//! The expansion study: `expansion.csv` to `figures/data/e2_expansion.csv`, and
//! the D70 gate against the figure file the paper has today.
//!
//! Rows are grouped by `(policy, lanes_requested)`; `seeds` is the number of rows,
//! `e_min`, `e_mean`, `e_max` run over the `expansion` column, `err_plus =
//! e_max - e_mean`, `err_minus = e_mean - e_min`, and `vid` is 1 for `any-lane`,
//! 2 for `hash-lane` and 0 for `single`. All six decimals. Row order: `any-lane`
//! by lanes ascending, `hash-lane`, then `single`.
//!
//! **Gate (D70).** A new `e_mean` per `(variant, L)` passes if it lies in
//! `[old e_min - 0.005, old e_max + 0.005]` of the existing figure file (the hash
//! tag changed, so values are fresh but distributed alike; five-seed means differ
//! by up to about 0.01 between streams, so a fixed 0.004 band would fail correct
//! runs). A failure fails `report --verify` (exit 6).

use super::csv::{Csv, Rec, RecExt};
use super::{Issue, IssueKind, Severity};
use std::collections::BTreeMap;
use std::fmt::Write as _;

/// Half-width of the D70 band around the old `[e_min, e_max]`.
pub const GATE_BAND: f64 = 0.005;

/// One line of `e2_expansion.csv`.
#[derive(Clone, Debug, PartialEq)]
pub struct ExpRow {
    /// 1 any-lane, 2 hash-lane, 0 single.
    pub vid: u8,
    /// `any-lane`, `hash-lane` or `single`.
    pub variant: String,
    /// Lanes requested.
    pub lanes: u64,
    /// Seeds (rows) behind the line.
    pub seeds: usize,
    /// Minimum over the seeds.
    pub e_min: f64,
    /// Mean over the seeds.
    pub e_mean: f64,
    /// Maximum over the seeds.
    pub e_max: f64,
}

/// The study, summarised.
#[derive(Clone, Debug, Default)]
pub struct ExpSummary {
    /// Figure lines in file order.
    pub rows: Vec<ExpRow>,
    /// Keys `m` of the study (from the rows), 0 if unknown.
    pub m: u64,
    /// Mean fill of the closed lanes of the any-lane rows with four or more lanes, percent.
    pub any_lane_fill_pct: Option<f64>,
}

impl ExpSummary {
    /// The line of `(variant, lanes)`.
    pub fn get(&self, variant: &str, lanes: u64) -> Option<&ExpRow> {
        self.rows
            .iter()
            .find(|r| r.variant == variant && r.lanes == lanes)
    }

    /// `e_mean` values of a variant for lanes at or above `min_lanes`.
    pub fn means(&self, variant: &str, min_lanes: u64) -> Vec<f64> {
        self.rows
            .iter()
            .filter(|r| r.variant == variant && r.lanes >= min_lanes)
            .map(|r| r.e_mean)
            .collect()
    }
}

fn vid(variant: &str) -> Option<u8> {
    match variant {
        "any-lane" => Some(1),
        "hash-lane" => Some(2),
        "single" => Some(0),
        _ => None,
    }
}

/// Summarise the contract rows of `expansion.csv`.
pub fn summarize(rows: &[Rec]) -> ExpSummary {
    let mut groups: BTreeMap<(u8, u64), (String, Vec<f64>)> = BTreeMap::new();
    let mut m = 0;
    let mut fills = Vec::new();
    for r in rows {
        let Some(policy) = vid(r.s("policy")) else {
            continue;
        };
        let (Some(lanes), Some(e)) = (r.u("lanes_requested"), r.f("expansion")) else {
            continue;
        };
        m = m.max(r.u("m").unwrap_or(0));
        // Any-lane first, then hash-lane, then single.
        let order = match policy {
            1 => 0,
            2 => 1,
            _ => 2,
        };
        groups
            .entry((order, lanes))
            .or_insert_with(|| (r.s("policy").to_string(), Vec::new()))
            .1
            .push(e);
        if policy == 1 && lanes >= 4 {
            // Closed lanes: every lane but the last is closed, and the loads are fractions of rho, so
            // their mean is (m / rho - last_lane_fill) / (lanes_used - 1) (exact; expand.rs writes these).
            if let (Some(mm), Some(rho), Some(used), Some(last)) = (
                r.f("m"),
                r.f("rho"),
                r.f("lanes_used"),
                r.f("last_lane_fill"),
            ) {
                if used > 1.0 && rho > 0.0 {
                    fills.push(100.0 * (mm / rho - last) / (used - 1.0));
                }
            }
        }
    }
    let rows = groups
        .into_iter()
        .map(|((_, lanes), (variant, es))| {
            let n = es.len();
            #[allow(clippy::cast_precision_loss)]
            let mean = es.iter().sum::<f64>() / n as f64;
            ExpRow {
                vid: vid(&variant).unwrap_or(0),
                variant,
                lanes,
                seeds: n,
                e_min: es.iter().copied().fold(f64::INFINITY, f64::min),
                e_mean: mean,
                e_max: es.iter().copied().fold(f64::NEG_INFINITY, f64::max),
            }
        })
        .collect();
    #[allow(clippy::cast_precision_loss)]
    let fill = (!fills.is_empty()).then(|| fills.iter().sum::<f64>() / fills.len() as f64);
    ExpSummary {
        rows,
        m,
        any_lane_fill_pct: fill,
    }
}

/// The text of `figures/data/e2_expansion.csv`.
pub fn figure_csv(s: &ExpSummary) -> String {
    let mut out = String::from("vid,variant,lanes,seeds,e_min,e_mean,e_max,err_plus,err_minus\n");
    for r in &s.rows {
        let _ = writeln!(
            out,
            "{},{},{},{},{:.6},{:.6},{:.6},{:.6},{:.6}",
            r.vid,
            r.variant,
            r.lanes,
            r.seeds,
            r.e_min,
            r.e_mean,
            r.e_max,
            r.e_max - r.e_mean,
            r.e_mean - r.e_min
        );
    }
    out
}

/// The D70 gate: every new `e_mean` against the band around the old figure file.
/// A `(variant, lanes)` that is absent from the old file is not gated.
pub fn gate(s: &ExpSummary, old: &Csv) -> Vec<Issue> {
    let mut issues = Vec::new();
    for r in &s.rows {
        let Some(o) = old
            .rows
            .iter()
            .find(|o| o.s("variant") == r.variant && o.u("lanes") == Some(r.lanes))
        else {
            continue;
        };
        let (Some(lo), Some(hi)) = (o.f("e_min"), o.f("e_max")) else {
            continue;
        };
        if r.e_mean < lo - GATE_BAND || r.e_mean > hi + GATE_BAND {
            issues.push(Issue::new(
                Severity::Fail,
                IssueKind::ExpansionGate,
                format!(
                    "expansion gate (D70): {} L={}: e_mean {:.6} is outside [{:.6}, {:.6}] \
                     (old [e_min, e_max] = [{lo:.6}, {hi:.6}], band {GATE_BAND})",
                    r.variant,
                    r.lanes,
                    r.e_mean,
                    lo - GATE_BAND,
                    hi + GATE_BAND
                ),
            ));
        }
    }
    issues
}

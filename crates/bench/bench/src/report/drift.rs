//! The drift table: the native rows against the authors' code (`docs/paper-numbers.md`, "Baselines and the drift table").
//!
//! It is a validation step, not a table of the paper: the paper compares its own
//! implementations only, and the report's tables always print native rows. The real
//! pairs are `KPI-S` (`kpir-index-s`), `RISE-S` and `RISE-F` (`risepir-*`, compared
//! with IKPIR at the native configuration (2, 4), D110) and `CHAL-F`
//! (`chalamet-f`; the layout row has no external twin). Native and external runs of
//! a pair share a VM session (`--session`).
//!
//! A pair is compared at a size only when both rows exist and describe the same
//! configuration. A missing side, or a KPIR-index row whose plaintext bits differ
//! from the native `kappa` (D111: its selector keeps p = 2^8 at 1 kB while the native
//! recipe uses 2^9), becomes a SKIP row with the reason, so nothing disappears
//! silently and a configuration difference never reads as a modelling bug.
//!
//! | Quantity | Tolerance | On violation |
//! |---|---|---|
//! | query, answer, hint bytes (payload) | 0.1 percent; Chalamet bincode adds 8 B per `Vec` (up to [`BINCODE_ALLOWANCE_BYTES`] absolute); IKPIR query and answer carry a [`IKPIR_HEADER_BYTES`] header (EXPLAINED when payload agrees to 0.1 percent after removing it) | FAIL: modelling bug |
//! | expansion e | 0.5 percent | FAIL |
//! | answer time, both sizes (D70) | within 5 percent | WARN above 5, FAIL above 10 |
//! | kernel parity at equal width | 3 percent | FAIL; a manual author step, not computed here |

use super::csv::{Csv, Rec, RecExt};
use super::select::Selection;
use super::{Issue, IssueKind, Severity};
use std::fmt::Write as _;

/// Tolerance on analytic byte sizes (relative).
pub const BYTES_TOLERANCE: f64 = 0.001;
/// Tolerance on the expansion (relative).
pub const EXPANSION_TOLERANCE: f64 = 0.005;
/// Time ratio within this is OK.
pub const TIME_WARN: f64 = 0.05;
/// Time ratio beyond this is a FAIL.
pub const TIME_FAIL: f64 = 0.10;
/// Chalamet's bincode adds 8 B per `Vec`; up to 16 length prefixes are explained.
pub const BINCODE_ALLOWANCE_BYTES: f64 = 128.0;
/// IKPIR's `query_bytes` and `response_bytes` are the wire size of the whole
/// message: 8 B epoch plus a 4 B `Vec` length plus the payload
/// (`PirQueryBundle::wire_byte_size` and `PirResponseBundle::wire_byte_size`,
/// `ikpir-common/src/wire.rs` of the RisePIR repository). The native row counts the
/// payload only, so the 12 B are explained per message.
pub const IKPIR_HEADER_BYTES: f64 = 12.0;

/// The verdict of one comparison; ordered from best to worst.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum DriftStatus {
    /// The external side has no such column, or no external row exists.
    Skipped,
    /// Within tolerance.
    Ok,
    /// Differs, but an explained exception covers it (Chalamet bincode).
    Explained,
    /// Time in the 5 to 10 percent band.
    Warn,
    /// Out of tolerance.
    Fail,
}

impl DriftStatus {
    /// `SKIP`, `OK`, `EXPLAINED`, `WARN` or `FAIL`.
    pub fn as_str(self) -> &'static str {
        match self {
            DriftStatus::Skipped => "SKIP",
            DriftStatus::Ok => "OK",
            DriftStatus::Explained => "EXPLAINED",
            DriftStatus::Warn => "WARN",
            DriftStatus::Fail => "FAIL",
        }
    }
}

/// One pair of the drift table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pair {
    /// `KPI-S`, `RISE-S`, `RISE-F`, `CHAL-F`.
    pub id: &'static str,
    /// Native base recipe.
    pub recipe: &'static str,
    /// Which external CSV and row.
    pub ext: ExtKind,
}

/// Which baseline a pair is compared with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExtKind {
    /// IKPIR `headtohead_answer`: the backend column value, the arity and the bucket size.
    Ikpir(&'static str, u32, u32),
    /// KPIR-index `headtohead`.
    KpirIndex,
    /// ChalametPIR `server_answer`.
    Chalamet,
}

impl ExtKind {
    /// The `baseline` name in `baselines_provenance.csv`.
    pub fn baseline(self) -> &'static str {
        match self {
            ExtKind::Ikpir(..) => "ikpir",
            ExtKind::KpirIndex => "kpir-index",
            ExtKind::Chalamet => "chalamet",
        }
    }
}

/// The four real pairs.
pub const PAIRS: [Pair; 4] = [
    Pair {
        id: "KPI-S",
        recipe: "kpir-index-s",
        ext: ExtKind::KpirIndex,
    },
    Pair {
        id: "RISE-S",
        recipe: "risepir-s",
        ext: ExtKind::Ikpir("simple", 2, 4),
    },
    Pair {
        id: "RISE-F",
        recipe: "risepir-f",
        ext: ExtKind::Ikpir("frodo", 2, 4),
    },
    Pair {
        id: "CHAL-F",
        recipe: "chalamet-f",
        ext: ExtKind::Chalamet,
    },
];

/// The values of one row, native or external, in the units the paper prints.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Vals {
    /// Answer time, ms.
    pub time_ms: Option<f64>,
    /// Query payload, kB.
    pub qry_kb: Option<f64>,
    /// Answer payload, kB.
    pub ans_kb: Option<f64>,
    /// Hint, MB.
    pub hint_mb: Option<f64>,
    /// Client map, kB.
    pub map_kb: Option<f64>,
    /// Expansion.
    pub e: Option<f64>,
    /// Plaintext bits (`kappa`) of the row, if the CSV records them.
    pub kappa: Option<u64>,
}

/// The CSVs written by `scripts/baselines.sh`, by baseline.
#[derive(Clone, Debug, Default)]
pub struct External {
    /// `ikpir/ikpir-server/ikpir_headtohead_server_answer.csv`.
    pub ikpir: Option<Csv>,
    /// `kpir/kpir-index/kpir_headtohead.csv`.
    pub kpir_index: Option<Csv>,
    /// `chalamet/chalamet_server_answer.csv`.
    pub chalamet: Option<Csv>,
    /// `baselines_provenance.csv`.
    pub provenance: Option<Csv>,
}

impl External {
    /// True if no external CSV was found.
    pub fn is_empty(&self) -> bool {
        self.ikpir.is_none() && self.kpir_index.is_none() && self.chalamet.is_none()
    }

    /// The `run_id` of the latest provenance row of a baseline, if any.
    pub fn run_id(&self, baseline: &str) -> Option<String> {
        let p = self.provenance.as_ref()?;
        p.rows
            .iter()
            .rev()
            .find(|r| r.s("baseline") == baseline)
            .map(|r| r.s("run_id").to_string())
    }

    /// The external row of a pair at a value size (bytes) and a key count, converted to paper units. Only a row
    /// of `keys` keys counts (`num_keys`, `m` for KPIR-index): the authors' CSVs accumulate rows of earlier and
    /// smaller runs, and the last row of a size must not be one of them (F-OPS-19).
    pub fn vals(&self, kind: ExtKind, value_bytes: u32, keys: u64) -> Option<Vals> {
        let bits = f64::from(value_bytes) * 8.0;
        #[allow(clippy::cast_precision_loss)] // key counts are far below 2^53
        let keys = keys as f64;
        match kind {
            ExtKind::Ikpir(backend, arity, bucket) => {
                let row = self.ikpir.as_ref()?.rows.iter().rev().find(|r| {
                    r.s("backend") == backend
                        && r.f("arity") == Some(f64::from(arity))
                        && r.f("bucket_size") == Some(f64::from(bucket))
                        && r.f("value_bits") == Some(bits)
                        && r.f("num_keys") == Some(keys)
                })?;
                Some(qps_vals(row))
            }
            ExtKind::Chalamet => {
                let row =
                    self.chalamet.as_ref()?.rows.iter().rev().find(|r| {
                        r.f("value_bits") == Some(bits) && r.f("num_keys") == Some(keys)
                    })?;
                Some(qps_vals(row))
            }
            ExtKind::KpirIndex => {
                let row = self.kpir_index.as_ref()?.rows.iter().rev().find(|r| {
                    r.f("value_bytes") == Some(f64::from(value_bytes)) && r.f("m") == Some(keys)
                })?;
                Some(Vals {
                    time_ms: row.f("mean_ans_ms"),
                    qry_kb: row.f("query_bytes").map(|b| b / 1e3),
                    ans_kb: row.f("response_bytes").map(|b| b / 1e3),
                    hint_mb: row.f("hint_bytes").map(|b| b / 1e6),
                    map_kb: row.f("map_bytes").map(|b| b / 1e3),
                    e: row.f("expansion"),
                    kappa: row.u("plaintext_bits"),
                })
            }
        }
    }
}

/// IKPIR and ChalametPIR report `mean_qps` (time is `1e3 / qps` ms), payload bytes
/// and a `load_factor` (the expansion is its inverse); neither reports a hint.
fn qps_vals(row: &Rec) -> Vals {
    Vals {
        time_ms: row.f("mean_qps").filter(|q| *q > 0.0).map(|q| 1e3 / q),
        qry_kb: row.f("query_bytes").map(|b| b / 1e3),
        ans_kb: row.f("response_bytes").map(|b| b / 1e3),
        hint_mb: None,
        map_kb: None,
        e: row.f("load_factor").filter(|l| *l > 0.0).map(|l| 1.0 / l),
        kappa: None,
    }
}

/// The native values of a recipe at a value size, from a selection of answer rows.
pub fn native_vals(sel: &Selection, recipe: &str, value_bytes: u32) -> Option<Vals> {
    let cell = sel.get(&format!("{recipe}@{value_bytes}"))?;
    Some(Vals {
        time_ms: cell.f("answer_mean_ns").map(|x| x / 1e6),
        qry_kb: cell.f("query_bytes").map(|x| x / 1e3),
        ans_kb: cell.f("answer_bytes").map(|x| x / 1e3),
        hint_mb: cell.f("hint_bytes").map(|x| x / 1e6),
        map_kb: cell.f("map_bytes").map(|x| x / 1e3),
        e: cell.f("expansion"),
        kappa: cell.u("kappa"),
    })
}

/// One comparison of the table.
#[derive(Clone, Debug, PartialEq)]
pub struct DriftRow {
    /// `D-<pair>-<size>-<quantity>`.
    pub id: String,
    /// Pair id.
    pub pair: &'static str,
    /// Value size label: `256` or `1K`.
    pub size: &'static str,
    /// `TIME`, `QRY`, `ANS`, `HINT` or `E`.
    pub quantity: &'static str,
    /// Native value in paper units.
    pub native: Option<f64>,
    /// External value.
    pub external: Option<f64>,
    /// Time: native / external. Others: (native - external) / external.
    pub measure: Option<f64>,
    /// Verdict.
    pub status: DriftStatus,
    /// Tolerance text or explanation.
    pub note: String,
}

/// The whole drift table.
#[derive(Clone, Debug, Default)]
pub struct DriftTable {
    /// One row per pair, size and quantity.
    pub rows: Vec<DriftRow>,
    /// Problems (a pair that is not the same session).
    pub issues: Vec<Issue>,
}

impl DriftTable {
    /// The worst verdict of a pair, or `None` if nothing was compared.
    pub fn pair_status(&self, pair: &str) -> Option<DriftStatus> {
        self.rows
            .iter()
            .filter(|r| r.pair == pair && r.status != DriftStatus::Skipped)
            .map(|r| r.status)
            .max()
    }

    /// True if any comparison FAILed.
    pub fn failed(&self) -> bool {
        self.rows.iter().any(|r| r.status == DriftStatus::Fail)
    }

    /// The number of comparisons that were made (not SKIP).
    pub fn compared(&self) -> usize {
        self.rows
            .iter()
            .filter(|r| r.status != DriftStatus::Skipped)
            .count()
    }

    /// `drift.md`.
    pub fn to_markdown(&self) -> String {
        let mut out = String::from("# Drift: native rows against the authors' code\n\n");
        out.push_str(
            "Tolerances: analytic bytes 0.1 percent (Chalamet bincode adds 8 B per `Vec`; IKPIR adds \
             a 12 B header per query and answer), \
             expansion 0.5 percent, time within 5 percent (WARN above 5, FAIL above 10). \
             Time rows show native / external; the others show (native - external) / external.\n\n",
        );
        if self.rows.is_empty() {
            out.push_str("No external run to compare with (not run).\n");
            return out;
        }
        out.push_str(
            "| ID | Native | External | Measure | Status | Note |\n|---|---:|---:|---:|---|---|\n",
        );
        for r in &self.rows {
            let f = |x: Option<f64>| x.map_or_else(|| "n/a".to_string(), |v| format!("{v:.4}"));
            let m = match (r.measure, r.quantity) {
                (Some(v), "TIME") => format!("{v:.3}"),
                (Some(v), _) => format!("{:+.3} %", 100.0 * v),
                (None, _) => "n/a".to_string(),
            };
            let _ = writeln!(
                out,
                "| `{}` | {} | {} | {} | {} | {} |",
                r.id,
                f(r.native),
                f(r.external),
                m,
                r.status.as_str(),
                r.note
            );
        }
        out.push_str("\n## Pairs\n\n| Pair | Worst | Reading |\n|---|---|---|\n");
        for p in PAIRS {
            let rule = match self.pair_status(p.id) {
                None => "no comparison",
                Some(DriftStatus::Fail) => "modelling bug: fix the native row or the baseline",
                Some(DriftStatus::Warn) => "time deviates by 5 to 10 percent: read it",
                Some(_) => "the external run validates the native row",
            };
            let worst = self.pair_status(p.id).map_or("n/a", DriftStatus::as_str);
            let _ = writeln!(out, "| {} | {} | {} |", p.id, worst, rule);
        }
        out
    }

    /// `drift.csv`.
    pub fn to_csv(&self) -> String {
        let mut out = String::from("id,pair,size,quantity,native,external,measure,status\n");
        for r in &self.rows {
            let f = |x: Option<f64>| x.map_or_else(String::new, |v| format!("{v:.6}"));
            let _ = writeln!(
                out,
                "{},{},{},{},{},{},{},{}",
                r.id,
                r.pair,
                r.size,
                r.quantity,
                f(r.native),
                f(r.external),
                f(r.measure),
                r.status.as_str()
            );
        }
        out
    }
}

fn rel(native: f64, external: f64) -> Option<f64> {
    (external != 0.0).then(|| (native - external) / external)
}

/// Compare the native rows with the external runs.
///
/// A pair and size without a native or an external row, or whose configurations
/// differ, give SKIP rows that say why. With `session`, a pair whose baseline ran in
/// a different `run_id` than its native rows, or has no recorded `run_id`, is skipped
/// and recorded as a failing [`IssueKind::Session`] issue.
pub fn compute(native: &Selection, ext: &External, session: bool) -> DriftTable {
    let mut table = DriftTable::default();
    for pair in PAIRS {
        for (size, vb) in [("256", 256_u32), ("1K", 1024_u32)] {
            let nat = native_vals(native, pair.recipe, vb);
            // The native key count: an external row is the pair of the native row only at the same `m`.
            let keys = native
                .get(&format!("{}@{vb}", pair.recipe))
                .and_then(|c| c.u("m"));
            let extv = keys.and_then(|k| ext.vals(pair.ext, vb, k));
            let mut skip: Option<String> = match (&nat, &extv) {
                (None, _) => Some(format!("no native row for {}@{vb}", pair.recipe)),
                (_, None) => Some(format!("no {} row at {vb} B", pair.ext.baseline())),
                _ => None,
            };
            if let (Some(n), Some(x), None) = (&nat, &extv, &skip) {
                if matches!(pair.ext, ExtKind::KpirIndex) {
                    if let (Some(kn), Some(kx)) = (n.kappa, x.kappa) {
                        if kn != kx {
                            skip = Some(format!(
                                "configuration differs (D111): kappa {kn} native, {kx} in the authors' code"
                            ));
                        }
                    }
                }
            }
            if session && skip.is_none() {
                let native_run = native
                    .get(&format!("{}@{vb}", pair.recipe))
                    .map(|c| c.run_id.clone());
                let ext_run = ext.run_id(pair.ext.baseline());
                let ok = match (&native_run, &ext_run) {
                    (Some(a), Some(b)) => {
                        super::select::session_of(a) == super::select::session_of(b)
                    }
                    _ => false,
                };
                if !ok {
                    table.issues.push(Issue::new(
                        Severity::Fail,
                        IssueKind::Session,
                        format!(
                            "drift {}: native rows are from run {} but {} ran in {}; they must share a session",
                            pair.id,
                            native_run.unwrap_or_else(|| "(none)".into()),
                            pair.ext.baseline(),
                            ext_run.unwrap_or_else(|| "(no recorded run id)".into())
                        ),
                    ));
                    skip = Some("session check failed".to_string());
                }
            }
            let chalamet = matches!(pair.ext, ExtKind::Chalamet);
            let ikpir = matches!(pair.ext, ExtKind::Ikpir(..));
            let (nat, extv) = (nat.unwrap_or_default(), extv.unwrap_or_default());
            for (q, n, x) in [
                ("TIME", nat.time_ms, extv.time_ms),
                ("QRY", nat.qry_kb, extv.qry_kb),
                ("ANS", nat.ans_kb, extv.ans_kb),
                ("HINT", nat.hint_mb, extv.hint_mb),
                ("E", nat.e, extv.e),
            ] {
                let id = format!("D-{}-{}-{}", pair.id, size, q);
                let (status, measure, note) = match (&skip, n, x) {
                    (Some(why), _, _) => (DriftStatus::Skipped, None, why.clone()),
                    (None, Some(n), Some(x)) if x != 0.0 => judge(q, n, x, chalamet, ikpir),
                    _ => (DriftStatus::Skipped, None, "no external value".to_string()),
                };
                table.rows.push(DriftRow {
                    id,
                    pair: pair.id,
                    size,
                    quantity: q,
                    native: n,
                    external: x,
                    measure,
                    status,
                    note,
                });
            }
        }
    }
    table
}

fn judge(
    q: &str,
    n: f64,
    x: f64,
    chalamet: bool,
    ikpir: bool,
) -> (DriftStatus, Option<f64>, String) {
    match q {
        "TIME" => {
            let ratio = n / x;
            let d = (ratio - 1.0).abs();
            let (s, note) = if d <= TIME_WARN {
                (DriftStatus::Ok, "within 5 percent")
            } else if d <= TIME_FAIL {
                (DriftStatus::Warn, "5 to 10 percent")
            } else {
                (DriftStatus::Fail, "above 10 percent")
            };
            (s, Some(ratio), note.to_string())
        }
        "E" => {
            let r = rel(n, x);
            let ok = r.is_some_and(|r| r.abs() <= EXPANSION_TOLERANCE);
            (
                if ok {
                    DriftStatus::Ok
                } else {
                    DriftStatus::Fail
                },
                r,
                "0.5 percent".to_string(),
            )
        }
        _ => {
            // Bytes: kB for QRY and ANS, MB for HINT.
            let r = rel(n, x);
            let unit = if q == "HINT" { 1e6 } else { 1e3 };
            let diff_bytes = (n - x).abs() * unit;
            let (s, note) = if r.is_some_and(|r| r.abs() <= BYTES_TOLERANCE) {
                (DriftStatus::Ok, "0.1 percent")
            } else if chalamet && diff_bytes <= BINCODE_ALLOWANCE_BYTES {
                (DriftStatus::Explained, "Chalamet bincode adds 8 B per Vec")
            } else if ikpir && (q == "QRY" || q == "ANS") && {
                let payload = x * unit - IKPIR_HEADER_BYTES;
                payload > 0.0 && (n * unit - payload).abs() <= BYTES_TOLERANCE * payload
            } {
                (
                    DriftStatus::Explained,
                    "IKPIR adds a 12 B header (epoch + length) per message",
                )
            } else {
                (DriftStatus::Fail, "modelling bug: analytic size differs")
            };
            (s, r, note.to_string())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn status(q: &str, n_b: f64, x_b: f64, ikpir: bool) -> DriftStatus {
        judge(q, n_b / 1e3, x_b / 1e3, false, ikpir).0
    }

    #[test]
    fn ikpir_header_of_twelve_bytes_is_explained() {
        // 12 / 3760 = 0.32 percent: beyond the plain byte tolerance.
        assert_eq!(status("ANS", 3760.0, 3772.0, false), DriftStatus::Fail);
        assert_eq!(status("ANS", 3760.0, 3772.0, true), DriftStatus::Explained);
        assert_eq!(status("QRY", 3760.0, 3772.0, true), DriftStatus::Explained);
        let (_, _, note) = judge("ANS", 3.760, 3.772, false, true);
        assert!(note.contains("12 B header"), "{note}");
    }

    #[test]
    fn a_gap_beyond_the_header_still_fails_for_ikpir() {
        assert_eq!(status("ANS", 3760.0, 3790.0, true), DriftStatus::Fail);
        assert_eq!(status("ANS", 3760.0, 3760.0, true), DriftStatus::Ok);
    }

    #[test]
    fn the_header_allowance_is_ikpir_only_and_bytes_only() {
        // The same 12 B gap on a KPIR-index pair is a modelling bug.
        assert_eq!(status("ANS", 3760.0, 3772.0, false), DriftStatus::Fail);
        // It does not apply to the hint.
        let (s, _, _) = judge("HINT", 3.760, 3.772, false, true);
        assert_eq!(s, DriftStatus::Fail);
    }

    #[test]
    fn an_explained_only_pair_is_cited_as_validation() {
        let row = |quantity, status| DriftRow {
            id: format!("D-RISE-F-256-{quantity}"),
            pair: "RISE-F",
            size: "256",
            quantity,
            native: Some(1.0),
            external: Some(1.0),
            measure: Some(0.0),
            status,
            note: String::new(),
        };
        let t = DriftTable {
            rows: vec![
                row("TIME", DriftStatus::Ok),
                row("ANS", DriftStatus::Explained),
            ],
            issues: Vec::new(),
        };
        assert_eq!(t.pair_status("RISE-F"), Some(DriftStatus::Explained));
        assert!(
            t.to_markdown()
                .contains("| RISE-F | EXPLAINED | the external run validates the native row |")
        );
    }
}

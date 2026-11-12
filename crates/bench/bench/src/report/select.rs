//! Row selection (design 09 section 8): which rows may reach a paper table.
//!
//! A row of the `answer` or `setup` bench counts only if its `contract` flag is
//! `1`, `path` is `typed` and `insecure` is `0`; a blank or unparseable flag
//! excludes the row, with its own reason (a hand-edited CSV never gets in by
//! leaving a flag out). A row that claims `contract = 1` must also pass
//! [`is_conforming`] (answer) or [`is_conforming_setup`] (setup), the report's own
//! defence in depth. Per `(recipe, variant, machine, table)` only the latest
//! `run_id` is kept and its repeats are averaged; the checks of a cell run on the
//! cell that is kept, never on one that a later run or machine supersedes. A
//! repeat that disagrees on a size is an error.

use super::csv::{Rec, RecExt};
use super::{Issue, IssueKind, Severity};
use std::collections::{BTreeMap, BTreeSet};

/// The contract values of design 09 section 2 (D40).
const CONTRACT_SAMPLES: u64 = 100;
const CONTRACT_WARMUP_S: f64 = 3.0;
const CONTRACT_MEASUREMENT_S: f64 = 5.0;
/// Columns that must agree exactly across the repeats of one run.
const REPEAT_COLUMNS: [&str; 4] = ["query_bytes", "answer_bytes", "hint_bytes", "expansion"];

/// Why a row was left out of a table.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Exclusion {
    /// Base recipe id.
    pub recipe: String,
    /// Variant id.
    pub variant: String,
    /// `contract = 0 (<reasons>)`, `path = dyn`, `insecure = 1`, or the like.
    pub reason: String,
}

/// The rows of one `(recipe, variant, machine, table)` cell: the repeats of its
/// latest run.
#[derive(Clone, Debug, PartialEq)]
pub struct Cell {
    /// Base recipe id.
    pub recipe: String,
    /// Variant id with `,` (not `;`).
    pub variant: String,
    /// Machine tag.
    pub machine: String,
    /// `t2`, `t3`, `setup`, `exp` or `dev`.
    pub table: String,
    /// The run the rows come from.
    pub run_id: String,
    /// The repeats (one row for `answer`, one per trial for `setup`).
    pub recs: Vec<Rec>,
}

impl Cell {
    /// Mean of a numeric column over the repeats; `None` if any repeat lacks it.
    pub fn f(&self, col: &str) -> Option<f64> {
        let mut sum = 0.0;
        for r in &self.recs {
            sum += r.f(col)?;
        }
        #[allow(clippy::cast_precision_loss)]
        let n = self.recs.len() as f64;
        if self.recs.is_empty() {
            None
        } else {
            Some(sum / n)
        }
    }

    /// A numeric column that is the same in every repeat (a size, `rho`, `lanes`).
    pub fn u(&self, col: &str) -> Option<u64> {
        self.recs.first()?.u(col)
    }

    /// A text column of the first repeat.
    pub fn s(&self, col: &str) -> &str {
        self.recs.first().map_or("", |r| r.s(col))
    }

    /// Number of repeats.
    pub fn repeats(&self) -> usize {
        self.recs.len()
    }
}

/// The outcome of selecting rows from one CSV.
#[derive(Clone, Debug, Default)]
pub struct Selection {
    /// One cell per variant (the latest run over all machines).
    pub cells: BTreeMap<String, Cell>,
    /// Rows left out, with the reason, one entry per distinct reason.
    pub excluded: BTreeSet<Exclusion>,
    /// Problems found while selecting.
    pub issues: Vec<Issue>,
}

impl Selection {
    /// The cell of a variant.
    pub fn get(&self, variant: &str) -> Option<&Cell> {
        self.cells.get(variant)
    }

    /// The run ids and git commits behind the selected cells, for the summary.
    pub fn provenance(&self) -> BTreeSet<(String, String, String)> {
        self.cells
            .values()
            .map(|c| {
                (
                    c.run_id.clone(),
                    c.s("git_commit").to_string(),
                    c.machine.clone(),
                )
            })
            .collect()
    }
}

/// The session of a run id: the part before the first `+`.
///
/// A resumed run appends `+r<UTC>` to the id of the run it resumes
/// (`scripts/reproduce-paper.sh --resume-from`), so the rows of both belong to
/// one session while the later id still sorts after the earlier one and
/// supersedes it. Host names cannot contain `+`.
pub fn session_of(run_id: &str) -> &str {
    run_id.split_once('+').map_or(run_id, |(base, _)| base)
}

/// Keep, per group, only the rows of the latest `run_id`.
///
/// The study CSVs (`expansion.csv`, `appb.csv`) are appended to by every run, and a
/// resumed study re-runs a whole group, so the earlier rows of that group must not be
/// counted twice. Run ids compare as text, so `base+r<UTC>` supersedes `base`.
pub fn latest_run_per_group<K: Ord>(rows: Vec<Rec>, key: impl Fn(&Rec) -> K) -> Vec<Rec> {
    let mut latest: BTreeMap<K, String> = BTreeMap::new();
    for r in &rows {
        let id = r.s("run_id").to_string();
        let e = latest.entry(key(r)).or_default();
        if id > *e {
            *e = id;
        }
    }
    rows.into_iter()
        .filter(|r| latest.get(&key(r)).is_some_and(|id| id == r.s("run_id")))
        .collect()
}

/// The LWE dimensions the paper fixes for 128-bit security (`n = 1275` for
/// SimplePIR, `n = 1566` for FrodoPIR); any other `n` has no security claim.
const PAPER_N: [(&str, u64); 2] = [("simple", 1275), ("frodo", 1566)];

fn toolchain_ok(r: &Rec) -> bool {
    r.s("rustc").starts_with("rustc 1.85.0")
        && r.s("rustflags") == "none"
        && matches!(r.s("target_features"), "sse2" | "neon" | "none")
}

/// False for an LWE row whose `n` is not the paper's for its scheme.
fn security_ok(r: &Rec) -> bool {
    PAPER_N
        .iter()
        .find(|(pir, _)| *pir == r.s("pir"))
        .is_none_or(|(_, n)| r.u("n") == Some(*n))
}

/// True if an `answer` row meets the numbers of the measurement contract.
pub fn is_conforming(r: &Rec) -> bool {
    r.u("sample_size") == Some(CONTRACT_SAMPLES)
        && r.f("warmup_s") == Some(CONTRACT_WARMUP_S)
        && r.f("measurement_s") == Some(CONTRACT_MEASUREMENT_S)
        && toolchain_ok(r)
        && security_ok(r)
}

/// True if a `setup` row meets the toolchain part of the contract: the same
/// compiler, flags and target features as the answer rows, and the paper's `n`.
pub fn is_conforming_setup(r: &Rec) -> bool {
    toolchain_ok(r) && security_ok(r)
}

/// Why a row is not conforming, for the message of a violation.
fn nonconformity(r: &Rec, bench: &str) -> String {
    let mut why = Vec::new();
    if bench == "answer" {
        if r.u("sample_size") != Some(CONTRACT_SAMPLES) {
            why.push(format!("sample_size={}", r.s("sample_size")));
        }
        if r.f("warmup_s") != Some(CONTRACT_WARMUP_S) {
            why.push(format!("warmup_s={}", r.s("warmup_s")));
        }
        if r.f("measurement_s") != Some(CONTRACT_MEASUREMENT_S) {
            why.push(format!("measurement_s={}", r.s("measurement_s")));
        }
    }
    if !r.s("rustc").starts_with("rustc 1.85.0") {
        why.push(format!("rustc={}", r.s("rustc")));
    }
    if r.s("rustflags") != "none" {
        why.push(format!("rustflags={}", r.s("rustflags")));
    }
    if !matches!(r.s("target_features"), "sse2" | "neon" | "none") {
        why.push(format!("target_features={}", r.s("target_features")));
    }
    if !security_ok(r) {
        why.push(format!(
            "n={} has no security claim for pir={}",
            r.s("n"),
            r.s("pir")
        ));
    }
    why.join(", ")
}

/// Select the rows of the paper tables `tables` (`t2`, `t3`, `setup`, `exp`,
/// `dev`; empty takes every table) from `rows`.
///
/// `bench` is `answer`, `setup`, `params` or `expansion`. For `answer` and `setup`
/// the `contract`, `insecure` and `path` columns must be present and valid, and a
/// row that claims `contract = 1` is checked with [`is_conforming`] or
/// [`is_conforming_setup`]. `label` names the source in messages.
pub fn select(rows: &[Rec], tables: &[&str], bench: &str, label: &str) -> Selection {
    select_with(rows, tables, bench, label, false)
}

/// [`select`], and with `accept_dev` also the rows of a rescaled run: `contract = 0` whose only reason in
/// `non_contract` is exactly `dev` (since the bench marks every rescaled row so, a `--dev` rehearsal has no
/// other kind of row). `report --dev` reads those rows in place of paper rows, and does not hold them to the
/// contract's knobs, toolchain or security conformance: a rehearsal runs on whatever machine the author has.
/// A row with any other reason (`samples`, `threads`, `build`, ...) stays excluded.
pub fn select_with(
    rows: &[Rec],
    tables: &[&str],
    bench: &str,
    label: &str,
    accept_dev: bool,
) -> Selection {
    let strict = bench == "answer" || bench == "setup";
    let mut sel = Selection::default();
    // (recipe, variant, machine) -> run_id -> rows
    let mut groups: BTreeMap<(String, String, String), BTreeMap<String, Vec<Rec>>> =
        BTreeMap::new();
    for r in rows {
        if !tables.is_empty() && !tables.contains(&r.s("table")) {
            continue;
        }
        let recipe = r.s("recipe").to_string();
        let variant = r.variant();
        let mut why: Vec<String> = Vec::new();
        let dev_row =
            accept_dev && r.flag("contract") == Some(false) && r.s("non_contract") == "dev";
        match r.flag("contract") {
            Some(false) if dev_row => {}
            Some(false) => {
                let reasons = r.s("non_contract");
                why.push(if reasons.is_empty() {
                    "contract = 0".to_string()
                } else {
                    format!("contract = 0 ({reasons})")
                });
            }
            None if strict => why.push(format!(
                "contract missing or invalid (`{}`)",
                r.s("contract")
            )),
            _ => {}
        }
        match r.get("path").map(String::as_str) {
            Some("typed") => {}
            None if !strict => {}
            None | Some("") => why.push("path missing".to_string()),
            Some(other) => why.push(format!("path = {other}")),
        }
        match r.flag("insecure") {
            Some(true) => why.push("insecure = 1".to_string()),
            None if strict => why.push(format!(
                "insecure missing or invalid (`{}`)",
                r.s("insecure")
            )),
            _ => {}
        }
        if !why.is_empty() {
            for reason in why {
                sel.excluded.insert(Exclusion {
                    recipe: recipe.clone(),
                    variant: variant.clone(),
                    reason,
                });
            }
            continue;
        }
        let conforming = match bench {
            _ if dev_row => true,
            "answer" => is_conforming(r),
            "setup" => is_conforming_setup(r),
            _ => true,
        };
        if !conforming {
            sel.issues.push(Issue::new(
                Severity::Fail,
                if bench == "setup" {
                    IssueKind::SetupContract
                } else {
                    IssueKind::ContractViolation
                },
                format!(
                    "{label}: {variant} run {}: a row claims contract = 1 but does not meet it ({})",
                    r.s("run_id"),
                    nonconformity(r, bench)
                ),
            ));
            continue;
        }
        groups
            .entry((recipe, variant, r.s("machine").to_string()))
            .or_default()
            .entry(r.s("run_id").to_string())
            .or_default()
            .push(r.clone());
    }

    // Latest run per (recipe, variant, machine); then the latest machine per variant
    // (on an equal run id the first machine in name order wins).
    for ((recipe, variant, machine), runs) in groups {
        let Some((run_id, recs)) = runs.into_iter().next_back() else {
            continue;
        };
        let cell = Cell {
            recipe,
            variant: variant.clone(),
            machine,
            table: recs[0].s("table").to_string(),
            run_id,
            recs,
        };
        match sel.cells.get(&variant) {
            Some(old) if old.run_id >= cell.run_id => {
                sel.issues.push(Issue::new(
                    Severity::Warn,
                    IssueKind::MultipleMachines,
                    format!(
                        "{label}: {variant} has rows from {} and {}; the latest run ({}) is used",
                        old.machine, cell.machine, old.run_id
                    ),
                ));
            }
            Some(old) => {
                sel.issues.push(Issue::new(
                    Severity::Warn,
                    IssueKind::MultipleMachines,
                    format!(
                        "{label}: {variant} has rows from {} and {}; the latest run ({}) is used",
                        old.machine, cell.machine, cell.run_id
                    ),
                ));
                sel.cells.insert(variant, cell);
            }
            None => {
                sel.cells.insert(variant, cell);
            }
        }
    }
    // The checks of a cell run on the cells that are kept.
    for cell in sel.cells.values() {
        check_cell(cell, label, &mut sel.issues);
    }
    sel
}

/// Checks that hold inside one cell: repeats agree, one profile, the two means.
fn check_cell(cell: &Cell, label: &str, issues: &mut Vec<Issue>) {
    let first = &cell.recs[0];
    for col in REPEAT_COLUMNS {
        let disagree = cell.recs.iter().any(|r| r.s(col) != first.s(col));
        if disagree && cell.table != "setup" {
            issues.push(Issue::new(
                Severity::Fail,
                IssueKind::RepeatDisagreement,
                format!(
                    "{label}: {} run {}: repeats disagree on `{col}`",
                    cell.variant, cell.run_id
                ),
            ));
        }
    }
    if cell
        .recs
        .iter()
        .any(|r| r.s("profile") != first.s("profile"))
    {
        issues.push(Issue::new(
            Severity::Fail,
            IssueKind::ProfileMix,
            format!(
                "{label}: {} run {}: rows of two profiles in one cell",
                cell.variant, cell.run_id
            ),
        ));
    }
    if let (Some(a), Some(b)) = (cell.f("answer_mean_ns"), cell.f("answer_meas_mean_ns")) {
        if a > 0.0 && ((a - b) / a).abs() > 0.02 {
            issues.push(Issue::new(
                Severity::Warn,
                IssueKind::MeanMismatch,
                format!(
                    "{label}: {}: the contract mean ({:.1} ms, warm-up included) and the \
                     measurement-only mean ({:.1} ms) differ by more than 2 percent",
                    cell.variant,
                    a / 1e6,
                    b / 1e6
                ),
            ));
        }
    }
    if first.s("git_commit").ends_with("-dirty") {
        issues.push(Issue::new(
            Severity::Warn,
            IssueKind::DirtyCommit,
            format!(
                "{label}: {} run {} was measured on a dirty tree ({})",
                cell.variant,
                cell.run_id,
                first.s("git_commit")
            ),
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rec(group: &str, run: &str) -> Rec {
        [("g", group), ("run_id", run)]
            .into_iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }

    #[test]
    fn a_resumed_run_is_one_session_and_sorts_after_its_base() {
        let base = "20261012T010000Z-kwpir-a";
        let r1 = format!("{base}+r20261012T040000Z");
        let r2 = format!("{base}+r20261012T050000Z");
        assert_eq!(session_of(base), base);
        assert_eq!(session_of(&r1), base);
        assert_eq!(session_of(&r2), base);
        assert_ne!(
            session_of(base),
            session_of("20261012T020000Z-kwpir-b+r20261012T050000Z")
        );
        assert!(r2.as_str() > base && r2 > r1 && r1.as_str() > base);
    }

    #[test]
    fn only_the_latest_run_of_each_group_is_kept() {
        let base = "20261012T010000Z-kwpir-a";
        let resumed = format!("{base}+r20261012T050000Z");
        let rows = vec![
            rec("a", base),
            rec("a", base),
            rec("a", &resumed),
            rec("b", base),
        ];
        let kept = latest_run_per_group(rows, |r| r.s("g").to_string());
        let ids: Vec<(String, String)> = kept
            .iter()
            .map(|r| (r.s("g").to_string(), r.s("run_id").to_string()))
            .collect();
        assert_eq!(
            ids,
            vec![
                ("a".to_string(), resumed),
                ("b".to_string(), base.to_string())
            ]
        );
    }
}

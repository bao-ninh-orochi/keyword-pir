//! Row selection (design 09 section 8): which rows may reach a paper table.
//!
//! A row counts only if `contract = 1`, `path = typed` and `insecure = 0` (when
//! the bench has those columns), and, for the `answer` bench, if it also passes
//! [`is_conforming`], the report's own defence in depth against a hand-edited
//! CSV. Per `(recipe, variant, machine, table)` only the latest `run_id` is kept
//! and its repeats are averaged. A repeat that disagrees on a size is an error.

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

/// True if an `answer` row meets the numbers of the measurement contract.
pub fn is_conforming(r: &Rec) -> bool {
    r.u("sample_size") == Some(CONTRACT_SAMPLES)
        && r.f("warmup_s") == Some(CONTRACT_WARMUP_S)
        && r.f("measurement_s") == Some(CONTRACT_MEASUREMENT_S)
        && r.s("rustc").starts_with("rustc 1.85.0")
        && r.s("rustflags") == "none"
        && matches!(r.s("target_features"), "sse2" | "neon" | "none")
}

/// Why an answer row is not conforming, for the message of a violation.
fn nonconformity(r: &Rec) -> String {
    let mut why = Vec::new();
    if r.u("sample_size") != Some(CONTRACT_SAMPLES) {
        why.push(format!("sample_size={}", r.s("sample_size")));
    }
    if r.f("warmup_s") != Some(CONTRACT_WARMUP_S) {
        why.push(format!("warmup_s={}", r.s("warmup_s")));
    }
    if r.f("measurement_s") != Some(CONTRACT_MEASUREMENT_S) {
        why.push(format!("measurement_s={}", r.s("measurement_s")));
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
    why.join(", ")
}

/// Select the rows of `table` (`t2`, `t3`, `setup`, `exp`, `dev`; `None` takes
/// every table) from `rows`.
///
/// `bench` is `answer`, `setup`, `params` or `expansion`; only `answer` rows are
/// checked with [`is_conforming`]. `label` names the source in messages.
pub fn select(rows: &[Rec], table: Option<&str>, bench: &str, label: &str) -> Selection {
    let mut sel = Selection::default();
    // (recipe, variant, machine) -> run_id -> rows
    let mut groups: BTreeMap<(String, String, String), BTreeMap<String, Vec<Rec>>> =
        BTreeMap::new();
    for r in rows {
        if table.is_some_and(|t| r.s("table") != t) {
            continue;
        }
        let recipe = r.s("recipe").to_string();
        let variant = r.variant();
        let mut why: Vec<String> = Vec::new();
        if r.flag("contract") == Some(false) {
            let reasons = r.s("non_contract");
            why.push(if reasons.is_empty() {
                "contract = 0".to_string()
            } else {
                format!("contract = 0 ({reasons})")
            });
        }
        if r.get("path").is_some() && r.s("path") != "typed" {
            why.push(format!("path = {}", r.s("path")));
        }
        if r.flag("insecure") == Some(true) {
            why.push("insecure = 1".to_string());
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
        if bench == "answer" && r.flag("contract") == Some(true) && !is_conforming(r) {
            sel.issues.push(Issue::new(
                Severity::Fail,
                IssueKind::ContractViolation,
                format!(
                    "{label}: {variant} run {}: a row claims contract = 1 but does not meet it ({})",
                    r.s("run_id"),
                    nonconformity(r)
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

    // Latest run per (recipe, variant, machine); then the latest machine per variant.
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
        check_cell(&cell, label, &mut sel.issues);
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

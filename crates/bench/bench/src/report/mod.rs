//! The report generator (`docs/paper-numbers.md`).
//!
//! It turns the bench CSVs into everything the evaluation of the paper needs:
//! `tables.tex` (the bodies of Tables II, III and IV), `setup.tex` (Table V and the
//! phases of LanePIR), `summary.md`, `est-map.md` (ID, value, paper location),
//! `figures/data/e2_expansion.csv`, the drift table and a prose-claims audit. It
//! works on CSV *text* by column name; the schema is `keyword_pir_recipe::result`
//! (D81 (1): a variant id or adapter expression reads `;` in place of `,`).
//!
//! ```text
//! ReportInput (parsed CSVs, pins, external CSVs)  --generate-->  Report (files, issues)
//! load(&ReportOptions)  reads the files;  write(&Report, dir)  writes them
//! ```
//!
//! **Row selection** ([`select`]): only `contract = 1`, `path = typed`,
//! `insecure = 0` rows (a blank flag excludes a row); the latest `run_id` per
//! `(recipe, variant, machine, table)`; repeats within that run averaged. The cost
//! tables are read from the `answer.csv` of `table2_from` (and, in the earlier
//! two-machine layout, of `table3_from`): one selection holds every variant, tagged
//! `t2` or `t3`, and each table takes its rows by recipe, not by tag. The setup
//! table reads `setup.csv` from every `--setup-from` directory (the paper run split
//! the 256 B and the 1024 B setup over two instances). A table with no source is
//! not requested, and `--verify` then does not ask for its rows. With
//! `dev = true` the `table = dev` rows stand in and no paper table is expected.
//!
//! **Baselines.** The paper compares its own implementations only, so the tables
//! always print native rows. `baselines/` (the authors' code) feeds the [`drift`]
//! table alone.
//!
//! **Verify.** [`Report::exit_code`] is 0 for a clean report, 4 for a contract
//! violation, a missing or incomplete row, pin drift, a bad CSV, a profile mix or a
//! session mismatch, and 6 when only the expansion gate (D70) fails.

pub mod csv;
pub mod drift;
pub mod expansion;
pub mod ids;
pub mod model;
pub mod print;
pub mod select;
pub mod values;

mod generate;
mod io;
mod render;

pub use csv::{Csv, Rec, RecExt, ReportError};
pub use drift::{DriftStatus, DriftTable, External};
pub use ids::{IdEntry, paper_id_set, paper_ids};

use keyword_pir_recipe::PinValue;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

pub use generate::generate;
pub use io::{drift_only, load, run, write};

/// How bad an [`Issue`] is. `--verify` fails on [`Severity::Fail`] only.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Severity {
    /// Worth reading.
    Warn,
    /// Makes `--verify` exit non-zero.
    Fail,
}

/// What an [`Issue`] is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum IssueKind {
    /// A row claims `contract = 1` but does not meet the measurement contract.
    ContractViolation,
    /// A variant the table needs has no contract row.
    MissingRow,
    /// A contract row lacks a column that a table cell needs.
    IncompleteRow,
    /// A row's `rho`, `lanes` or other pinned value differs from the recipe's `[expect]`.
    PinDrift,
    /// The expansion study left the D70 band.
    ExpansionGate,
    /// One cell mixes the reference and fast profiles.
    ProfileMix,
    /// The contract mean and the measurement-only mean differ by more than 2 percent.
    MeanMismatch,
    /// The runs of one report come from different git commits.
    CommitMismatch,
    /// A run was measured on a dirty tree.
    DirtyCommit,
    /// Repeats of one run disagree on a size.
    RepeatDisagreement,
    /// Rows of one variant come from more than one machine.
    MultipleMachines,
    /// A CSV could not be read.
    BadCsv,
    /// Setup rows are not three single-threaded reference trials, or digests differ.
    SetupContract,
    /// A baseline did not run in the session of its native rows.
    Session,
    /// The paper given with `--paper` is not the one the contract was read from.
    PaperMismatch,
}

/// A problem found in the inputs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Issue {
    /// Severity.
    pub severity: Severity,
    /// Kind.
    pub kind: IssueKind,
    /// A sentence naming the file, variant and values.
    pub message: String,
}

impl Issue {
    /// A new issue.
    pub fn new(severity: Severity, kind: IssueKind, message: String) -> Self {
        Issue {
            severity,
            kind,
            message,
        }
    }
}

/// `--baselines native|external|both`: whether the authors' code is compared.
///
/// The tables print native rows in every mode; the mode only decides whether the
/// drift table is computed when a `baselines/` directory exists (`native` skips it).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BaselineMode {
    /// No drift comparison.
    Native,
    /// Compare with the authors' code.
    External,
    /// Compare with the authors' code (the default).
    #[default]
    Both,
}

impl std::str::FromStr for BaselineMode {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, String> {
        match s {
            "native" => Ok(BaselineMode::Native),
            "external" => Ok(BaselineMode::External),
            "both" => Ok(BaselineMode::Both),
            _ => Err(format!(
                "--baselines is native, external or both, not `{s}`"
            )),
        }
    }
}

/// The variants each table needs: the 26 of the paper run (13 rows at 256 B and
/// 1024 B, with `,d3` for the BFF constructions, D115).
///
/// The recipes tagged for each table list a superset (the `,d4` variants the run
/// dropped); a test checks that every variant named here is a recipe variant.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Expected {
    /// Answer variants: Tables II, III and IV.
    pub answer: Vec<String>,
    /// Setup variants: Table V.
    pub setup: Vec<String>,
}

impl Default for Expected {
    fn default() -> Self {
        let all: Vec<String> = model::ROWS
            .iter()
            .flat_map(|r| model::SIZES.map(|vb| r.variant(vb)))
            .collect();
        Expected {
            answer: all.clone(),
            setup: all,
        }
    }
}

/// Options of [`generate`] and [`run`].
#[derive(Clone, Debug, Default)]
pub struct ReportOptions {
    /// The results directory. `params.csv`, `expansion.csv`, `appb.csv`,
    /// `setup.csv` and `baselines/` are read from here only when the directory
    /// that owns them is not given (see [`ReportOptions::params_dir`],
    /// [`ReportOptions::expansion_dir`], [`ReportOptions::setup_dirs`] and
    /// [`ReportOptions::baselines_dir`]).
    pub results_dir: PathBuf,
    /// `--table2-from`: the directory whose `answer.csv` feeds Tables II to IV.
    pub table2_from: Option<PathBuf>,
    /// `--table3-from`: a second directory with `answer.csv` rows (the earlier
    /// two-machine layout); its rows join those of `table2_from`.
    pub table3_from: Option<PathBuf>,
    /// `--setup-from`, repeatable: the directories whose `setup.csv` feeds Table V.
    /// Without it `table3_from`, else `results_dir`.
    pub setup_from: Vec<PathBuf>,
    /// Where the report is written (the library's [`write()`] takes it as an argument).
    pub out_dir: Option<PathBuf>,
    /// `--baselines`.
    pub baselines: BaselineMode,
    /// `--session`: a native row and its external pair must share a `run_id`.
    pub session: bool,
    /// `--verify`.
    pub verify: bool,
    /// `--dev`: read `table = dev` rows, expect no paper table.
    pub dev: bool,
    /// The existing `paper/main/figures/data/e2_expansion.csv`, for the D70 gate.
    pub figure_baseline: Option<PathBuf>,
    /// `--paper`: the `main.tex` whose sha256 is compared with [`ids::PAPER_SHA256`].
    pub paper: Option<PathBuf>,
    /// The `recipes/` directory, for the `[expect]` pins; the embedded recipes
    /// when it is not a directory. `None` reads no pins.
    pub recipes_dir: Option<PathBuf>,
    /// The variants each table needs.
    pub expected: Expected,
}

impl ReportOptions {
    /// Where `params.csv` is read: `table2_from`, else `table3_from`, else `results_dir`.
    pub fn params_dir(&self) -> &Path {
        self.table2_from
            .as_deref()
            .or(self.table3_from.as_deref())
            .unwrap_or(&self.results_dir)
    }

    /// Where `expansion.csv` and `appb.csv` are read (the answer machine runs the
    /// studies): `table2_from`, else `results_dir`.
    pub fn expansion_dir(&self) -> &Path {
        self.table2_from.as_deref().unwrap_or(&self.results_dir)
    }

    /// Where `setup.csv` is read: every `--setup-from`, else `table3_from`, else `results_dir`.
    pub fn setup_dirs(&self) -> Vec<PathBuf> {
        if self.setup_from.is_empty() {
            vec![
                self.table3_from
                    .clone()
                    .unwrap_or_else(|| self.results_dir.clone()),
            ]
        } else {
            self.setup_from.clone()
        }
    }

    /// Where `baselines/` is read: `table3_from`, else `results_dir`.
    pub fn baselines_dir(&self) -> PathBuf {
        self.table3_from
            .as_deref()
            .unwrap_or(&self.results_dir)
            .join("baselines")
    }

    /// The directories whose `answer.csv` feeds the cost tables (each once).
    pub fn answer_dirs(&self) -> Vec<PathBuf> {
        let mut dirs: Vec<PathBuf> = self.table2_from.iter().cloned().collect();
        if let Some(d) = &self.table3_from {
            if !dirs.contains(d) {
                dirs.push(d.clone());
            }
        }
        dirs
    }
}

/// The pins of the recipes: variant id (with the comma) to `[expect]` values.
pub type Pins = BTreeMap<String, BTreeMap<String, PinValue>>;

/// Everything [`generate`] reads, already parsed.
#[derive(Clone, Debug, Default)]
pub struct ReportInput {
    /// `answer.csv` rows of every answer directory; `None` if no table was requested.
    pub answer: Option<Vec<Rec>>,
    /// `setup.csv` rows.
    pub setup: Vec<Rec>,
    /// `params.csv` rows.
    pub params: Vec<Rec>,
    /// `expansion.csv` rows.
    pub expansion: Vec<Rec>,
    /// `appb.csv` rows (columns `seed`, `lanes`, `count`, `m`).
    pub appb: Vec<Rec>,
    /// The authors' code's CSVs.
    pub external: External,
    /// `[expect]` pins by variant id.
    pub pins: Pins,
    /// The existing figure file, for the D70 gate.
    pub figure_baseline: Option<Csv>,
    /// A sentence if the file given with `--paper` is not the recorded paper.
    pub paper_mismatch: Option<String>,
    /// Files that could not be read, with the reason: rendered inline in
    /// `summary.md` as `error reading <file>` and failing `--verify`.
    pub load_errors: Vec<(String, String)>,
}

/// One computed ID with how the paper's current string compares.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AuditRow {
    /// The ID.
    pub id: String,
    /// The recomputed text, if the inputs were run.
    pub computed: Option<String>,
    /// What the paper prints today (`""` if nothing; a leading `~` marks prose).
    pub current: String,
    /// The comparison.
    pub result: AuditResult,
}

/// The comparison of a recomputed value with the paper's current one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AuditResult {
    /// The printed strings are equal.
    Pass,
    /// They differ: the paper text needs the new value.
    Differs,
    /// The inputs were not run.
    NotRun,
    /// The paper states it in words; read the two side by side.
    Prose,
    /// The paper prints nothing for this ID yet.
    New,
}

impl AuditResult {
    /// `PASS`, `DIFFERS`, `NOT RUN`, `PROSE` or `NEW`.
    pub fn as_str(self) -> &'static str {
        match self {
            AuditResult::Pass => "PASS",
            AuditResult::Differs => "DIFFERS",
            AuditResult::NotRun => "NOT RUN",
            AuditResult::Prose => "PROSE",
            AuditResult::New => "NEW",
        }
    }
}

/// The result of [`generate`].
#[derive(Clone, Debug, Default)]
pub struct Report {
    /// Output files by relative path: `summary.md`, `tables.tex`, `est-map.md`,
    /// `setup.tex`, `figures/data/e2_expansion.csv`, and `drift.md` / `drift.csv`
    /// when an external run was read.
    pub files: BTreeMap<String, String>,
    /// Problems, in the order found.
    pub issues: Vec<Issue>,
    /// The recomputed text of every ID that could be computed.
    pub values: BTreeMap<String, String>,
    /// One row per ID.
    pub audit: Vec<AuditRow>,
    /// The drift table (empty without an external run).
    pub drift: DriftTable,
}

impl Report {
    /// The issues that fail `--verify`.
    pub fn failures(&self) -> Vec<&Issue> {
        self.issues
            .iter()
            .filter(|i| i.severity == Severity::Fail)
            .collect()
    }

    /// The process exit code: 0, or with `verify` 4 (a failure other than the
    /// expansion gate) or 6 (the expansion gate alone).
    pub fn exit_code(&self, verify: bool) -> i32 {
        if !verify {
            return 0;
        }
        let fails = self.failures();
        if fails.is_empty() {
            0
        } else if fails.iter().all(|i| i.kind == IssueKind::ExpansionGate) {
            6
        } else {
            4
        }
    }
}

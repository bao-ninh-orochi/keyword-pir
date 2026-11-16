//! The report generator (design 09 sections 8 to 10, `docs/paper-numbers.md`).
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

mod render;

pub use csv::{Csv, Rec, RecExt, ReportError};
pub use drift::{DriftStatus, DriftTable, External};
pub use ids::{IdEntry, paper_id_set, paper_ids};

use keyword_pir_recipe::PinValue;
use select::Selection;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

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

fn usable(r: &Rec) -> bool {
    r.flag("insecure") != Some(true)
        && (r.get("path").is_none() || r.s("path") == "typed")
        && r.flag("contract") != Some(false)
}

/// Compare a row with the pins of its variant: `rho`, `omega`, `lanes`, `w`,
/// `cells_total` (also spelled `n_cells`) and `expansion`.
fn pin_issues(sel: &Selection, pins: &Pins, label: &str, out: &mut Vec<Issue>) {
    for (variant, cell) in &sel.cells {
        let Some(table) = pins.get(variant) else {
            continue;
        };
        for (key, want) in table {
            let col = match key.as_str() {
                "rho" | "omega" | "lanes" | "w" | "expansion" | "cells_total" => key.as_str(),
                "n_cells" => "cells_total",
                _ => continue,
            };
            let got = cell.s(col);
            let same = match want {
                PinValue::Int(i) => cell.u(col).is_some_and(|g| i64::try_from(g) == Ok(*i)),
                PinValue::Float(x) => cell.f(col).is_some_and(|g| (g - x).abs() < 5e-4),
                PinValue::Str(s) => got == s,
                PinValue::Bool(_) => true,
            };
            if !same {
                out.push(Issue::new(
                    Severity::Fail,
                    IssueKind::PinDrift,
                    format!("{label}: {variant}: `{col}` = {got} but the recipe pins {want}"),
                ));
            }
        }
    }
}

fn missing_rows(sel: &Selection, want: &[String], label: &str, out: &mut Vec<Issue>) {
    for v in want {
        if sel.cells.contains_key(v) {
            continue;
        }
        let why: Vec<String> = sel
            .excluded
            .iter()
            .filter(|e| &e.variant == v)
            .map(|e| e.reason.clone())
            .collect();
        let extra = if why.is_empty() {
            String::new()
        } else {
            format!(" (only excluded rows: {})", why.join("; "))
        };
        out.push(Issue::new(
            Severity::Fail,
            IssueKind::MissingRow,
            format!("{label}: no contract row for {v}{extra}"),
        ));
    }
}

/// A FAIL for every expected variant whose row lacks a column its cell needs.
fn incomplete_rows(
    found: &[(String, &'static str)],
    want: &[String],
    label: &str,
    out: &mut Vec<Issue>,
) {
    for (variant, col) in found.iter().filter(|(v, _)| want.contains(v)) {
        out.push(Issue::new(
            Severity::Fail,
            IssueKind::IncompleteRow,
            format!("{label}: {variant}: the contract row lacks column `{col}`, which a table cell needs"),
        ));
    }
}

fn setup_issues(sel: &Selection, want: &[String], dev: bool, out: &mut Vec<Issue>) {
    if !dev {
        missing_rows(sel, want, "setup", out);
    }
    for (v, cell) in &sel.cells {
        let mut trials: Vec<Option<u64>> = cell.recs.iter().map(|r| r.u("trial")).collect();
        trials.sort_unstable();
        let numbered = trials == [Some(1), Some(2), Some(3)]
            && cell.recs.iter().all(|r| r.u("trials") == Some(3));
        let trials_ok = dev || (cell.repeats() == 3 && numbered);
        let mode_ok = cell.recs.iter().all(|r| r.s("setup_mode") == "reference");
        let same = |col: &str| cell.recs.iter().all(|r| r.s(col) == cell.recs[0].s(col));
        if !trials_ok || !mode_ok {
            out.push(Issue::new(
                Severity::Fail,
                IssueKind::SetupContract,
                format!(
                    "setup: {v}: expected trials 1, 2, 3 of 3 in setup_mode reference, found {} rows (trials {:?}, {})",
                    cell.repeats(),
                    trials,
                    cell.s("setup_mode")
                ),
            ));
        }
        if !same("db_digest") || !same("hint_digest") {
            out.push(Issue::new(
                Severity::Fail,
                IssueKind::SetupContract,
                format!("setup: {v}: db_digest or hint_digest differs across the trials"),
            ));
        }
    }
}

/// Generate the report from parsed inputs. Pure: nothing is read or written.
pub fn generate(input: &ReportInput, opts: &ReportOptions) -> Report {
    let mut issues: Vec<Issue> = Vec::new();
    for (file, msg) in &input.load_errors {
        issues.push(Issue::new(
            Severity::Fail,
            IssueKind::BadCsv,
            format!("error reading {file}: {msg}"),
        ));
    }
    if let Some(msg) = &input.paper_mismatch {
        issues.push(Issue::new(
            Severity::Warn,
            IssueKind::PaperMismatch,
            msg.clone(),
        ));
    }
    let (answer_tags, setup_tags): (&[&str], &[&str]) = if opts.dev {
        (&["dev"], &["dev"])
    } else {
        (&["t2", "t3"], &["setup"])
    };
    let sel = input
        .answer
        .as_ref()
        .map(|rows| select::select_with(rows, answer_tags, "answer", "answer.csv", opts.dev));
    let sel_setup = select::select_with(&input.setup, setup_tags, "setup", "setup.csv", opts.dev);
    let sel_params = select::select(&input.params, &[], "params", "params.csv");
    if let Some(s) = &sel {
        issues.extend(s.issues.iter().cloned());
    }
    issues.extend(sel_setup.issues.iter().cloned());

    let empty = Selection::default();
    let answers = sel.as_ref().unwrap_or(&empty);

    // The runs of one report should come from one git tag.
    let commits: std::collections::BTreeSet<String> = [answers, &sel_setup]
        .into_iter()
        .flat_map(|s| s.cells.values())
        .map(|c| c.s("git_commit").trim_end_matches("-dirty").to_string())
        .collect();
    if commits.len() > 1 {
        issues.push(Issue::new(
            Severity::Warn,
            IssueKind::CommitMismatch,
            format!("the rows come from the git commits {commits:?}: all runs of a report should come from one git tag"),
        ));
    }

    // Drift against the authors' code.
    let drift = if opts.baselines != BaselineMode::Native && !input.external.is_empty() {
        drift::compute(answers, &input.external, opts.session)
    } else {
        DriftTable::default()
    };
    issues.extend(drift.issues.iter().cloned());

    let model = model::build(answers);
    let setup_model = model::build_setup(&sel_setup);

    // The study CSVs are appended to by every run: keep this scale's rows, and per
    // group only those of the latest run (a resumed study is not counted twice).
    let study_tag = if opts.dev { "dev" } else { "exp" };
    let exp_rows = select::latest_run_per_group(
        input
            .expansion
            .iter()
            .filter(|r| usable(r) && r.s("table") == study_tag)
            .cloned()
            .collect(),
        |r| {
            (
                r.s("policy").to_string(),
                r.s("lanes_requested").to_string(),
            )
        },
    );
    let exp = expansion::summarize(&exp_rows);
    if let Some(old) = &input.figure_baseline {
        issues.extend(expansion::gate(&exp, old));
    }
    let appb_rows = select::latest_run_per_group(
        input
            .appb
            .iter()
            .filter(|r| usable(r) && r.s("table") == study_tag)
            .cloned()
            .collect(),
        |r| r.s("lanes").to_string(),
    );

    let ctx = values::Ctx {
        sel: answers,
        m: &model,
        setup: &sel_setup,
        sm: &setup_model,
        params: &sel_params,
        exp: &exp,
        appb: &appb_rows,
        drift: &drift,
    };
    let vals = values::compute(&ctx);

    // Verify: missing and incomplete rows, pin drift, setup contract.
    if !opts.dev {
        if let Some(s) = &sel {
            missing_rows(s, &opts.expected.answer, "answer", &mut issues);
            incomplete_rows(
                &model::incomplete(&model),
                &opts.expected.answer,
                "answer",
                &mut issues,
            );
            pin_issues(s, &input.pins, "answer", &mut issues);
        }
    }
    if !input.setup.is_empty() {
        setup_issues(&sel_setup, &opts.expected.setup, opts.dev, &mut issues);
        incomplete_rows(
            &model::setup_incomplete(&setup_model),
            &opts.expected.setup,
            "setup",
            &mut issues,
        );
    }

    let audit = render::audit(&vals);
    let mut files = BTreeMap::new();
    let parts = render::Parts {
        opts,
        sel: sel.as_ref(),
        setup: &sel_setup,
        m: &model,
        sm: &setup_model,
        exp: &exp,
        drift: &drift,
        issues: &issues,
        audit: &audit,
    };
    files.insert("tables.tex".to_string(), render::tables_tex(&parts));
    files.insert("setup.tex".to_string(), render::setup_tex(&parts));
    files.insert("summary.md".to_string(), render::summary(&parts));
    files.insert("est-map.md".to_string(), render::est_map(&audit));
    files.insert(
        "figures/data/e2_expansion.csv".to_string(),
        expansion::figure_csv(&exp),
    );
    if !drift.rows.is_empty() {
        files.insert("drift.md".to_string(), drift.to_markdown());
        files.insert("drift.csv".to_string(), drift.to_csv());
    }
    Report {
        files,
        issues,
        values: vals,
        audit,
        drift,
    }
}

// ---------------------------------------------------------------------------
// Files
// ---------------------------------------------------------------------------

fn read_csv(path: &Path, errors: &mut Vec<(String, String)>) -> Option<Csv> {
    let name = path.display().to_string();
    match std::fs::read_to_string(path) {
        Err(e) => {
            if path.exists() {
                errors.push((name, e.to_string()));
            }
            None
        }
        Ok(text) => match Csv::parse(&name, &text) {
            Ok(c) => Some(c),
            Err(e) => {
                errors.push((name, e.to_string()));
                None
            }
        },
    }
}

/// The pins of recipe texts `(stem, text)` as variant ids.
fn pins_of(
    texts: impl IntoIterator<Item = (String, String, String)>,
    errors: &mut Vec<(String, String)>,
) -> Pins {
    let mut pins = Pins::new();
    for (stem, text, name) in texts {
        match keyword_pir_recipe::pins::read_pins(&text) {
            Err(e) => errors.push((name, e.to_string())),
            Ok(map) => {
                for (key, table) in map {
                    if !table.is_empty() {
                        pins.insert(format!("{stem}@{key}"), table);
                    }
                }
            }
        }
    }
    pins
}

/// Read the pins of every `recipes/*.toml` into variant ids; a directory that
/// cannot be listed is an error, not an empty pin set.
fn read_pins(dir: &Path, errors: &mut Vec<(String, String)>) -> Pins {
    let entries = match std::fs::read_dir(dir) {
        Ok(e) => e,
        Err(e) => {
            errors.push((dir.display().to_string(), e.to_string()));
            return Pins::new();
        }
    };
    let mut files: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "toml"))
        .collect();
    files.sort();
    let mut texts = Vec::new();
    for f in files {
        let Some(stem) = f.file_stem().and_then(|s| s.to_str()).map(String::from) else {
            continue;
        };
        match std::fs::read_to_string(&f) {
            Err(e) => errors.push((f.display().to_string(), e.to_string())),
            Ok(text) => texts.push((stem, text, f.display().to_string())),
        }
    }
    pins_of(texts, errors)
}

/// The pins of the recipes embedded in the binary.
fn embedded_pins(errors: &mut Vec<(String, String)>) -> Pins {
    pins_of(
        keyword_pir_zoo::EMBEDDED.iter().map(|(stem, text)| {
            (
                (*stem).to_string(),
                (*text).to_string(),
                format!("embedded recipe {stem}"),
            )
        }),
        errors,
    )
}

fn external_of(b: &Path, errors: &mut Vec<(String, String)>) -> External {
    External {
        ikpir: read_csv(
            &b.join("ikpir/ikpir-server/ikpir_headtohead_server_answer.csv"),
            errors,
        ),
        kpir_index: read_csv(&b.join("kpir/kpir-index/kpir_headtohead.csv"), errors),
        chalamet: read_csv(&b.join("chalamet/chalamet_server_answer.csv"), errors),
        provenance: read_csv(&b.join("baselines_provenance.csv"), errors),
    }
}

/// The rows of `answer.csv` of every directory; a directory without the file is an error.
fn read_answers(dirs: &[PathBuf], errors: &mut Vec<(String, String)>) -> Vec<Rec> {
    let mut rows = Vec::new();
    for d in dirs {
        let p = d.join("answer.csv");
        if !p.exists() {
            errors.push((p.display().to_string(), "no such file".to_string()));
        }
        rows.extend(read_csv(&p, errors).map(|c| c.rows).unwrap_or_default());
    }
    rows
}

/// Read the inputs named by `opts`. A file that is absent is "not run"; a file
/// that exists but cannot be read or parsed becomes a [`ReportInput::load_errors`]
/// entry (rendered as `error reading <file>`, failing `--verify`). A `--setup-from`
/// directory without `setup.csv` is an error.
pub fn load(opts: &ReportOptions) -> ReportInput {
    let mut errors = Vec::new();
    let rows = |path: PathBuf, errors: &mut Vec<(String, String)>| -> Vec<Rec> {
        read_csv(&path, errors).map(|c| c.rows).unwrap_or_default()
    };
    let dirs = opts.answer_dirs();
    let answer = (!dirs.is_empty()).then(|| read_answers(&dirs, &mut errors));
    let mut setup = Vec::new();
    for d in opts.setup_dirs() {
        let p = d.join("setup.csv");
        if !opts.setup_from.is_empty() && !p.exists() {
            errors.push((p.display().to_string(), "no such file".to_string()));
        }
        setup.extend(rows(p, &mut errors));
    }
    let params = rows(opts.params_dir().join("params.csv"), &mut errors);
    let expansion = rows(opts.expansion_dir().join("expansion.csv"), &mut errors);
    let appb = rows(opts.expansion_dir().join("appb.csv"), &mut errors);
    let external = external_of(&opts.baselines_dir(), &mut errors);
    let pins = match &opts.recipes_dir {
        Some(d) if !opts.dev && d.is_dir() => read_pins(d, &mut errors),
        Some(_) if !opts.dev => embedded_pins(&mut errors),
        _ => Pins::new(),
    };
    let figure_baseline = opts
        .figure_baseline
        .as_ref()
        .and_then(|p| read_csv(p, &mut errors));
    let paper_mismatch = opts.paper.as_ref().and_then(|p| match std::fs::read(p) {
        Err(e) => {
            errors.push((p.display().to_string(), e.to_string()));
            None
        }
        Ok(bytes) => ids::check_paper(&bytes).err(),
    });
    ReportInput {
        answer,
        setup,
        params,
        expansion,
        appb,
        external,
        pins,
        figure_baseline,
        paper_mismatch,
        load_errors: errors,
    }
}

/// Read the inputs and generate the report.
pub fn run(opts: &ReportOptions) -> Report {
    generate(&load(opts), opts)
}

/// Write every file of the report under `dir`.
///
/// # Errors
/// [`ReportError::Io`] if a directory or file cannot be written.
pub fn write(report: &Report, dir: &Path) -> Result<(), ReportError> {
    for (name, text) in &report.files {
        let path = dir.join(name);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| ReportError::Io(format!("{}: {e}", parent.display())))?;
        }
        std::fs::write(&path, text)
            .map_err(|e| ReportError::Io(format!("{}: {e}", path.display())))?;
    }
    Ok(())
}

/// Compute only the drift table (the `drift` subcommand): the native rows of the
/// answer directories (`table2_from` and `table3_from`, else `results_dir`) against
/// the `baselines/` directory. Writes nothing.
///
/// The check is strict: a file that cannot be read, an answer directory without
/// `answer.csv` and a run in which nothing was compared are [`Severity::Fail`]
/// issues of the returned table, so the subcommand cannot pass on an empty input.
pub fn drift_only(opts: &ReportOptions) -> (DriftTable, Vec<(String, String)>) {
    let mut errors = Vec::new();
    let mut dirs = opts.answer_dirs();
    if dirs.is_empty() {
        dirs.push(opts.results_dir.clone());
    }
    let rows = read_answers(&dirs, &mut errors);
    let tags: &[&str] = if opts.dev { &["dev"] } else { &["t2", "t3"] };
    let sel = select::select_with(&rows, tags, "answer", "answer.csv", opts.dev);
    let external = external_of(&opts.baselines_dir(), &mut errors);
    let mut table = drift::compute(&sel, &external, opts.session);
    for (f, e) in &errors {
        table.issues.push(Issue::new(
            Severity::Fail,
            IssueKind::BadCsv,
            format!("error reading {f}: {e}"),
        ));
    }
    if table.compared() == 0 {
        table.issues.push(Issue::new(
            Severity::Fail,
            IssueKind::MissingRow,
            "drift: nothing was compared (no native row has an external twin)".to_string(),
        ));
    }
    (table, errors)
}

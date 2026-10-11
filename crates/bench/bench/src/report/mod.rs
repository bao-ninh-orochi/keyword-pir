//! The report generator (design 09 sections 8 to 10, `docs/paper-numbers.md`).
//!
//! It turns the bench CSVs into everything the paper needs: `tables.tex` (the
//! bodies of Tables II and III), `summary.md`, `est-map.md` (ID, value, paper
//! location), `setup.tex`, `figures/data/e2_expansion.csv`, the drift table and
//! a prose-claims audit. It works on CSV *text* by column name; the schema is
//! `keyword_pir_recipe::result` (D81 (1): a variant id or adapter expression
//! reads `;` in place of `,`).
//!
//! ```text
//! ReportInput (parsed CSVs, pins, external CSVs)  --generate-->  Report (files, issues)
//! load(&ReportOptions)  reads the files;  write(&Report, dir)  writes them
//! ```
//!
//! **Row selection** (09 section 8, [`select`]): only `contract = 1`, `path =
//! typed`, `insecure = 0` rows; the latest `run_id` per `(recipe, variant,
//! machine, table)`; repeats within that run averaged. **Table II** is read from
//! `table2_from`, **Table III** from `table3_from` (D70): the two runs come from
//! the same git tag but may be different VMs. A table with no source directory
//! is not requested, and `--verify` then does not ask for its rows. With
//! `dev = true` the `table = dev` rows stand in for both tables and no paper
//! table is expected.
//!
//! **Baselines.** [`BaselineMode::Both`] (the default) prints native Table III
//! rows unless the drift check FAILs; see [`drift`] for the rule.
//!
//! **Verify.** [`Report::exit_code`] is 0 for a clean report, 4 for a contract
//! violation, a missing row, pin drift, a bad CSV, a profile mix or a session
//! mismatch, and 6 when only the expansion gate (D70) fails.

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
    /// A row's `rho`, `lanes` or other pinned value differs from the recipe's `[expect]`.
    PinDrift,
    /// The expansion study left the D70 band.
    ExpansionGate,
    /// One cell mixes the reference and fast profiles.
    ProfileMix,
    /// The contract mean and the measurement-only mean differ by more than 2 percent.
    MeanMismatch,
    /// The two table runs come from different git commits.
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

/// `--baselines native|external|both`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BaselineMode {
    /// Native rows only.
    Native,
    /// The authors' code for every pair row that has one.
    External,
    /// Native, with the authors' code where the drift check FAILs (the default).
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

/// The variants each table needs (design 09 section 11 with D113: 23, 12 and 4).
///
/// The default is the paper's list. It mirrors what `keyword-pir-bench list`
/// prints for the recipes tagged for each table; PR 9b adds a test that compares
/// the two, so the recipe files stay the single source (D36).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Expected {
    /// Table II variants.
    pub t2: Vec<String>,
    /// Table III variants.
    pub t3: Vec<String>,
    /// Setup variants.
    pub setup: Vec<String>,
}

impl Default for Expected {
    fn default() -> Self {
        let mut t2 = Vec::new();
        for s in ["s", "f"] {
            for vb in [256, 1024] {
                for d in [3, 4] {
                    t2.push(format!("kpir-kvs-{s}@{vb},d{d}"));
                }
            }
        }
        for s in ["s", "f"] {
            for vb in [256, 1024] {
                for d in [3, 4] {
                    t2.push(format!("ibff-{s}@{vb},d{d}"));
                }
            }
        }
        for v in [
            "ibff-hom-f@256,d3",
            "ibff-hom-f@1024,d3",
            "chalamet-layout-f@256",
            "chalamet-layout-f@1024",
            "lanepir-s@256",
            "lanepir-f@256",
            "lanepir-s@1024",
        ] {
            t2.push(v.to_string());
        }
        let mut t3 = Vec::new();
        for r in [
            "kpir-index-s",
            "risepir-s",
            "risepir-f",
            "lanepir-s",
            "lanepir-f",
            "chalamet-f",
        ] {
            for vb in [256, 1024] {
                t3.push(format!("{r}@{vb}"));
            }
        }
        let mut setup = Vec::new();
        for r in ["lanepir-s", "lanepir-f"] {
            for vb in [256, 1024] {
                setup.push(format!("{r}@{vb}"));
            }
        }
        Expected { t2, t3, setup }
    }
}

/// Options of [`generate`] and [`run`].
#[derive(Clone, Debug, Default)]
pub struct ReportOptions {
    /// The results directory. `params.csv`, `expansion.csv`, `appb.csv`,
    /// `setup.csv` and `baselines/` are read from here only when the table
    /// directory that owns them is not given (see [`ReportOptions::params_dir`],
    /// [`ReportOptions::expansion_dir`] and [`ReportOptions::setup_dir`]); on a
    /// single machine all three are this directory.
    pub results_dir: PathBuf,
    /// `--table2-from`: the directory whose `answer.csv` feeds Table II.
    pub table2_from: Option<PathBuf>,
    /// `--table3-from`: the directory whose `answer.csv` feeds Table III.
    pub table3_from: Option<PathBuf>,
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
    /// The `recipes/` directory, for the `[expect]` pins.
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

    /// Where `expansion.csv` and `appb.csv` are read (the Table II machine runs the
    /// studies): `table2_from`, else `results_dir`.
    pub fn expansion_dir(&self) -> &Path {
        self.table2_from.as_deref().unwrap_or(&self.results_dir)
    }

    /// Where `setup.csv` and `baselines/` are read (the Table III machine runs the
    /// setup study and the authors' code): `table3_from`, else `results_dir`.
    pub fn setup_dir(&self) -> &Path {
        self.table3_from.as_deref().unwrap_or(&self.results_dir)
    }
}

/// The pins of the recipes: variant id (with the comma) to `[expect]` values.
pub type Pins = BTreeMap<String, BTreeMap<String, PinValue>>;

/// Everything [`generate`] reads, already parsed.
#[derive(Clone, Debug, Default)]
pub struct ReportInput {
    /// `answer.csv` rows of `--table2-from`; `None` if Table II was not requested.
    pub table2: Option<Vec<Rec>>,
    /// `answer.csv` rows of `--table3-from`; `None` if Table III was not requested.
    pub table3: Option<Vec<Rec>>,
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

fn setup_issues(sel: &Selection, want: &[String], dev: bool, out: &mut Vec<Issue>) {
    if !dev {
        missing_rows(sel, want, "setup", out);
    }
    for (v, cell) in &sel.cells {
        let trials_ok = dev || cell.repeats() == 3;
        let mode_ok = cell.recs.iter().all(|r| r.s("setup_mode") == "reference");
        let same = |col: &str| cell.recs.iter().all(|r| r.s(col) == cell.recs[0].s(col));
        if !trials_ok || !mode_ok {
            out.push(Issue::new(
                Severity::Fail,
                IssueKind::SetupContract,
                format!(
                    "setup: {v}: expected 3 trials in setup_mode reference, found {} trials ({})",
                    cell.repeats(),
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
    let (tag2, tag3, tag_setup) = if opts.dev {
        ("dev", "dev", "dev")
    } else {
        ("t2", "t3", "setup")
    };
    let empty = Selection::default();
    let sel2 = input
        .table2
        .as_ref()
        .map(|rows| select::select(rows, Some(tag2), "answer", "table2-from"));
    let sel3 = input
        .table3
        .as_ref()
        .map(|rows| select::select(rows, Some(tag3), "answer", "table3-from"));
    let sel_setup = select::select(&input.setup, Some(tag_setup), "setup", "setup.csv");
    let sel_params = select::select(&input.params, None, "params", "params.csv");
    for s in [&sel2, &sel3].into_iter().flatten() {
        issues.extend(s.issues.iter().cloned());
    }
    issues.extend(sel_setup.issues.iter().cloned());

    let t2 = sel2.as_ref().unwrap_or(&empty);
    let t3 = sel3.as_ref().unwrap_or(&empty);

    // The two table runs should come from one git tag.
    if let (Some(a), Some(b)) = (&sel2, &sel3) {
        let commits = |s: &Selection| -> std::collections::BTreeSet<String> {
            s.cells
                .values()
                .map(|c| c.s("git_commit").trim_end_matches("-dirty").to_string())
                .collect()
        };
        let (ca, cb) = (commits(a), commits(b));
        if !ca.is_empty() && !cb.is_empty() && ca != cb {
            issues.push(Issue::new(
                Severity::Warn,
                IssueKind::CommitMismatch,
                format!("table2-from is at {ca:?} but table3-from is at {cb:?}: both runs should come from one git tag"),
            ));
        }
    }

    // Drift and the Table III rule.
    let drift = if opts.baselines != BaselineMode::Native && !input.external.is_empty() {
        drift::compute(t3, &input.external, opts.session)
    } else {
        DriftTable::default()
    };
    issues.extend(drift.issues.iter().cloned());

    let m2 = model::build_t2(t2);
    let m3 = model::build_t3(t3, &input.external, &drift, opts.baselines);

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
        t2,
        t3,
        m2: &m2,
        m3: &m3,
        setup: &sel_setup,
        params: &sel_params,
        exp: &exp,
        appb: &appb_rows,
        drift: &drift,
    };
    let vals = values::compute(&ctx);

    // Verify: missing rows, pin drift, setup contract.
    if !opts.dev {
        if let Some(s) = &sel2 {
            missing_rows(s, &opts.expected.t2, "table2", &mut issues);
            pin_issues(s, &input.pins, "table2", &mut issues);
        }
        if let Some(s) = &sel3 {
            let ext_ok = |v: &str| {
                opts.baselines != BaselineMode::Native
                    && model::T3_ROWS.iter().any(|d| {
                        v.starts_with(&format!("{}@", d.recipe))
                            && d.pair.is_some_and(|p| {
                                let vb = v.rsplit('@').next().and_then(|x| x.parse().ok());
                                vb.is_some_and(|vb| input.external.vals(p.ext, vb).is_some())
                            })
                    })
            };
            let (covered, missing): (Vec<&String>, Vec<&String>) = opts
                .expected
                .t3
                .iter()
                .filter(|v| !s.cells.contains_key(*v))
                .partition(|v| ext_ok(v));
            for v in covered {
                issues.push(Issue::new(
                    Severity::Warn,
                    IssueKind::MissingRow,
                    format!("table3: no native contract row for {v}; the authors' code row is printed with a dagger"),
                ));
            }
            let missing: Vec<String> = missing.into_iter().cloned().collect();
            missing_rows(s, &missing, "table3", &mut issues);
            pin_issues(s, &input.pins, "table3", &mut issues);
        }
    }
    if !input.setup.is_empty() {
        setup_issues(&sel_setup, &opts.expected.setup, opts.dev, &mut issues);
    }

    let audit = render::audit(&vals);
    let mut files = BTreeMap::new();
    let parts = render::Parts {
        opts,
        input,
        sel2: sel2.as_ref(),
        sel3: sel3.as_ref(),
        setup: &sel_setup,
        m2: &m2,
        m3: &m3,
        exp: &exp,
        drift: &drift,
        issues: &issues,
        audit: &audit,
        values: &vals,
    };
    files.insert("tables.tex".to_string(), render::tables_tex(&parts));
    files.insert("summary.md".to_string(), render::summary(&parts));
    files.insert("est-map.md".to_string(), render::est_map(&audit));
    files.insert("setup.tex".to_string(), render::setup_tex(&sel_setup));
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

/// Read the pins of every `recipes/*.toml` into variant ids.
fn read_pins(dir: &Path, errors: &mut Vec<(String, String)>) -> Pins {
    let mut pins = Pins::new();
    let Ok(entries) = std::fs::read_dir(dir) else {
        return pins;
    };
    let mut files: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "toml"))
        .collect();
    files.sort();
    for f in files {
        let Some(stem) = f.file_stem().and_then(|s| s.to_str()).map(String::from) else {
            continue;
        };
        let name = f.display().to_string();
        match std::fs::read_to_string(&f) {
            Err(e) => errors.push((name, e.to_string())),
            Ok(text) => match keyword_pir_recipe::pins::read_pins(&text) {
                Err(e) => errors.push((name, e.to_string())),
                Ok(map) => {
                    for (key, table) in map {
                        if !table.is_empty() {
                            pins.insert(format!("{stem}@{key}"), table);
                        }
                    }
                }
            },
        }
    }
    pins
}

/// Read the inputs named by `opts`. A file that is absent is "not run"; a file
/// that exists but cannot be read or parsed becomes a [`ReportInput::load_errors`]
/// entry (rendered as `error reading <file>`, failing `--verify`).
pub fn load(opts: &ReportOptions) -> ReportInput {
    let mut errors = Vec::new();
    let rows = |path: PathBuf, errors: &mut Vec<(String, String)>| -> Vec<Rec> {
        read_csv(&path, errors).map(|c| c.rows).unwrap_or_default()
    };
    let answer = |dir: &Option<PathBuf>, errors: &mut Vec<(String, String)>| {
        dir.as_ref().map(|d| {
            let p = d.join("answer.csv");
            if !p.exists() {
                errors.push((p.display().to_string(), "no such file".to_string()));
            }
            rows(p, errors)
        })
    };
    let table2 = answer(&opts.table2_from, &mut errors);
    let table3 = answer(&opts.table3_from, &mut errors);
    let setup = rows(opts.setup_dir().join("setup.csv"), &mut errors);
    let params = rows(opts.params_dir().join("params.csv"), &mut errors);
    let expansion = rows(opts.expansion_dir().join("expansion.csv"), &mut errors);
    let appb = rows(opts.expansion_dir().join("appb.csv"), &mut errors);
    let b = opts.setup_dir().join("baselines");
    let external = External {
        ikpir: read_csv(
            &b.join("ikpir/ikpir-server/ikpir_headtohead_server_answer.csv"),
            &mut errors,
        ),
        kpir_index: read_csv(&b.join("kpir/kpir-index/kpir_headtohead.csv"), &mut errors),
        chalamet: read_csv(&b.join("chalamet/chalamet_server_answer.csv"), &mut errors),
        provenance: read_csv(&b.join("baselines_provenance.csv"), &mut errors),
    };
    let pins = match &opts.recipes_dir {
        Some(d) if !opts.dev => read_pins(d, &mut errors),
        _ => Pins::new(),
    };
    let figure_baseline = opts
        .figure_baseline
        .as_ref()
        .and_then(|p| read_csv(p, &mut errors));
    ReportInput {
        table2,
        table3,
        setup,
        params,
        expansion,
        appb,
        external,
        pins,
        figure_baseline,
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

/// Compute only the drift table (the `drift` subcommand): the native Table III
/// rows of `table3_from` against its `baselines/` directory (`results_dir` when
/// `table3_from` is not given). Writes nothing.
pub fn drift_only(opts: &ReportOptions) -> (DriftTable, Vec<(String, String)>) {
    let mut errors = Vec::new();
    let dir = opts
        .table3_from
        .clone()
        .unwrap_or_else(|| opts.results_dir.clone());
    let rows = read_csv(&dir.join("answer.csv"), &mut errors)
        .map(|c| c.rows)
        .unwrap_or_default();
    let tag = if opts.dev { "dev" } else { "t3" };
    let sel = select::select(&rows, Some(tag), "answer", "answer.csv");
    let b = opts.setup_dir().join("baselines");
    let external = External {
        ikpir: read_csv(
            &b.join("ikpir/ikpir-server/ikpir_headtohead_server_answer.csv"),
            &mut errors,
        ),
        kpir_index: read_csv(&b.join("kpir/kpir-index/kpir_headtohead.csv"), &mut errors),
        chalamet: read_csv(&b.join("chalamet/chalamet_server_answer.csv"), &mut errors),
        provenance: read_csv(&b.join("baselines_provenance.csv"), &mut errors),
    };
    (drift::compute(&sel, &external, opts.session), errors)
}

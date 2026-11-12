//! Helpers of the integration tests: a `Common` for a temporary results directory and a fixed fake environment.
#![allow(dead_code)]

use std::path::{Path, PathBuf};

use keyword_pir_bench::cli::Common;
use keyword_pir_bench::env::RunMeta;

/// Flags for a tiny-scale run into `dir`; the recipes come from the embedded copies.
pub fn common(dir: &Path, m: u64) -> Common {
    Common {
        results_dir: Some(dir.to_path_buf()),
        recipes_dir: PathBuf::from("no-such-recipes-dir"),
        dev: true,
        m: Some(m),
        value_bytes: None,
        max_mem_gb: Some(8.0),
        allow_debug: true,
        allow_unpinned: false,
        bench: false,
    }
}

/// The fixed fake environment of the golden tests (never the machine's).
pub fn fake_meta() -> RunMeta {
    RunMeta {
        run_id: "20261010T000000Z-fake".into(),
        git_commit: "0123456789ab".into(),
        machine: "fakehost | Fake CPU 3000".into(),
        cpu: "Fake CPU 3000".into(),
        rustc: "rustc 1.85.0 (fake 2025-01-01)".into(),
        rustflags: "none".into(),
        target_features: "sse2".into(),
        os: "fakeos".into(),
        utc: "2026-10-10T00:00:00Z".into(),
        framework_version: "0.1.0".into(),
        catalogue_hash: "none".into(),
        table: String::new(),
    }
}

/// The data rows of a CSV file as vectors of fields, with the header.
pub fn read_csv(path: &Path) -> (Vec<String>, Vec<Vec<String>>) {
    let text = std::fs::read_to_string(path).expect("csv exists");
    let mut lines = text.lines();
    let header: Vec<String> = lines
        .next()
        .expect("header")
        .split(',')
        .map(String::from)
        .collect();
    let rows = lines
        .map(|l| l.split(',').map(String::from).collect())
        .collect();
    (header, rows)
}

/// The value of column `name` in `row`.
pub fn col<'a>(header: &[String], row: &'a [String], name: &str) -> &'a str {
    let i = header
        .iter()
        .position(|h| h == name)
        .unwrap_or_else(|| panic!("no column {name}"));
    &row[i]
}

// ---------------------------------------------------------------------------
// The report tests: the archived paper run as the input
// ---------------------------------------------------------------------------

use keyword_pir_bench::report::{
    Csv, External, Rec, RecExt, Report, ReportInput, ReportOptions, generate,
};

/// The root of the repository.
pub fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../..")
}

/// The archived AWS paper run (`results/aws-20261011`), tracked in the repository.
pub fn archive_dir() -> PathBuf {
    repo_root().join("results/aws-20261011")
}

/// The text of a fixture of `tests/fixtures`.
pub fn fx(path: &str) -> String {
    let p = format!("{}/tests/fixtures/{path}", env!("CARGO_MANIFEST_DIR"));
    std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{p}: {e}"))
}

/// A fixture parsed as CSV.
pub fn csv(path: &str) -> Csv {
    Csv::parse(path, &fx(path)).expect(path)
}

/// The rows of a fixture CSV.
pub fn rows(path: &str) -> Vec<Rec> {
    csv(path).rows
}

/// The rows of a CSV of the archived run, by path below `results/aws-20261011`.
pub fn archive_rows(rel: &str) -> Vec<Rec> {
    let p = archive_dir().join(rel);
    let text = std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
    Csv::parse(rel, &text).expect(rel).rows
}

/// The `answer.csv` rows of the paper run.
pub fn archive_answer() -> Vec<Rec> {
    archive_rows("kwpir-a/aws-answer/answer.csv")
}

/// The `setup.csv` rows of both setup directories of the paper run.
pub fn archive_setup() -> Vec<Rec> {
    let mut rows = archive_rows("kwpir-a/aws-setup-256/setup.csv");
    rows.extend(archive_rows("kwpir-b/aws-setup-1024/setup.csv"));
    rows
}

/// The authors' code CSVs of a fixture directory (`external_ok`, `external_fail`).
pub fn external(dir: &str) -> External {
    let b = format!("{dir}/baselines");
    External {
        ikpir: Some(csv(&format!(
            "{b}/ikpir/ikpir-server/ikpir_headtohead_server_answer.csv"
        ))),
        kpir_index: Some(csv(&format!("{b}/kpir/kpir-index/kpir_headtohead.csv"))),
        chalamet: None,
        provenance: Some(csv(&format!("{b}/baselines_provenance.csv"))),
    }
}

/// The paper run as the report's input: its answer and setup rows, the synthetic
/// studies the run does not carry, and a matching authors'-code run.
pub fn input() -> ReportInput {
    ReportInput {
        answer: Some(archive_answer()),
        setup: archive_setup(),
        params: rows("synthetic/params.csv"),
        expansion: rows("synthetic/expansion.csv"),
        appb: rows("synthetic/appb.csv"),
        external: external("external_ok"),
        figure_baseline: Some(csv("figure_old.csv")),
        ..ReportInput::default()
    }
}

/// Options naming the three directories of the paper run; `generate` reads none.
pub fn opts() -> ReportOptions {
    ReportOptions {
        results_dir: PathBuf::from("."),
        table2_from: Some(PathBuf::from("aws-answer")),
        setup_from: vec![
            PathBuf::from("aws-setup-256"),
            PathBuf::from("aws-setup-1024"),
        ],
        verify: true,
        ..ReportOptions::default()
    }
}

/// Generate the report of `i` with [`opts`].
pub fn make(i: &ReportInput) -> Report {
    generate(i, &opts())
}

/// Set a column of every row of a variant; the variant must exist.
pub fn set(rows: &mut [Rec], variant: &str, col: &str, val: &str) {
    let mut n = 0;
    for r in rows.iter_mut().filter(|r| r.variant() == variant) {
        r.insert(col.to_string(), val.to_string());
        n += 1;
    }
    assert!(n > 0, "no row for {variant}");
}

/// The first row of a variant.
pub fn row_of(rows: &[Rec], variant: &str) -> Rec {
    rows.iter()
        .find(|r| r.variant() == variant)
        .unwrap_or_else(|| panic!("no row for {variant}"))
        .clone()
}

/// The kinds of the failures of a report.
pub fn kinds(r: &Report) -> Vec<keyword_pir_bench::report::IssueKind> {
    r.failures().iter().map(|i| i.kind).collect()
}

/// The lines of `tables.tex` or `setup.tex` between `% BEGIN name` and `% END name`.
pub fn block<'a>(tex: &'a str, name: &str) -> Vec<&'a str> {
    let begin = format!("% BEGIN {name}");
    let end = format!("% END {name}");
    let mut on = false;
    let mut out = Vec::new();
    for l in tex.lines() {
        if l == end {
            break;
        }
        if on {
            out.push(l);
        }
        if l == begin {
            on = true;
        }
    }
    out
}

/// The audit row of an ID.
pub fn audit<'a>(r: &'a Report, id: &str) -> &'a keyword_pir_bench::report::AuditRow {
    r.audit
        .iter()
        .find(|a| a.id == id)
        .unwrap_or_else(|| panic!("no audit row {id}"))
}

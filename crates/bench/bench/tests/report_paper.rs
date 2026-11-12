//! The report on the archived paper run reproduces the evaluation tables of the
//! final paper (`paper/final/main.tex`) cell for cell, and `--verify` passes on it.
//!
//! The expected tables are `fixtures/paper_final_tables.tex`, extracted from the
//! paper by `fixtures/extract_paper_tables.py` (rows joined, whitespace normalised);
//! the paper itself lives outside the repository, so its sha256 is recorded in the
//! fixture and in `report::ids::PAPER_SHA256`.

mod support;

use keyword_pir_bench::report::ids::{Group, PAPER_LINES, PAPER_SHA256, check_paper, paper_ids};
use keyword_pir_bench::report::{
    AuditResult, IssueKind, ReportOptions, Severity, load, run, write,
};
use support::{archive_dir, audit, block, input, kinds, make, opts, repo_root};

const TABLES: [(&str, &str); 5] = [
    ("tables.tex", "tab:steps"),
    ("tables.tex", "tab:eval-full"),
    ("tables.tex", "tab:eval-params"),
    ("setup.tex", "tab:eval-setup"),
    ("setup.tex", "tab:eval-phases"),
];

/// The paper's own options for the archived run, with the real directories.
fn real_opts() -> ReportOptions {
    let a = archive_dir();
    ReportOptions {
        results_dir: a.clone(),
        table2_from: Some(a.join("kwpir-a/aws-answer")),
        setup_from: vec![
            a.join("kwpir-a/aws-setup-256"),
            a.join("kwpir-b/aws-setup-1024"),
        ],
        recipes_dir: Some(repo_root().join("recipes")),
        verify: true,
        ..ReportOptions::default()
    }
}

#[test]
fn the_fixture_records_the_paper_the_contract_was_read_from() {
    let fixture = support::fx("paper_final_tables.tex");
    let first = fixture.lines().next().unwrap();
    assert_eq!(
        first,
        format!("% paper/final/main.tex sha256 {PAPER_SHA256} lines {PAPER_LINES}")
    );
}

#[test]
fn the_report_tables_equal_the_papers_cell_for_cell() {
    let r = make(&input());
    let fixture = support::fx("paper_final_tables.tex");
    for (file, name) in TABLES {
        let want = block(&fixture, name);
        assert!(!want.is_empty(), "{name} is not in the fixture");
        let got = block(&r.files[file], name);
        assert_eq!(got, want, "{name} differs from the paper");
    }
}

#[test]
fn every_table_id_of_the_paper_passes_the_audit() {
    let r = make(&input());
    let mut n = 0;
    for e in paper_ids().iter().filter(|e| {
        matches!(
            e.group,
            Group::T2 | Group::T3 | Group::T4 | Group::T5 | Group::Steps | Group::Sota
        )
    }) {
        let a = audit(&r, &e.id);
        assert!(
            matches!(
                a.result,
                AuditResult::Pass | AuditResult::Differs | AuditResult::Prose
            ),
            "{}: {a:?}",
            e.id
        );
        n += 1;
    }
    assert!(n > 500, "only {n} ids");
    // The one claim that does not hold: the paper says the client multiplies 4.4
    // times fewer elements for LanePIR-F than for the layout, the rows give 4.46.
    let differs: Vec<&str> = r
        .audit
        .iter()
        .filter(|a| a.result == AuditResult::Differs)
        .map(|a| a.id.as_str())
        .collect();
    assert_eq!(differs, ["CLIENT-RATIO"]);
    assert_eq!(r.values["CLIENT-RATIO"], "4.5");
}

#[test]
fn verify_passes_on_the_archived_run() {
    let r = make(&input());
    assert!(r.failures().is_empty(), "{:?}", r.failures());
    assert_eq!(r.exit_code(true), 0);
    assert!(
        r.issues.iter().all(|i| i.severity == Severity::Warn),
        "{:?}",
        r.issues
    );
}

#[test]
fn the_report_reads_the_three_result_directories_and_verifies_with_pins() {
    let o = real_opts();
    let loaded = load(&o);
    assert!(loaded.load_errors.is_empty(), "{:?}", loaded.load_errors);
    assert_eq!(loaded.setup.len(), 78, "13 variants x 3 trials x 2 sizes");
    assert!(!loaded.pins.is_empty(), "the recipes' pins were not read");
    let r = run(&o);
    assert!(r.failures().is_empty(), "{:?}", r.failures());
    assert_eq!(r.exit_code(true), 0);
    let dir = tempfile::tempdir().unwrap();
    write(&r, dir.path()).unwrap();
    let tables = std::fs::read_to_string(dir.path().join("tables.tex")).unwrap();
    assert!(
        tables.contains("\\mbox{\\lanepir-F} & $\\mathsf{lane}$ & $1$, $1$ & $\\mathbf{1.010}$")
    );
}

#[test]
fn a_recipes_directory_that_is_missing_falls_back_to_the_embedded_pins() {
    let mut o = real_opts();
    o.recipes_dir = Some(std::path::PathBuf::from("/nonexistent/recipes"));
    let loaded = load(&o);
    assert!(loaded.load_errors.is_empty(), "{:?}", loaded.load_errors);
    assert!(!loaded.pins.is_empty());
    assert!(loaded.pins.contains_key("lanepir-s@256"));
    // The embedded pins are checked: a drifted row fails verify.
    let mut i = loaded;
    support::set(i.answer.as_mut().unwrap(), "lanepir-s@256", "lanes", "65");
    let r = keyword_pir_bench::report::generate(&i, &o);
    assert!(kinds(&r).contains(&IssueKind::PinDrift), "{:?}", r.issues);
}

#[test]
fn a_setup_directory_without_setup_csv_is_an_error() {
    let mut o = real_opts();
    o.setup_from.push(archive_dir().join("kwpir-a/aws-answer"));
    let r = run(&o);
    assert!(
        r.failures()
            .iter()
            .any(|f| f.kind == IssueKind::BadCsv && f.message.contains("setup.csv")),
        "{:?}",
        r.issues
    );
}

// ---------------------------------------------------------------------------
// The recorded paper
// ---------------------------------------------------------------------------

#[test]
fn another_paper_is_reported_with_both_hashes() {
    let err = check_paper(b"\\documentclass{article}").unwrap_err();
    assert!(err.contains(PAPER_SHA256), "{err}");
    assert!(err.contains("update the current strings"), "{err}");
}

#[test]
fn the_report_warns_when_the_paper_it_is_given_differs() {
    let dir = tempfile::tempdir().unwrap();
    let tex = dir.path().join("main.tex");
    std::fs::write(&tex, "changed").unwrap();
    let mut o = real_opts();
    o.paper = Some(tex);
    let r = run(&o);
    let w: Vec<_> = r
        .issues
        .iter()
        .filter(|i| i.kind == IssueKind::PaperMismatch)
        .collect();
    assert_eq!(w.len(), 1, "{:?}", r.issues);
    assert_eq!(w[0].severity, Severity::Warn);
    assert!(r.failures().is_empty(), "a changed paper only warns");
    // A paper that cannot be read is an error.
    o.paper = Some(dir.path().join("missing.tex"));
    assert!(
        run(&o)
            .failures()
            .iter()
            .any(|f| f.kind == IssueKind::BadCsv)
    );
}

/// With the paper at hand (`KWPIR_PAPER_TEX`, else `../paper/final/main.tex` next to
/// the repository), its sha256 must equal the recorded one: a re-read paper means a
/// re-read contract. Skipped, and says so, when the paper is not there.
#[test]
fn the_paper_on_disk_is_the_one_the_contract_was_read_from() {
    let path = std::env::var_os("KWPIR_PAPER_TEX").map_or_else(
        || repo_root().join("../paper/final/main.tex"),
        std::path::PathBuf::from,
    );
    let Ok(bytes) = std::fs::read(&path) else {
        eprintln!("skipped: no paper at {}", path.display());
        return;
    };
    if let Err(e) = check_paper(&bytes) {
        panic!("{}: {e}", path.display());
    }
    assert_eq!(bytes.iter().filter(|b| **b == b'\n').count(), PAPER_LINES);
}

#[test]
fn the_default_options_expect_the_26_variants_of_the_paper_run() {
    let e = opts().expected;
    assert_eq!(e.answer.len(), 26);
    assert_eq!(e.setup.len(), 26);
    assert!(e.answer.contains(&"kpir-kvs-s@256,d3".to_string()));
    assert!(!e.answer.iter().any(|v| v.contains(",d4")));
    // Dropping a row of the run is a missing row, for the answer and the setup.
    let mut i = input();
    i.answer.as_mut().unwrap().retain(|r| {
        use keyword_pir_bench::report::RecExt;
        r.variant() != "risepir-f@1024"
    });
    assert_eq!(kinds(&make(&i)), [IssueKind::MissingRow]);
}

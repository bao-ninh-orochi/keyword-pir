//! Tables II to V from the archived paper run with edits: which rows reach a table
//! (contract flags, latest run, machines), how repeats are averaged and checked, bold
//! marks, incomplete and missing rows, the setup contract, and the figure data.

mod support;

use keyword_pir_bench::report::{Csv, IssueKind, Rec, RecExt, ReportInput, Severity};
use support::{archive_answer, block, csv, input, kinds, make, row_of, set};

fn answer(i: &mut ReportInput) -> &mut Vec<Rec> {
    i.answer.as_mut().unwrap()
}

/// The `T2` time of LanePIR-S at 256 B as printed.
fn lane_time(i: &ReportInput) -> String {
    make(i).values["T2-LANE-S-T256"].clone()
}

// ---------------------------------------------------------------------------
// Row selection
// ---------------------------------------------------------------------------

#[test]
fn only_the_latest_run_of_a_cell_is_used() {
    let mut i = input();
    let mut later = row_of(answer(&mut i), "lanepir-s@256");
    later.insert(
        "run_id".into(),
        "20261011T083155Z-ip-172-31-38-195+r20261012T000000Z".into(),
    );
    later.insert("answer_mean_ns".into(), "50000000".into());
    later.insert("answer_meas_mean_ns".into(), "50000000".into());
    answer(&mut i).push(later);
    assert_eq!(lane_time(&i), "50.0");
}

#[test]
fn repeats_of_the_latest_run_are_averaged() {
    let mut i = input();
    let mut again = row_of(answer(&mut i), "lanepir-s@256");
    again.insert("answer_mean_ns".into(), "42600000".into());
    again.insert("answer_meas_mean_ns".into(), "42600000".into());
    let t = row_of(answer(&mut i), "lanepir-s@256")
        .f("answer_mean_ns")
        .unwrap();
    answer(&mut i).push(again);
    let want = format!("{:.1}", (t + 42_600_000.0) / 2.0 / 1e6);
    assert_eq!(lane_time(&i), want);
}

#[test]
fn repeats_that_disagree_on_a_size_are_an_error() {
    let mut i = input();
    let mut again = row_of(answer(&mut i), "lanepir-s@256");
    again.insert("query_bytes".into(), "61120".into());
    answer(&mut i).push(again);
    let r = make(&i);
    assert_eq!(kinds(&r), [IssueKind::RepeatDisagreement]);
    assert!(r.failures()[0].message.contains("`query_bytes`"));
}

#[test]
fn only_contract_typed_secure_rows_reach_a_table() {
    let base = lane_time(&input());
    for (col, val, reason) in [
        ("contract", "0", "contract = 0"),
        ("path", "dyn", "path = dyn"),
        ("insecure", "1", "insecure = 1"),
    ] {
        let mut i = input();
        let mut newer = row_of(answer(&mut i), "lanepir-s@256");
        newer.insert("run_id".into(), "20261012T000000Z-ip-172-31-38-195".into());
        newer.insert("answer_mean_ns".into(), "99000000".into());
        newer.insert(col.into(), val.into());
        answer(&mut i).push(newer);
        let r = make(&i);
        assert_eq!(r.values["T2-LANE-S-T256"], base, "{col}");
        assert!(r.files["summary.md"].contains(reason), "{col}");
    }
}

#[test]
fn a_blank_or_odd_flag_excludes_the_row_instead_of_letting_it_in() {
    let base = lane_time(&input());
    for (col, val, reason) in [
        ("contract", "", "contract missing or invalid"),
        ("contract", "yes", "contract missing or invalid"),
        ("contract", "2", "contract missing or invalid"),
        ("insecure", "", "insecure missing or invalid"),
        ("insecure", "maybe", "insecure missing or invalid"),
        ("path", "", "path missing"),
    ] {
        let mut i = input();
        let mut newer = row_of(answer(&mut i), "lanepir-s@256");
        newer.insert("run_id".into(), "20261012T000000Z-ip-172-31-38-195".into());
        newer.insert("answer_mean_ns".into(), "99000000".into());
        newer.insert(col.into(), val.into());
        answer(&mut i).push(newer);
        let r = make(&i);
        assert_eq!(
            r.values["T2-LANE-S-T256"], base,
            "{col}={val:?}: the older contract value is kept"
        );
        assert!(
            r.files["summary.md"].contains(reason),
            "{col}={val:?}: {reason}"
        );
    }
    // A variant whose only row has a blank flag is missing, with the reason named.
    let mut j = input();
    set(answer(&mut j), "lanepir-f@1024", "contract", "");
    let r = make(&j);
    assert_eq!(kinds(&r), [IssueKind::MissingRow]);
    assert!(
        r.failures()[0]
            .message
            .contains("contract missing or invalid")
    );
}

#[test]
fn an_lwe_row_without_a_security_claim_is_refused() {
    // A recipe with n = 512 has no security claim: its rows claim contract = 1 in the CSV,
    // but the report refuses them by name.
    let mut i = input();
    set(answer(&mut i), "lanepir-f@256", "n", "512");
    let r = make(&i);
    assert!(
        kinds(&r).contains(&IssueKind::ContractViolation),
        "{:?}",
        r.issues
    );
    assert!(
        r.failures().iter().any(|f| f
            .message
            .contains("n=512 has no security claim for pir=frodo")),
        "{:?}",
        r.failures()
    );
    // SimplePIR at the FrodoPIR dimension is as wrong.
    let mut j = input();
    set(answer(&mut j), "lanepir-s@256", "n", "1566");
    assert!(kinds(&make(&j)).contains(&IssueKind::ContractViolation));
}

// ---------------------------------------------------------------------------
// Machines and the checks of the cell that is kept
// ---------------------------------------------------------------------------

fn on_machine(mut r: Rec, machine: &str, run: &str, ns: &str) -> Rec {
    r.insert("machine".into(), machine.into());
    r.insert("run_id".into(), run.into());
    r.insert("answer_mean_ns".into(), ns.into());
    r.insert("answer_meas_mean_ns".into(), ns.into());
    r
}

#[test]
fn rows_of_two_machines_use_the_latest_run_and_warn() {
    let mut i = input();
    let src = row_of(answer(&mut i), "lanepir-s@256");
    answer(&mut i).push(on_machine(
        src,
        "other | AMD EPYC 9R14",
        "20261012T000000Z-other",
        "50000000",
    ));
    let r = make(&i);
    assert_eq!(r.values["T2-LANE-S-T256"], "50.0");
    let w: Vec<_> = r
        .issues
        .iter()
        .filter(|f| f.kind == IssueKind::MultipleMachines)
        .collect();
    assert_eq!(w.len(), 1, "{:?}", r.issues);
    assert_eq!(w[0].severity, Severity::Warn);
    assert!(w[0].message.contains("20261012T000000Z-other"));
}

#[test]
fn an_equal_run_id_on_two_machines_takes_the_first_machine_in_name_order() {
    let mut i = input();
    let src = row_of(answer(&mut i), "lanepir-s@256");
    let run = src.s("run_id").to_string();
    answer(&mut i).push(on_machine(src, "zzz | AMD EPYC 9R14", &run, "50000000"));
    let r = make(&i);
    // "ip-172-... | ..." sorts before "zzz | ...": its time (40.6 ms) is kept.
    assert_eq!(r.values["T2-LANE-S-T256"], "40.6");
    assert!(
        r.issues
            .iter()
            .any(|f| f.kind == IssueKind::MultipleMachines),
        "{:?}",
        r.issues
    );
}

#[test]
fn the_checks_run_on_the_cell_that_is_kept_not_on_one_that_is_superseded() {
    // A machine whose run is superseded by a later one carries a repeat disagreement and a dirty
    // tree: neither may fail the report, since none of its rows reaches a table.
    let mut i = input();
    let src = row_of(answer(&mut i), "lanepir-s@256");
    let mut old = on_machine(
        src.clone(),
        "old | AMD EPYC 9R14",
        "20260101T000000Z-old",
        "50000000",
    );
    old.insert("git_commit".into(), "abcdef012345-dirty".into());
    let mut old2 = old.clone();
    old2.insert("query_bytes".into(), "1".into());
    answer(&mut i).push(old);
    answer(&mut i).push(old2);
    let r = make(&i);
    assert!(r.failures().is_empty(), "{:?}", r.failures());
    assert!(
        !r.issues.iter().any(|f| f.kind == IssueKind::DirtyCommit),
        "{:?}",
        r.issues
    );
    // The same defects on the kept machine are reported.
    let mut j = input();
    let mut again = row_of(answer(&mut j), "lanepir-s@256");
    again.insert("query_bytes".into(), "1".into());
    answer(&mut j).push(again);
    assert_eq!(kinds(&make(&j)), [IssueKind::RepeatDisagreement]);
    // An older run of the kept machine is never checked.
    let mut k = input();
    let mut older = row_of(answer(&mut k), "lanepir-s@256");
    older.insert("run_id".into(), "20260101T000000Z-ip-172-31-38-195".into());
    older.insert("git_commit".into(), "abcdef012345-dirty".into());
    older.insert("query_bytes".into(), "1".into());
    answer(&mut k).push(older);
    let r = make(&k);
    assert!(r.issues.iter().all(|f| f.kind != IssueKind::DirtyCommit));
    assert!(r.failures().is_empty(), "{:?}", r.failures());
}

#[test]
fn two_git_commits_in_one_report_warn() {
    let mut i = input();
    set(
        answer(&mut i),
        "kpir-kvs-s@256,d3",
        "git_commit",
        "999999999999",
    );
    let r = make(&i);
    assert!(
        r.issues
            .iter()
            .any(|f| f.kind == IssueKind::CommitMismatch && f.severity == Severity::Warn)
    );
    assert!(r.failures().is_empty());
}

// ---------------------------------------------------------------------------
// The printed tables
// ---------------------------------------------------------------------------

#[test]
fn bold_marks_every_tied_exact_minimum_only() {
    let r = make(&input());
    let t = &r.files["tables.tex"];
    let table2 = block(t, "tab:steps");
    // The hom row and the layout have equal answers (940 B) and the layout and kvs equal hints.
    let line = |rows: &[&str], start: &str| -> String {
        (*rows.iter().find(|l| l.starts_with(start)).unwrap()).to_string()
    };
    assert!(line(&table2, "\\mbox{\\ibffhom-F}").contains("$\\mathbf{0.94}$"));
    assert!(line(&table2, "\\chalamet layout").contains("$\\mathbf{0.94}$"));
    // Table III: the KPIR^hash query prints 121.2 like KPIR^index but is not the minimum.
    let table3 = block(t, "tab:eval-full");
    assert!(line(&table3, "\\kpirindex").contains("$\\mathbf{121.2}$"));
    assert!(!line(&table3, "\\kpirhash & $121.2$").contains("mathbf{121.2}"));
}

#[test]
fn a_missing_variant_prints_not_run_in_every_table_it_is_in() {
    let mut i = input();
    answer(&mut i).retain(|r| r.variant() != "risepir-s@1024");
    let r = make(&i);
    assert_eq!(kinds(&r), [IssueKind::MissingRow]);
    for (table, cols) in [
        ("tab:steps", 10),
        ("tab:eval-full", 7),
        ("tab:eval-params", 17),
    ] {
        let rows = block(&r.files["tables.tex"], table);
        let line = rows
            .iter()
            .find(|l| l.starts_with("\\mbox{\\risepir-S}"))
            .unwrap();
        assert_eq!(
            *line,
            format!(
                "\\mbox{{\\risepir-S}} & \\multicolumn{{{}}}{{c}}{{not run}} \\\\",
                cols - 1
            )
        );
    }
    assert!(!r.values.contains_key("T2-RISE-S-T1K"));
    assert!(r.values.contains_key("T3-LANE-S-TIME"));
}

#[test]
fn a_selected_row_that_lacks_a_column_fails_verify_and_names_it() {
    for (variant, col) in [
        ("ibff-s@256,d3", "answer_bytes"),
        ("lanepir-f@1024", "hint_bytes"),
        ("kpir-hash-s@256", "log2_delta_pi"),
        ("risepir-s@256", "answer_mean_ns"),
    ] {
        let mut i = input();
        set(answer(&mut i), variant, col, "");
        let r = make(&i);
        assert_eq!(kinds(&r), [IssueKind::IncompleteRow], "{variant} {col}");
        let m = &r.failures()[0].message;
        assert!(
            m.contains(variant) && m.contains(&format!("`{col}`")),
            "{m}"
        );
        assert_eq!(r.exit_code(true), 4);
        assert!(r.files["tables.tex"].contains("incomplete"), "{variant}");
    }
    // One repeat of two lacking the column is as incomplete.
    let mut j = input();
    let mut again = row_of(answer(&mut j), "ibff-s@256,d3");
    again.insert("answer_bytes".into(), String::new());
    answer(&mut j).push(again);
    let r = make(&j);
    assert!(
        kinds(&r).contains(&IssueKind::IncompleteRow),
        "{:?}",
        r.issues
    );
}

#[test]
fn work_is_the_runs_times_the_matrix_of_one_query() {
    // 3 runs of a 9421 x 9400 matrix: the work of IBFF-S, in millions of elements.
    let r = make(&input());
    assert_eq!(r.values["T2-PART-S-WORK"], "265.7");
    assert_eq!(r.values["T4-PART-S-256-RHO"], "9421");
    assert_eq!(r.values["T4-PART-S-256-OMEGA"], "9400");
    // Sigma_hom answers once but multiplies three times.
    assert_eq!(r.values["T2-HOM-F-A"], "1");
    assert_eq!(r.values["T2-HOM-F-WORK"], "265.7");
    let _ = archive_answer();
}

// ---------------------------------------------------------------------------
// Setup rows
// ---------------------------------------------------------------------------

#[test]
fn setup_rows_built_with_other_flags_or_a_foreign_n_fail_the_setup_contract() {
    for (col, val) in [
        ("rustflags", "-C target-cpu=native"),
        ("rustc", "rustc 1.86.0 (abc 2025-04-01)"),
        ("target_features", "avx2"),
        ("n", "512"),
    ] {
        let mut i = input();
        set(&mut i.setup, "lanepir-s@256", col, val);
        let r = make(&i);
        assert!(kinds(&r).contains(&IssueKind::SetupContract), "{col}");
        assert!(
            r.failures()
                .iter()
                .any(|f| f.message.contains("setup.csv: lanepir-s@256 run")),
            "{col}"
        );
    }
}

#[test]
fn setup_trials_must_be_numbered_one_two_three_of_three() {
    // Trials 1, 1, 2: three rows, but not the three trials.
    let mut i = input();
    let mut seen = 0;
    for r in i
        .setup
        .iter_mut()
        .filter(|r| r.variant() == "ibff-f@256,d3")
    {
        seen += 1;
        if r.s("trial") == "3" {
            r.insert("trial".into(), "1".into());
        }
    }
    assert_eq!(seen, 3);
    let r = make(&i);
    assert_eq!(kinds(&r), [IssueKind::SetupContract]);
    // `trials` other than 3 is as wrong.
    let mut j = input();
    set(&mut j.setup, "ibff-f@256,d3", "trials", "5");
    assert_eq!(kinds(&make(&j)), [IssueKind::SetupContract]);
}

#[test]
fn the_setup_of_the_two_sizes_comes_from_two_directories() {
    // Only the 256 B setup: the 1024 B variants are missing, not silently skipped.
    let mut i = input();
    i.setup.retain(|r| r.s("value_bytes") == "256");
    let r = make(&i);
    let missing = r
        .failures()
        .iter()
        .filter(|f| f.kind == IssueKind::MissingRow && f.message.starts_with("setup:"))
        .count();
    assert_eq!(missing, 13);
}

// ---------------------------------------------------------------------------
// The figure data
// ---------------------------------------------------------------------------

#[test]
fn the_figure_data_reproduces_the_existing_figure_file() {
    let r = make(&input());
    let new = Csv::parse("new", &r.files["figures/data/e2_expansion.csv"]).unwrap();
    let old = csv("figure_old.csv");
    assert_eq!(new.header, old.header);
    assert_eq!(new.rows.len(), old.rows.len());
    for (n, o) in new.rows.iter().zip(&old.rows) {
        assert_eq!(n.s("vid"), o.s("vid"));
        assert_eq!(n.s("variant"), o.s("variant"));
        assert_eq!(n.s("lanes"), o.s("lanes"));
        assert_eq!(n.s("seeds"), o.s("seeds"));
        for col in ["e_min", "e_mean", "e_max", "err_plus", "err_minus"] {
            let (a, b) = (n.f(col).unwrap(), o.f(col).unwrap());
            assert!(
                (a - b).abs() < 2e-6,
                "{} L={} {col}: {a} vs {b}",
                o.s("variant"),
                o.s("lanes")
            );
        }
    }
}

// ---------------------------------------------------------------------------
// `report --dev`: the rows of a rescaled run
// ---------------------------------------------------------------------------

/// Since the bench marks every rescaled row `contract = 0` with the reason `dev`, `report --dev` must take a row
/// whose only reason is `dev`, and no other non-contract row.
#[test]
fn a_dev_report_accepts_rows_whose_only_reason_is_dev() {
    use keyword_pir_bench::report::select::{select, select_with};
    let i = input();
    let base = i.answer.as_ref().unwrap();
    let dev_row = |reason: &str| {
        let mut r = row_of(base, "lanepir-s@256");
        r.insert("table".into(), "dev".into());
        r.insert("contract".into(), "0".into());
        r.insert("non_contract".into(), reason.into());
        // A rehearsal's toolchain need not be the contract's.
        r.insert("rustc".into(), "rustc 1.99.0".into());
        vec![r]
    };
    let only_dev = dev_row("dev");
    // Without the dev mode it is excluded, as before; with it, it is a cell.
    let strict = select(&only_dev, &["dev"], "answer", "answer.csv");
    assert!(strict.get("lanepir-s@256").is_none());
    assert!(!strict.excluded.is_empty());
    let dev = select_with(&only_dev, &["dev"], "answer", "answer.csv", true);
    assert!(dev.get("lanepir-s@256").is_some());
    assert!(dev.excluded.is_empty() && dev.issues.is_empty());
    // Any other reason, alone or next to `dev`, keeps the row out, and so does the dev mode on a paper table.
    for reason in [
        "samples",
        "dev;samples",
        "dev;dry-run",
        "threads",
        "build",
        "",
    ] {
        let rows = dev_row(reason);
        let s = select_with(&rows, &["dev"], "answer", "answer.csv", true);
        assert!(s.get("lanepir-s@256").is_none(), "{reason:?}");
    }
    let s = select_with(&only_dev, &["t2"], "answer", "answer.csv", true);
    assert!(s.get("lanepir-s@256").is_none(), "another table tag");
}

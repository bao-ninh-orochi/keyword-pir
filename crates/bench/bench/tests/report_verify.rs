//! `--verify`, the prose-claims audit, the drift tolerances, the D70 gate and the
//! file loader.

use keyword_pir_bench::report::drift::{self, DriftStatus};
use keyword_pir_bench::report::{
    AuditResult, BaselineMode, Csv, External, IssueKind, Pins, Rec, RecExt, Report, ReportInput,
    ReportOptions, Severity, generate, load, run, write,
};
use keyword_pir_recipe::PinValue;
use std::collections::BTreeMap;
use std::path::PathBuf;

fn fx(path: &str) -> String {
    let p = format!("{}/tests/fixtures/{path}", env!("CARGO_MANIFEST_DIR"));
    std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{p}: {e}"))
}

fn csv(path: &str) -> Csv {
    Csv::parse(path, &fx(path)).expect(path)
}

fn rows(path: &str) -> Vec<Rec> {
    csv(path).rows
}

fn external(dir: &str) -> External {
    let b = format!("{dir}/baselines");
    External {
        ikpir: Some(csv(&format!(
            "{b}/ikpir/ikpir-server/ikpir_headtohead_server_answer.csv"
        ))),
        kpir_index: Some(csv(&format!("{b}/kpir/kpir-index/kpir_headtohead.csv"))),
        chalamet: Some(csv(&format!("{b}/chalamet/chalamet_server_answer.csv"))),
        provenance: Some(csv(&format!("{b}/baselines_provenance.csv"))),
    }
}

fn input() -> ReportInput {
    ReportInput {
        table2: Some(rows("synthetic/answer_t2.csv")),
        table3: Some(rows("synthetic/answer_t3.csv")),
        setup: rows("synthetic/setup.csv"),
        params: rows("synthetic/params.csv"),
        expansion: rows("synthetic/expansion.csv"),
        appb: rows("synthetic/appb.csv"),
        external: external("external_ok"),
        figure_baseline: Some(csv("figure_old.csv")),
        ..ReportInput::default()
    }
}

fn opts() -> ReportOptions {
    ReportOptions {
        results_dir: PathBuf::from("."),
        table2_from: Some(PathBuf::from("run-A")),
        table3_from: Some(PathBuf::from("run-B")),
        verify: true,
        ..ReportOptions::default()
    }
}

fn make(i: &ReportInput) -> Report {
    generate(i, &opts())
}

fn set(rows: &mut [Rec], variant: &str, col: &str, val: &str) {
    let mut n = 0;
    for r in rows.iter_mut().filter(|r| r.variant() == variant) {
        r.insert(col.to_string(), val.to_string());
        n += 1;
    }
    assert!(n > 0, "no row for {variant}");
}

fn kinds(r: &Report) -> Vec<IssueKind> {
    r.failures().iter().map(|i| i.kind).collect()
}

#[test]
fn a_clean_fixture_verifies() {
    let r = make(&input());
    assert!(r.failures().is_empty(), "{:?}", r.failures());
    assert_eq!(r.exit_code(true), 0);
    assert_eq!(
        r.issues
            .iter()
            .filter(|i| i.severity == Severity::Fail)
            .count(),
        0
    );
}

#[test]
fn verify_fails_on_a_missing_row() {
    let mut i = input();
    i.table2
        .as_mut()
        .unwrap()
        .retain(|r| r.variant() != "lanepir-f@256");
    let r = make(&i);
    assert_eq!(kinds(&r), [IssueKind::MissingRow]);
    assert!(
        r.failures()[0]
            .message
            .contains("no contract row for lanepir-f@256")
    );
    assert_eq!(r.exit_code(true), 4);
    assert_eq!(
        r.exit_code(false),
        0,
        "without --verify the report still succeeds"
    );
    // The report is still written: the missing cell prints "not run".
    assert!(r.files["tables.tex"].contains("not run"));
}

#[test]
fn verify_names_the_excluded_rows_of_a_missing_variant() {
    let mut i = input();
    set(i.table2.as_mut().unwrap(), "lanepir-f@256", "contract", "0");
    set(
        i.table2.as_mut().unwrap(),
        "lanepir-f@256",
        "non_contract",
        "samples",
    );
    let r = make(&i);
    assert_eq!(kinds(&r), [IssueKind::MissingRow]);
    assert!(
        r.failures()[0]
            .message
            .contains("only excluded rows: contract = 0 (samples)")
    );
}

#[test]
fn verify_fails_on_every_missing_variant_of_both_tables() {
    let mut i = input();
    i.table2
        .as_mut()
        .unwrap()
        .retain(|r| r.recipe() != "ibff-s");
    i.table3
        .as_mut()
        .unwrap()
        .retain(|r| r.recipe() != "lanepir-f");
    let r = make(&i);
    // 2 ibff-s variants of Table II (d3 and d4 at both sizes: 4) and lanepir-f @256, @1024 of Table III.
    let msgs: Vec<_> = r.failures().iter().map(|f| f.message.clone()).collect();
    assert_eq!(
        msgs.iter().filter(|m| m.contains("ibff-s@")).count(),
        4,
        "{msgs:?}"
    );
    assert_eq!(
        msgs.iter().filter(|m| m.starts_with("table3")).count(),
        2,
        "{msgs:?}"
    );
}

trait RecipeOf {
    fn recipe(&self) -> &str;
}

impl RecipeOf for Rec {
    fn recipe(&self) -> &str {
        self.s("recipe")
    }
}

#[test]
fn verify_fails_on_a_row_that_claims_the_contract_without_meeting_it() {
    let mut i = input();
    set(
        i.table2.as_mut().unwrap(),
        "lanepir-s@256",
        "sample_size",
        "10",
    );
    let r = make(&i);
    assert!(
        kinds(&r).contains(&IssueKind::ContractViolation),
        "{:?}",
        r.issues
    );
    assert!(
        r.failures()
            .iter()
            .any(|f| f.message.contains("sample_size=10"))
    );
    assert_eq!(r.exit_code(true), 4);
}

#[test]
fn a_wrong_toolchain_or_rustflags_is_a_violation() {
    for (col, val) in [
        ("rustc", "rustc 1.86.0 (abc 2025-04-01)"),
        ("rustflags", "-C target-cpu=native"),
        ("target_features", "avx2"),
    ] {
        let mut i = input();
        set(i.table3.as_mut().unwrap(), "lanepir-f@256", col, val);
        let r = make(&i);
        assert!(kinds(&r).contains(&IssueKind::ContractViolation), "{col}");
    }
}

#[test]
fn verify_fails_on_pin_drift_and_passes_on_matching_pins() {
    let mut i = input();
    let mut pins = Pins::new();
    let mut p = BTreeMap::new();
    p.insert("rho".to_string(), PinValue::Int(15282));
    p.insert("lanes".to_string(), PinValue::Int(66));
    pins.insert("lanepir-s@256".to_string(), p);
    i.pins = pins.clone();
    assert!(make(&i).failures().is_empty());

    pins.get_mut("lanepir-s@256")
        .unwrap()
        .insert("rho".into(), PinValue::Int(15283));
    i.pins = pins;
    let r = make(&i);
    assert!(r.failures().iter().all(|f| f.kind == IssueKind::PinDrift));
    assert!(
        r.failures()[0]
            .message
            .contains("`rho` = 15282 but the recipe pins 15283")
    );
    assert_eq!(r.exit_code(true), 4);
}

#[test]
fn the_expansion_gate_fails_with_its_own_exit_code() {
    let mut i = input();
    for r in i
        .expansion
        .iter_mut()
        .filter(|r| r.s("policy") == "hash-lane" && r.s("lanes_requested") == "128")
    {
        let e: f64 = r.s("expansion").parse().unwrap();
        r.insert("expansion".into(), format!("{:.7}", e + 0.02));
    }
    let r = make(&i);
    assert_eq!(kinds(&r), [IssueKind::ExpansionGate]);
    assert!(r.failures()[0].message.contains("hash-lane L=128"));
    assert_eq!(r.exit_code(true), 6);
    // A small shift stays inside the +-0.005 band around [old e_min, old e_max].
    let mut j = input();
    for r in j
        .expansion
        .iter_mut()
        .filter(|r| r.s("policy") == "any-lane")
    {
        let e: f64 = r.s("expansion").parse().unwrap();
        r.insert("expansion".into(), format!("{:.7}", e + 0.004));
    }
    assert!(make(&j).failures().is_empty());
}

#[test]
fn a_gate_failure_and_a_missing_row_exit_with_four() {
    let mut i = input();
    for r in i.expansion.iter_mut().filter(|r| r.s("policy") == "single") {
        r.insert("expansion".into(), "1.5".into());
    }
    i.table2
        .as_mut()
        .unwrap()
        .retain(|r| r.variant() != "lanepir-f@256");
    assert_eq!(make(&i).exit_code(true), 4);
}

#[test]
fn a_csv_that_cannot_be_read_is_reported_inline_and_fails() {
    let mut i = input();
    i.load_errors.push((
        "run-A/answer.csv".into(),
        "data row 3 has 5 fields, the header has 77".into(),
    ));
    let r = make(&i);
    assert_eq!(kinds(&r), [IssueKind::BadCsv]);
    assert!(
        r.files["summary.md"].contains("error reading run-A/answer.csv: data row 3 has 5 fields")
    );
}

#[test]
fn setup_must_be_three_reference_trials_with_equal_digests() {
    let mut i = input();
    let mut seen = 0;
    i.setup.retain(|r| {
        if r.variant() == "lanepir-s@256" && r.s("trial") == "3" {
            seen += 1;
            return false;
        }
        true
    });
    assert_eq!(seen, 1);
    let r = make(&i);
    assert_eq!(kinds(&r), [IssueKind::SetupContract]);

    let mut j = input();
    j.setup
        .iter_mut()
        .find(|r| r.variant() == "lanepir-f@1024" && r.s("trial") == "2")
        .unwrap()
        .insert("hint_digest".into(), "sha256:cc".into());
    let r = make(&j);
    assert_eq!(kinds(&r), [IssueKind::SetupContract]);
    assert!(r.failures()[0].message.contains("digest"));
    assert!(r.values["SETUP-DET"].contains("DIFFER"));

    let mut k = input();
    k.setup.clear();
    assert!(
        make(&k).failures().is_empty(),
        "no setup rows: the step did not run on this VM"
    );
}

#[test]
fn a_session_mismatch_fails_only_with_session() {
    let mut i = input();
    for r in &mut i.external.provenance.as_mut().unwrap().rows {
        r.insert("run_id".into(), "20261001T000000Z-other".into());
    }
    assert!(make(&i).failures().is_empty());
    let r = generate(
        &i,
        &ReportOptions {
            session: true,
            ..opts()
        },
    );
    assert!(kinds(&r).contains(&IssueKind::Session), "{:?}", r.issues);
    assert!(r.drift.rows.is_empty());
}

#[test]
fn profiles_are_never_mixed_in_one_cell() {
    let mut i = input();
    let t3 = i.table3.as_mut().unwrap();
    let mut fast = t3
        .iter()
        .find(|r| r.variant() == "lanepir-s@256")
        .unwrap()
        .clone();
    fast.insert("profile".into(), "fast".into());
    t3.push(fast);
    let r = make(&i);
    assert!(kinds(&r).contains(&IssueKind::ProfileMix), "{:?}", r.issues);
}

#[test]
fn a_mean_mismatch_over_two_percent_and_a_dirty_tree_warn() {
    let mut i = input();
    set(
        i.table2.as_mut().unwrap(),
        "lanepir-s@256",
        "answer_meas_mean_ns",
        "46000000",
    );
    set(
        i.table3.as_mut().unwrap(),
        "lanepir-f@256",
        "git_commit",
        "abcdef012345-dirty",
    );
    let r = make(&i);
    assert!(r.failures().is_empty());
    assert!(
        r.issues
            .iter()
            .any(|f| f.kind == IssueKind::MeanMismatch && f.severity == Severity::Warn)
    );
    assert!(r.issues.iter().any(|f| f.kind == IssueKind::DirtyCommit));
}

#[test]
fn the_two_runs_should_share_a_git_commit() {
    let mut i = input();
    for r in i.table3.as_mut().unwrap() {
        r.insert("git_commit".into(), "999999999999".into());
    }
    let r = make(&i);
    assert!(
        r.issues
            .iter()
            .any(|f| f.kind == IssueKind::CommitMismatch && f.severity == Severity::Warn)
    );
    assert!(r.failures().is_empty());
}

#[test]
fn dev_scale_reads_dev_rows_and_expects_no_paper_table() {
    let mut i = input();
    let mut dev = Vec::new();
    for mut r in i.table2.take().unwrap() {
        if r.variant() == "lanepir-s@256" {
            r.insert("table".into(), "dev".into());
            r.insert("dev".into(), "1".into());
            dev.push(r);
        }
    }
    i.table2 = Some(dev.clone());
    i.table3 = Some(dev);
    i.setup.clear();
    let r = generate(
        &i,
        &ReportOptions {
            dev: true,
            ..opts()
        },
    );
    assert!(r.failures().is_empty(), "{:?}", r.failures());
    assert!(r.files["summary.md"].contains("dev scale"));
}

// ---------------------------------------------------------------------------
// The prose-claims audit
// ---------------------------------------------------------------------------

fn audit<'a>(r: &'a Report, id: &str) -> &'a keyword_pir_bench::report::AuditRow {
    r.audit
        .iter()
        .find(|a| a.id == id)
        .unwrap_or_else(|| panic!("no audit row {id}"))
}

#[test]
fn the_audit_passes_when_the_numbers_equal_the_papers() {
    let r = make(&input());
    for id in [
        "T2-F-GEN-QRY",
        "GEN-OVER-PART",
        "S-TIME-1K",
        "ONE-RIBBON",
        "APPB-COUNT",
        "SETUP-RANGE",
        "E-KPI",
        "BFF-3E",
        "RISE-E-APPROX",
        "APPB-EXPECT",
    ] {
        let a = audit(&r, id);
        assert_eq!(a.result, AuditResult::Pass, "{id}: {a:?}");
    }
    assert_eq!(audit(&r, "LANE-S-COMM").result, AuditResult::Prose);
    assert_eq!(audit(&r, "T2-F-HOM-AGG").result, AuditResult::New);
    // The paper prints only "about 15 000" rows for LanePIR-S at 256 B and no
    // other row count since the 2026-10-11 read.
    assert_eq!(audit(&r, "S-RHO-S256").result, AuditResult::Prose);
    assert_eq!(audit(&r, "S-RHO-F").result, AuditResult::New);
    assert_eq!(
        audit(&r, "KPIR-HASH-E").result,
        AuditResult::Prose,
        "literature has no pipeline value"
    );
}

#[test]
fn the_audit_differs_when_a_number_moves() {
    let mut i = input();
    set(
        i.table2.as_mut().unwrap(),
        "lanepir-s@256",
        "answer_mean_ns",
        "45000000",
    );
    set(
        i.table2.as_mut().unwrap(),
        "lanepir-s@256",
        "answer_meas_mean_ns",
        "45000000",
    );
    let r = make(&i);
    let a = audit(&r, "T2-S-LANE-TIME");
    assert_eq!(
        (a.computed.as_deref(), a.current.as_str(), a.result),
        (Some("45.0"), "44.4", AuditResult::Differs)
    );
    // 1 - 45.0 / 148.8 = 69.8 percent: the sentence "70 percent less time" still rounds to 70.
    assert_eq!(audit(&r, "LANE-S-TIME").result, AuditResult::Pass);
    assert!(r.files["summary.md"].contains("| `T2-S-LANE-TIME` | 45.0 | 44.4 | DIFFERS |"));
}

#[test]
fn ids_whose_inputs_were_not_run_are_not_run() {
    let mut i = input();
    i.setup.clear();
    i.expansion.clear();
    i.table3 = None;
    let r = make(&i);
    for id in [
        "SETUP-RANGE",
        "ANY-RANGE",
        "T3-LANE-S-QRY",
        "S-TIME-256",
        "D-KPI-S-256-TIME",
    ] {
        assert_eq!(audit(&r, id).result, AuditResult::NotRun, "{id}");
    }
    assert!(r.files["est-map.md"].contains("| `SETUP-RANGE` | not run |"));
    // The figure file is empty but well formed.
    assert_eq!(r.files["figures/data/e2_expansion.csv"].lines().count(), 1);
}

#[test]
fn every_computed_value_belongs_to_the_contract() {
    let r = make(&input());
    let ids = keyword_pir_bench::report::paper_id_set();
    for k in r.values.keys() {
        assert!(ids.contains(k), "{k} is computed but not in PAPER_IDS");
    }
    assert_eq!(r.audit.len(), ids.len());
}

// ---------------------------------------------------------------------------
// Drift
// ---------------------------------------------------------------------------

fn drift_with(edit: impl FnOnce(&mut External)) -> drift::DriftTable {
    let mut i = input();
    edit(&mut i.external);
    let sel = keyword_pir_bench::report::select::select(
        i.table3.as_ref().unwrap(),
        Some("t3"),
        "answer",
        "t3",
    );
    drift::compute(&sel, &i.external, false)
}

fn status(t: &drift::DriftTable, id: &str) -> DriftStatus {
    t.rows
        .iter()
        .find(|r| r.id == id)
        .unwrap_or_else(|| panic!("no drift row {id}"))
        .status
}

#[test]
fn drift_time_is_ok_within_five_percent_warn_to_ten_and_fail_beyond() {
    // Native KPIR-index at 256 B: 49.9 ms.
    for (ext_ms, want) in [
        ("50.0", DriftStatus::Ok),
        ("52.9", DriftStatus::Warn),
        ("55.5", DriftStatus::Fail),
        ("46.0", DriftStatus::Warn),
        ("40.0", DriftStatus::Fail),
    ] {
        let t = drift_with(|e| {
            e.kpir_index.as_mut().unwrap().rows[0].insert("mean_ans_ms".into(), ext_ms.into());
        });
        assert_eq!(status(&t, "D-KPI-S-256-TIME"), want, "{ext_ms} ms");
        assert_eq!(t.pair_status("KPI-S"), Some(want));
    }
}

#[test]
fn drift_bytes_have_a_tenth_of_a_percent_and_expansion_half_a_percent() {
    let t = drift_with(|e| {
        let row = &mut e.kpir_index.as_mut().unwrap().rows[0];
        row.insert("query_bytes".into(), "61400".into()); // native 61300 B: 0.16 percent
    });
    assert_eq!(status(&t, "D-KPI-S-256-QRY"), DriftStatus::Fail);
    let t = drift_with(|e| {
        e.kpir_index.as_mut().unwrap().rows[0].insert("query_bytes".into(), "61350".into());
    });
    assert_eq!(status(&t, "D-KPI-S-256-QRY"), DriftStatus::Ok);
    let t = drift_with(|e| {
        e.kpir_index.as_mut().unwrap().rows[0].insert("expansion".into(), "1.190".into());
    });
    assert_eq!(status(&t, "D-KPI-S-256-E"), DriftStatus::Fail);
    let t = drift_with(|e| {
        e.kpir_index.as_mut().unwrap().rows[0].insert("expansion".into(), "1.185".into());
    });
    assert_eq!(status(&t, "D-KPI-S-256-E"), DriftStatus::Ok);
}

#[test]
fn chalamet_bincode_prefixes_are_an_explained_exception_but_other_pairs_get_none() {
    let t = drift_with(|_| {});
    assert_eq!(status(&t, "D-CHAL-F-256-ANS"), DriftStatus::Explained);
    assert_eq!(t.pair_status("CHAL-F"), Some(DriftStatus::Explained));
    // 0.24 percent on RisePIR's answer is a modelling bug: no exception.
    let t = drift_with(|e| {
        e.ikpir.as_mut().unwrap().rows[0].insert("response_bytes".into(), "124400".into());
    });
    assert_eq!(status(&t, "D-RISE-S-256-ANS"), DriftStatus::Fail);
    // A Chalamet answer 500 B off is beyond 16 length prefixes.
    let t = drift_with(|e| {
        e.chalamet.as_mut().unwrap().rows[0].insert("response_bytes".into(), "1420".into());
    });
    assert_eq!(status(&t, "D-CHAL-F-256-ANS"), DriftStatus::Fail);
}

fn session_issues(baseline_run: &str) -> usize {
    let mut i = input();
    for r in &mut i.external.provenance.as_mut().unwrap().rows {
        r.insert("run_id".into(), baseline_run.into());
    }
    let sel = keyword_pir_bench::report::select::select(
        i.table3.as_ref().unwrap(),
        Some("t3"),
        "answer",
        "t3",
    );
    drift::compute(&sel, &i.external, true).issues.len()
}

#[test]
fn a_resumed_baseline_run_shares_the_session_of_its_native_rows() {
    let native = "20261013T080000Z-kwpir-b";
    assert_eq!(session_issues(native), 0);
    assert_eq!(session_issues(&format!("{native}+r20261014T050000Z")), 0);
    assert!(session_issues("20261013T090000Z-kwpir-b") > 0);
    assert!(session_issues("20261013T080000Z-kwpir-a+r20261014T050000Z") > 0);
}

#[test]
fn drift_skips_what_the_authors_csv_does_not_carry() {
    let t = drift_with(|_| {});
    assert_eq!(status(&t, "D-RISE-F-256-HINT"), DriftStatus::Skipped);
    assert_eq!(status(&t, "D-KPI-S-256-HINT"), DriftStatus::Ok);
    let md = t.to_markdown();
    assert!(
        md.contains("| `D-RISE-F-256-HINT` | 5.9100 | n/a | n/a | SKIP |"),
        "{md}"
    );
    assert!(
        t.to_csv()
            .starts_with("id,pair,size,quantity,native,external,measure,status\n")
    );
}

#[test]
fn drift_without_an_external_run_is_empty() {
    let mut i = input();
    i.external = External::default();
    let r = make(&i);
    assert!(r.drift.rows.is_empty());
    assert!(!r.files.contains_key("drift.md"));
    assert!(r.files["summary.md"].contains("not run (no external baselines"));
}

#[test]
fn the_study_rows_are_filtered_by_table_and_a_resumed_study_counts_once() {
    let base = "20261012T080000Z-kwpir-a";
    let resumed = format!("{base}+r20261013T080000Z");
    let mut i = input();
    let n_exp = i.expansion.len();
    let n_appb = i.appb.len();
    // A dev row and an earlier run of the same group: neither may reach the summary.
    let mut dev = i.expansion[0].clone();
    dev.insert("table".into(), "dev".into());
    dev.insert("expansion".into(), "9.0".into());
    i.expansion.push(dev);
    let mut resumed_rows = Vec::new();
    for r in i.expansion.iter().filter(|r| r.s("table") == "exp") {
        let mut r = r.clone();
        r.insert("run_id".into(), resumed.clone());
        resumed_rows.push(r);
    }
    i.expansion.extend(resumed_rows);
    for r in &mut i.expansion[..n_exp] {
        r.insert("expansion".into(), "9.0".into()); // superseded by the resumed run
    }
    let mut appb_dev = i.appb[0].clone();
    appb_dev.insert("table".into(), "dev".into());
    appb_dev.insert("same_lane".into(), "99999".into());
    i.appb.push(appb_dev);
    let resumed_appb: Vec<Rec> = i.appb[..n_appb]
        .iter()
        .map(|r| {
            let mut r = r.clone();
            r.insert("run_id".into(), resumed.clone());
            r
        })
        .collect();
    i.appb.extend(resumed_appb);
    for r in &mut i.appb[..n_appb] {
        r.insert("same_lane".into(), "88888".into());
    }
    let base_run = make(&input());
    let r = make(&i);
    assert_eq!(
        r.values, base_run.values,
        "dev rows and superseded rows leaked in"
    );
    // With --dev the dev rows are the study.
    let mut o = opts();
    o.dev = true;
    let dev_only = generate(&i, &o);
    assert_ne!(
        dev_only.values.get("APPB-COUNT"),
        base_run.values.get("APPB-COUNT")
    );
}

// ---------------------------------------------------------------------------
// Files
// ---------------------------------------------------------------------------

fn copy(from: &str, to: &std::path::Path) {
    std::fs::create_dir_all(to.parent().unwrap()).unwrap();
    std::fs::write(to, fx(from)).unwrap();
}

#[test]
fn load_run_and_write_round_trip_through_a_directory() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    copy("synthetic/answer_t2.csv", &d.join("run-A/answer.csv"));
    copy("synthetic/answer_t3.csv", &d.join("run-B/answer.csv"));
    // Table II machine: params, expansion, appb. Table III machine: setup and baselines.
    for f in ["params", "expansion", "appb"] {
        copy(
            &format!("synthetic/{f}.csv"),
            &d.join(format!("run-A/{f}.csv")),
        );
    }
    copy("synthetic/setup.csv", &d.join("run-B/setup.csv"));
    for f in [
        "ikpir/ikpir-server/ikpir_headtohead_server_answer.csv",
        "kpir/kpir-index/kpir_headtohead.csv",
        "chalamet/chalamet_server_answer.csv",
        "baselines_provenance.csv",
    ] {
        copy(
            &format!("external_ok/baselines/{f}"),
            &d.join(format!("run-B/baselines/{f}")),
        );
    }
    // The results directory stays empty: nothing may be read from it.
    std::fs::create_dir_all(d.join("results")).unwrap();
    // A recipe file with a pin that agrees with the rows.
    let recipes = d.join("recipes");
    std::fs::create_dir_all(&recipes).unwrap();
    std::fs::write(
        recipes.join("lanepir-s.toml"),
        "schema = \"keyword-pir/recipe/v1\"\n[expect.\"256\"]\nrho = 15282\nlanes = 66\n",
    )
    .unwrap();
    copy("figure_old.csv", &d.join("figure.csv"));
    let o = ReportOptions {
        results_dir: d.join("results"),
        table2_from: Some(d.join("run-A")),
        table3_from: Some(d.join("run-B")),
        out_dir: Some(d.join("out")),
        recipes_dir: Some(recipes.clone()),
        figure_baseline: Some(d.join("figure.csv")),
        verify: true,
        ..ReportOptions::default()
    };
    let loaded = load(&o);
    assert!(loaded.load_errors.is_empty(), "{:?}", loaded.load_errors);
    assert_eq!(loaded.pins["lanepir-s@256"]["rho"], PinValue::Int(15282));
    let r = run(&o);
    assert!(r.failures().is_empty(), "{:?}", r.failures());
    // Each input comes from the directory of its table, so no ID is NOT RUN.
    for id in ["SETUP-RANGE", "ANY-RANGE", "APPB-COUNT", "D-KPI-S-256-TIME"] {
        assert_ne!(audit(&r, id).result, AuditResult::NotRun, "{id}");
    }
    assert!(!r.files["drift.md"].contains("No external run"));
    let sources = &r.files["summary.md"];
    assert!(sources.contains("`setup.csv`, `baselines/`:"), "{sources}");
    write(&r, &d.join("out")).unwrap();
    for f in [
        "summary.md",
        "tables.tex",
        "est-map.md",
        "setup.tex",
        "figures/data/e2_expansion.csv",
        "drift.md",
        "drift.csv",
    ] {
        assert!(d.join("out").join(f).is_file(), "{f}");
    }
    assert_eq!(
        std::fs::read_to_string(d.join("out/tables.tex")).unwrap(),
        r.files["tables.tex"]
    );

    // A drifted pin in the recipe fails verify.
    std::fs::write(
        recipes.join("lanepir-s.toml"),
        "schema = \"keyword-pir/recipe/v1\"\n[expect.\"256\"]\nrho = 15000\n",
    )
    .unwrap();
    assert_eq!(run(&o).exit_code(true), 4);

    // A truncated answer.csv is "error reading" and fails.
    std::fs::write(d.join("run-B/answer.csv"), "bench,recipe\nanswer\n").unwrap();
    let r = run(&o);
    assert!(r.files["summary.md"].contains("error reading"));
    assert_eq!(r.exit_code(true), 4);
}

#[test]
fn a_missing_table_directory_is_an_error_not_silence() {
    let dir = tempfile::tempdir().unwrap();
    let o = ReportOptions {
        results_dir: dir.path().to_path_buf(),
        table2_from: Some(dir.path().join("nowhere")),
        verify: true,
        ..ReportOptions::default()
    };
    let r = run(&o);
    assert!(
        r.failures()
            .iter()
            .any(|f| f.kind == IssueKind::BadCsv && f.message.contains("nowhere"))
    );
}

#[test]
fn baseline_modes_parse() {
    assert_eq!("native".parse::<BaselineMode>(), Ok(BaselineMode::Native));
    assert_eq!(
        "external".parse::<BaselineMode>(),
        Ok(BaselineMode::External)
    );
    assert_eq!("both".parse::<BaselineMode>(), Ok(BaselineMode::Both));
    assert!("quoted".parse::<BaselineMode>().is_err());
}

#[test]
fn the_expected_variants_are_the_recipes_lists() {
    use keyword_pir_bench::{catalog::Catalog, list};
    let l = list::lists(&Catalog::load(None).unwrap()).unwrap();
    let e = keyword_pir_bench::report::Expected::default();
    let sorted = |v: &[String]| {
        let mut v = v.to_vec();
        v.sort();
        v
    };
    assert_eq!(sorted(&e.t2), sorted(&l.t2));
    assert_eq!(sorted(&e.t3), sorted(&l.t3));
    assert_eq!(sorted(&e.setup), sorted(&l.setup));
}

//! `--verify`, the prose-claims audit, the drift tolerances, the D70 gate and the
//! file loader, on the archived paper run with edits.

mod support;

use keyword_pir_bench::report::drift::{self, DriftStatus};
use keyword_pir_bench::report::{
    AuditResult, BaselineMode, External, IssueKind, Pins, Rec, RecExt, Report, ReportInput,
    ReportOptions, Severity, drift_only, generate, load, run, write,
};
use keyword_pir_recipe::PinValue;
use std::collections::BTreeMap;
use support::{archive_answer, audit, csv, fx, input, kinds, make, opts, row_of, set};

fn answer(i: &mut ReportInput) -> &mut Vec<Rec> {
    i.answer.as_mut().unwrap()
}

#[test]
fn a_clean_run_verifies() {
    let r = make(&input());
    assert!(r.failures().is_empty(), "{:?}", r.failures());
    assert_eq!(r.exit_code(true), 0);
}

#[test]
fn verify_fails_on_a_missing_row() {
    let mut i = input();
    answer(&mut i).retain(|r| r.variant() != "lanepir-f@256");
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
    set(answer(&mut i), "lanepir-f@256", "contract", "0");
    set(answer(&mut i), "lanepir-f@256", "non_contract", "samples");
    let r = make(&i);
    assert_eq!(kinds(&r), [IssueKind::MissingRow]);
    assert!(
        r.failures()[0]
            .message
            .contains("only excluded rows: contract = 0 (samples)")
    );
}

#[test]
fn verify_fails_on_every_missing_variant() {
    let mut i = input();
    answer(&mut i).retain(|r| r.s("recipe") != "ibff-s" && r.s("recipe") != "lanepir-f");
    let r = make(&i);
    let msgs: Vec<_> = r.failures().iter().map(|f| f.message.clone()).collect();
    assert_eq!(
        msgs.iter().filter(|m| m.contains("ibff-s@")).count(),
        2,
        "{msgs:?}"
    );
    assert_eq!(
        msgs.iter().filter(|m| m.contains("lanepir-f@")).count(),
        2,
        "{msgs:?}"
    );
}

#[test]
fn verify_fails_on_a_row_that_claims_the_contract_without_meeting_it() {
    let mut i = input();
    set(answer(&mut i), "lanepir-s@256", "sample_size", "10");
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
        set(answer(&mut i), "lanepir-f@256", col, val);
        let r = make(&i);
        assert!(kinds(&r).contains(&IssueKind::ContractViolation), "{col}");
    }
}

#[test]
fn verify_fails_on_pin_drift_and_passes_on_matching_pins() {
    let mut i = input();
    let mut pins = Pins::new();
    let mut p = BTreeMap::new();
    p.insert("rho".to_string(), PinValue::Int(15274));
    p.insert("lanes".to_string(), PinValue::Int(66));
    pins.insert("lanepir-s@256".to_string(), p);
    i.pins = pins.clone();
    assert!(make(&i).failures().is_empty());

    pins.get_mut("lanepir-s@256")
        .unwrap()
        .insert("lanes".into(), PinValue::Int(67));
    i.pins = pins;
    let r = make(&i);
    assert!(r.failures().iter().all(|f| f.kind == IssueKind::PinDrift));
    assert!(
        r.failures()[0]
            .message
            .contains("`lanes` = 66 but the recipe pins 67")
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
    answer(&mut i).retain(|r| r.variant() != "lanepir-f@256");
    assert_eq!(make(&i).exit_code(true), 4);
}

#[test]
fn a_csv_that_cannot_be_read_is_reported_inline_and_fails() {
    let mut i = input();
    i.load_errors.push((
        "aws-answer/answer.csv".into(),
        "data row 3 has 5 fields, the header has 77".into(),
    ));
    let r = make(&i);
    assert_eq!(kinds(&r), [IssueKind::BadCsv]);
    assert!(
        r.files["summary.md"]
            .contains("error reading aws-answer/answer.csv: data row 3 has 5 fields")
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
    assert_eq!(kinds(&make(&i)), [IssueKind::SetupContract]);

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

    let mut m = input();
    set(&mut m.setup, "lanepir-s@256", "setup_mode", "parallel");
    assert_eq!(kinds(&make(&m)), [IssueKind::SetupContract]);

    let mut k = input();
    k.setup.clear();
    assert!(
        make(&k).failures().is_empty(),
        "no setup rows: the step did not run on this VM"
    );
}

#[test]
fn profiles_are_never_mixed_in_one_cell() {
    let mut i = input();
    let mut fast = row_of(answer(&mut i), "lanepir-s@256");
    fast.insert("profile".into(), "fast".into());
    answer(&mut i).push(fast);
    let r = make(&i);
    assert!(kinds(&r).contains(&IssueKind::ProfileMix), "{:?}", r.issues);
}

#[test]
fn a_mean_mismatch_over_two_percent_and_a_dirty_tree_warn() {
    let mut i = input();
    set(
        answer(&mut i),
        "lanepir-s@256",
        "answer_meas_mean_ns",
        "46000000",
    );
    set(
        answer(&mut i),
        "lanepir-f@256",
        "git_commit",
        "d431734d555b-dirty",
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
fn dev_scale_reads_dev_rows_and_expects_no_paper_table() {
    let mut i = input();
    let mut dev = Vec::new();
    for mut r in i.answer.take().unwrap() {
        if r.variant() == "lanepir-s@256" {
            r.insert("table".into(), "dev".into());
            r.insert("dev".into(), "1".into());
            dev.push(r);
        }
    }
    i.answer = Some(dev);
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

#[test]
fn the_audit_passes_when_the_numbers_equal_the_papers() {
    let r = make(&input());
    for id in [
        "T2-KVS-F-QRY",
        "T4-LANE-F-256-RHO",
        "T5-LANE-S-1K-TOTAL",
        "GEN-OVER-PART-F256",
        "KPI-TIME",
        "SETUP-RANGE",
        "KPI-E",
        "S-KAPPA",
        "S-MEDIAN",
        "S-RSD",
    ] {
        let a = audit(&r, id);
        assert_eq!(a.result, AuditResult::Pass, "{id}: {a:?}");
    }
    assert_eq!(audit(&r, "BFF-E-RANGE").result, AuditResult::Prose);
    assert_eq!(
        audit(&r, "KPIR-HASH-E").result,
        AuditResult::Prose,
        "literature has no pipeline value"
    );
    assert_eq!(audit(&r, "SETUP-DET").result, AuditResult::New);
}

#[test]
fn the_audit_differs_when_a_number_moves() {
    let mut i = input();
    set(
        answer(&mut i),
        "lanepir-s@256",
        "answer_mean_ns",
        "45000000",
    );
    set(
        answer(&mut i),
        "lanepir-s@256",
        "answer_meas_mean_ns",
        "45000000",
    );
    let r = make(&i);
    let a = audit(&r, "T2-LANE-S-T256");
    assert_eq!(
        (a.computed.as_deref(), a.current.as_str(), a.result),
        (Some("45.0"), "40.6", AuditResult::Differs)
    );
    assert!(r.files["summary.md"].contains("| `T2-LANE-S-T256` | 45.0 | 40.6 | DIFFERS |"));
}

#[test]
fn ids_whose_inputs_were_not_run_are_not_run() {
    let mut i = input();
    i.setup.clear();
    i.expansion.clear();
    i.answer = None;
    let r = make(&i);
    for id in [
        "SETUP-RANGE",
        "T5-LANE-S-256-TOTAL",
        "ANY-RANGE",
        "T3-LANE-S-QRY",
        "KPI-TIME",
        "D-KPI-S-256-TIME",
    ] {
        assert_eq!(audit(&r, id).result, AuditResult::NotRun, "{id}");
    }
    assert!(r.files["est-map.md"].contains("| `SETUP-RANGE` | not run |"));
    // The figure file is empty but well formed.
    assert_eq!(r.files["figures/data/e2_expansion.csv"].lines().count(), 1);
}

#[test]
fn nothing_is_invented_without_the_data() {
    // The analytic range of the hash lane needs the `m` of the study: without it, no value.
    let mut i = input();
    for r in &mut i.expansion {
        r.insert("m".into(), String::new());
    }
    let r = make(&i);
    assert!(
        !r.values.contains_key("HASH-ANALYTIC"),
        "{:?}",
        r.values.get("HASH-ANALYTIC")
    );
    assert_eq!(audit(&r, "HASH-ANALYTIC").result, AuditResult::NotRun);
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
        i.answer.as_ref().unwrap(),
        &["t2"],
        "answer",
        "answer.csv",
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

/// F-OPS-19: the authors' CSVs accumulate rows of earlier runs (a dev rehearsal of 2000 keys); a row of another
/// key count is never the pair of a native row of 10^6 keys, even when it is the last one of its size.
#[test]
fn drift_compares_only_external_rows_of_the_native_key_count() {
    let quantity = "D-RISE-S-256-QRY";
    let honest = drift_with(|_| {});
    assert_ne!(status(&honest, "D-RISE-S-256-ANS"), DriftStatus::Skipped);
    // A later 2000-key row of the same size and different numbers changes nothing.
    let later = drift_with(|e| {
        let rows = &mut e.ikpir.as_mut().unwrap().rows;
        let mut extra = rows
            .iter()
            .find(|r| r.s("backend") == "simple" && r.f("value_bits") == Some(2048.0))
            .unwrap()
            .clone();
        extra.insert("num_keys".into(), "2000".into());
        extra.insert("query_bytes".into(), "5".into());
        extra.insert("response_bytes".into(), "5".into());
        rows.push(extra);
    });
    for id in ["D-RISE-S-256-QRY", "D-RISE-S-256-ANS", "D-RISE-S-256-TIME"] {
        assert_eq!(status(&later, id), status(&honest, id), "{id}");
    }
    // Only 2000-key rows for that size: there is no pair, a SKIP row, not a comparison with them.
    let only_small = drift_with(|e| {
        for r in &mut e.ikpir.as_mut().unwrap().rows {
            if r.s("backend") == "simple" && r.f("value_bits") == Some(2048.0) {
                r.insert("num_keys".into(), "2000".into());
            }
        }
    });
    assert_eq!(status(&only_small, quantity), DriftStatus::Skipped);
    let row = only_small.rows.iter().find(|r| r.id == quantity).unwrap();
    assert!(row.note.contains("no ikpir row"), "{}", row.note);
}

#[test]
fn drift_time_is_ok_within_five_percent_warn_to_ten_and_fail_beyond() {
    // Native KPIR-index at 256 B: 47.3 ms.
    for (ext_ms, want) in [
        ("47.5", DriftStatus::Ok),
        ("50.5", DriftStatus::Warn),
        ("53.5", DriftStatus::Fail),
        ("43.5", DriftStatus::Warn),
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
    // Native query: 61320 B.
    let t = drift_with(|e| {
        e.kpir_index.as_mut().unwrap().rows[0].insert("query_bytes".into(), "61400".into());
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
fn ikpir_is_compared_at_the_native_configuration_two_four() {
    // The fixture holds a (4, 1) row at 256 B beside the (2, 4) rows: only (2, 4) is picked.
    let t = drift_with(|_| {});
    assert_eq!(status(&t, "D-RISE-S-256-TIME"), DriftStatus::Ok);
    // The 12 B header is inside the 0.1 percent of the SimplePIR sizes and explained on FrodoPIR's answer.
    assert_eq!(status(&t, "D-RISE-S-256-QRY"), DriftStatus::Ok);
    assert_eq!(status(&t, "D-RISE-F-256-ANS"), DriftStatus::Explained);
    assert_eq!(t.pair_status("RISE-S"), Some(DriftStatus::Ok));
    assert_eq!(t.pair_status("RISE-F"), Some(DriftStatus::Explained));
    // Every IKPIR row at (4, 1): there is nothing to compare, and the table says so.
    let t = drift_with(|e| {
        for r in &mut e.ikpir.as_mut().unwrap().rows {
            r.insert("arity".into(), "4".into());
            r.insert("bucket_size".into(), "1".into());
        }
    });
    assert_eq!(status(&t, "D-RISE-S-256-TIME"), DriftStatus::Skipped);
    assert!(
        t.rows
            .iter()
            .find(|r| r.id == "D-RISE-S-256-TIME")
            .unwrap()
            .note
            .contains("no ikpir row")
    );
    // A 0.24 percent gap on RisePIR's answer is a modelling bug: no exception.
    let t = drift_with(|e| {
        let row = &mut e.ikpir.as_mut().unwrap().rows[0];
        let v: f64 = row.s("response_bytes").parse().unwrap();
        row.insert("response_bytes".into(), format!("{}", (v * 1.0024).round()));
    });
    assert_eq!(status(&t, "D-RISE-S-256-ANS"), DriftStatus::Fail);
}

#[test]
fn a_kpir_index_row_of_another_configuration_is_skipped_not_failed() {
    // D111: at 1 kB the authors' selector keeps p = 2^8 (plaintext bits 8) while the native recipe uses 2^9.
    let t = drift_with(|_| {});
    for q in ["TIME", "QRY", "ANS", "HINT", "E"] {
        let r = t
            .rows
            .iter()
            .find(|r| r.id == format!("D-KPI-S-1K-{q}"))
            .unwrap();
        assert_eq!(r.status, DriftStatus::Skipped, "{q}");
        assert!(
            r.note.contains("configuration differs (D111)"),
            "{}",
            r.note
        );
    }
    // The 256 B comparison is unaffected: the pair verdict is the verdict of the compared sizes.
    assert_eq!(status(&t, "D-KPI-S-256-TIME"), DriftStatus::Ok);
    assert_eq!(t.pair_status("KPI-S"), Some(DriftStatus::Ok));
    // A mismatch at 256 B is a FAIL: kappa agrees there, so the sizes must agree too.
    let t = drift_with(|e| {
        e.kpir_index.as_mut().unwrap().rows[0].insert("query_bytes".into(), "70000".into());
    });
    assert_eq!(t.pair_status("KPI-S"), Some(DriftStatus::Fail));
}

#[test]
fn a_pair_with_a_missing_side_gives_skip_rows_with_the_reason() {
    let t = drift_with(|_| {});
    // There is no ChalametPIR run and no native chalamet-f row.
    let r = t.rows.iter().find(|r| r.id == "D-CHAL-F-256-TIME").unwrap();
    assert_eq!(r.status, DriftStatus::Skipped);
    assert!(
        r.note.contains("no native row for chalamet-f@256"),
        "{}",
        r.note
    );
    assert_eq!(t.pair_status("CHAL-F"), None);
    // A native row that is cut: the external side stays, the SKIP row names the native one.
    let mut i = input();
    answer(&mut i).retain(|r| r.variant() != "risepir-f@1024");
    let sel = keyword_pir_bench::report::select::select(
        i.answer.as_ref().unwrap(),
        &["t2"],
        "answer",
        "answer.csv",
    );
    let t = drift::compute(&sel, &i.external, false);
    let r = t.rows.iter().find(|r| r.id == "D-RISE-F-1K-TIME").unwrap();
    assert!(
        r.note.contains("no native row for risepir-f@1024"),
        "{}",
        r.note
    );
    assert_eq!(status(&t, "D-RISE-F-256-TIME"), DriftStatus::Ok);
}

fn session_issues(baseline_run: &str) -> usize {
    let mut i = input();
    for r in &mut i.external.provenance.as_mut().unwrap().rows {
        r.insert("run_id".into(), baseline_run.into());
    }
    let sel = keyword_pir_bench::report::select::select(
        i.answer.as_ref().unwrap(),
        &["t2"],
        "answer",
        "answer.csv",
    );
    drift::compute(&sel, &i.external, true).issues.len()
}

#[test]
fn a_resumed_baseline_run_shares_the_session_of_its_native_rows() {
    let native = "20261011T083155Z-ip-172-31-38-195";
    assert_eq!(session_issues(native), 0);
    assert_eq!(session_issues(&format!("{native}+r20261014T050000Z")), 0);
    assert!(session_issues("20261011T090000Z-ip-172-31-38-195") > 0);
    assert!(session_issues("20261011T083155Z-other+r20261014T050000Z") > 0);
}

#[test]
fn under_session_a_missing_run_id_is_a_session_failure() {
    // No provenance at all: the session cannot be checked, which is a failure with --session.
    let mut i = input();
    i.external.provenance = None;
    let r = generate(
        &i,
        &ReportOptions {
            session: true,
            ..opts()
        },
    );
    assert!(kinds(&r).contains(&IssueKind::Session), "{:?}", r.issues);
    assert!(
        r.issues
            .iter()
            .any(|f| f.message.contains("no recorded run id"))
    );
    // Without --session the missing provenance is not a failure.
    assert!(make(&i).failures().is_empty());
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
    assert_eq!(r.drift.compared(), 0);
}

#[test]
fn drift_skips_what_the_authors_csv_does_not_carry() {
    let t = drift_with(|_| {});
    // IKPIR reports no hint.
    assert_eq!(status(&t, "D-RISE-F-256-HINT"), DriftStatus::Skipped);
    assert_eq!(status(&t, "D-KPI-S-256-HINT"), DriftStatus::Ok);
    assert!(
        t.to_markdown()
            .contains("| `D-RISE-F-256-HINT` | 10.6237 | n/a | n/a | SKIP |"),
        "{}",
        t.to_markdown()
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
fn the_drift_subcommand_fails_when_it_compared_nothing_or_could_not_read() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    // An answer directory that does not exist, and no baselines.
    let o = ReportOptions {
        results_dir: d.to_path_buf(),
        table3_from: Some(d.join("wrong/dir")),
        ..ReportOptions::default()
    };
    let (t, errors) = drift_only(&o);
    assert!(!errors.is_empty());
    assert_eq!(t.compared(), 0);
    let fails: Vec<_> = t
        .issues
        .iter()
        .filter(|i| i.severity == Severity::Fail)
        .map(|i| i.message.clone())
        .collect();
    assert!(fails.iter().any(|m| m.contains("answer.csv")), "{fails:?}");
    assert!(
        fails.iter().any(|m| m.contains("nothing was compared")),
        "{fails:?}"
    );

    // The archived answer rows and a matching baselines directory compare, and pass.
    std::fs::create_dir_all(d.join("run")).unwrap();
    std::fs::write(
        d.join("run/answer.csv"),
        std::fs::read_to_string(support::archive_dir().join("kwpir-a/aws-answer/answer.csv"))
            .unwrap(),
    )
    .unwrap();
    for f in [
        "ikpir/ikpir-server/ikpir_headtohead_server_answer.csv",
        "kpir/kpir-index/kpir_headtohead.csv",
        "baselines_provenance.csv",
    ] {
        let to = d.join("run/baselines").join(f);
        std::fs::create_dir_all(to.parent().unwrap()).unwrap();
        std::fs::write(&to, fx(&format!("external_ok/baselines/{f}"))).unwrap();
    }
    let o = ReportOptions {
        results_dir: d.to_path_buf(),
        table2_from: Some(d.join("run")),
        table3_from: Some(d.join("run")),
        ..ReportOptions::default()
    };
    let (t, errors) = drift_only(&o);
    assert!(t.compared() > 0, "{:?}", t.issues);
    assert!(
        t.issues.iter().all(|i| i.severity != Severity::Fail),
        "{:?} {errors:?}",
        t.issues
    );
    // With a session check and no provenance row the pair fails the session.
    std::fs::remove_file(d.join("run/baselines/baselines_provenance.csv")).unwrap();
    let o = ReportOptions { session: true, ..o };
    let (t, _) = drift_only(&o);
    assert!(
        t.issues.iter().any(|i| i.kind == IssueKind::Session),
        "{:?}",
        t.issues
    );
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

fn copy(from: &std::path::Path, to: &std::path::Path) {
    std::fs::create_dir_all(to.parent().unwrap()).unwrap();
    std::fs::copy(from, to).unwrap();
}

#[test]
fn load_run_and_write_round_trip_through_a_directory() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    let a = support::archive_dir();
    let f = |rel: &str| {
        std::path::PathBuf::from(format!(
            "{}/tests/fixtures/{rel}",
            env!("CARGO_MANIFEST_DIR")
        ))
    };
    copy(
        &a.join("kwpir-a/aws-answer/answer.csv"),
        &d.join("answer/answer.csv"),
    );
    // The studies come with the answer directory (Table II machine); the setups from their own.
    for name in ["params", "expansion", "appb"] {
        copy(
            &f(&format!("synthetic/{name}.csv")),
            &d.join(format!("answer/{name}.csv")),
        );
    }
    copy(
        &a.join("kwpir-a/aws-setup-256/setup.csv"),
        &d.join("s256/setup.csv"),
    );
    copy(
        &a.join("kwpir-b/aws-setup-1024/setup.csv"),
        &d.join("s1024/setup.csv"),
    );
    for rel in [
        "ikpir/ikpir-server/ikpir_headtohead_server_answer.csv",
        "kpir/kpir-index/kpir_headtohead.csv",
        "baselines_provenance.csv",
    ] {
        copy(
            &f(&format!("external_ok/baselines/{rel}")),
            &d.join(format!("results/baselines/{rel}")),
        );
    }
    // A recipe file with a pin that agrees with the rows.
    let recipes = d.join("recipes");
    std::fs::create_dir_all(&recipes).unwrap();
    std::fs::write(
        recipes.join("lanepir-s.toml"),
        "schema = \"keyword-pir/recipe/v1\"\n[expect.\"256\"]\nlanes = 66\n",
    )
    .unwrap();
    copy(&f("figure_old.csv"), &d.join("figure.csv"));
    let o = ReportOptions {
        results_dir: d.join("results"),
        table2_from: Some(d.join("answer")),
        setup_from: vec![d.join("s256"), d.join("s1024")],
        out_dir: Some(d.join("out")),
        recipes_dir: Some(recipes.clone()),
        figure_baseline: Some(d.join("figure.csv")),
        verify: true,
        baselines: BaselineMode::Both,
        ..ReportOptions::default()
    };
    let loaded = load(&o);
    assert!(loaded.load_errors.is_empty(), "{:?}", loaded.load_errors);
    assert_eq!(loaded.pins["lanepir-s@256"]["lanes"], PinValue::Int(66));
    let r = run(&o);
    assert!(r.failures().is_empty(), "{:?}", r.failures());
    // Each input comes from its own directory, so no ID is NOT RUN.
    for id in [
        "SETUP-RANGE",
        "ANY-RANGE",
        "APPB-COUNT",
        "D-KPI-S-256-TIME",
        "T2-LANE-S-T256",
    ] {
        assert_ne!(audit(&r, id).result, AuditResult::NotRun, "{id}");
    }
    assert!(!r.files["drift.md"].contains("No external run"));
    let sources = &r.files["summary.md"];
    assert!(sources.contains("setup rows (Table V):"), "{sources}");
    write(&r, &d.join("out")).unwrap();
    for name in [
        "summary.md",
        "tables.tex",
        "est-map.md",
        "setup.tex",
        "figures/data/e2_expansion.csv",
        "drift.md",
        "drift.csv",
    ] {
        assert!(d.join("out").join(name).is_file(), "{name}");
    }
    assert_eq!(
        std::fs::read_to_string(d.join("out/tables.tex")).unwrap(),
        r.files["tables.tex"]
    );

    // A drifted pin in the recipe fails verify.
    std::fs::write(
        recipes.join("lanepir-s.toml"),
        "schema = \"keyword-pir/recipe/v1\"\n[expect.\"256\"]\nlanes = 65\n",
    )
    .unwrap();
    assert_eq!(run(&o).exit_code(true), 4);

    // A truncated answer.csv is "error reading" and fails.
    std::fs::write(d.join("answer/answer.csv"), "bench,recipe\nanswer\n").unwrap();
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
fn the_two_machine_layout_still_loads_both_answer_directories_once() {
    // `--table2-from` and `--table3-from` may name two directories (their rows join) or the same one (read once).
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    let a = support::archive_dir();
    copy(
        &a.join("kwpir-a/aws-answer/answer.csv"),
        &d.join("one/answer.csv"),
    );
    let same = ReportOptions {
        results_dir: d.to_path_buf(),
        table2_from: Some(d.join("one")),
        table3_from: Some(d.join("one")),
        ..ReportOptions::default()
    };
    assert_eq!(load(&same).answer.unwrap().len(), archive_answer().len());
    let _ = csv("figure_old.csv");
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
    // `native` computes no drift table.
    let r = generate(
        &input(),
        &ReportOptions {
            baselines: BaselineMode::Native,
            ..opts()
        },
    );
    assert!(r.drift.rows.is_empty());
}

#[test]
fn the_expected_variants_are_recipe_variants() {
    use keyword_pir_bench::catalog::Catalog;
    // The recipes tag a superset of the paper run (the `,d4` variants and the authors' ChalametPIR), and
    // `kpir-hash` carries no table tag, so the lists of `list` cannot be compared: every variant that the
    // report expects must instead be a variant of a recipe.
    let c = Catalog::load(None).unwrap();
    let mut all = std::collections::BTreeSet::new();
    for i in 0..c.entries().len() {
        for v in c.variants_of(i).unwrap() {
            all.insert(v.id.to_string());
        }
    }
    let e = keyword_pir_bench::report::Expected::default();
    for v in e.answer.iter().chain(&e.setup) {
        assert!(all.contains(v), "{v} is not a variant of any recipe");
    }
}

#[test]
fn kinds_helper_is_exercised() {
    let r: Report = make(&input());
    assert!(kinds(&r).is_empty());
}

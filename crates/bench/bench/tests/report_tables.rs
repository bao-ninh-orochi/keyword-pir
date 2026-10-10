//! Golden tests of Tables II and III: synthetic CSVs that reproduce the strings
//! `paper/main/main.tex` prints today, exactly; the Table III rule with the
//! authors' code (dagger rows); `--table2-from` / `--table3-from` selection; the
//! latest-run, averaging and contract-row filters.

use keyword_pir_bench::report::ids::{Group, paper_ids};
use keyword_pir_bench::report::{
    BaselineMode, Csv, External, Rec, RecExt, Report, ReportInput, ReportOptions, generate,
};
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

fn input(ext: Option<&str>) -> ReportInput {
    ReportInput {
        table2: Some(rows("synthetic/answer_t2.csv")),
        table3: Some(rows("synthetic/answer_t3.csv")),
        setup: rows("synthetic/setup.csv"),
        params: rows("synthetic/params.csv"),
        expansion: rows("synthetic/expansion.csv"),
        appb: rows("synthetic/appb.csv"),
        external: ext.map(external).unwrap_or_default(),
        figure_baseline: Some(csv("figure_old.csv")),
        ..ReportInput::default()
    }
}

fn opts(mode: BaselineMode) -> ReportOptions {
    ReportOptions {
        results_dir: PathBuf::from("."),
        table2_from: Some(PathBuf::from("run-A")),
        table3_from: Some(PathBuf::from("run-B")),
        baselines: mode,
        ..ReportOptions::default()
    }
}

fn report_of(i: &ReportInput, mode: BaselineMode) -> Report {
    generate(i, &opts(mode))
}

fn report(ext: Option<&str>, mode: BaselineMode) -> Report {
    report_of(&input(ext), mode)
}

/// Compare with a golden file; `KWPIR_BLESS=1` rewrites it.
fn golden(name: &str, actual: &str) {
    let path = format!(
        "{}/tests/fixtures/golden/{name}",
        env!("CARGO_MANIFEST_DIR")
    );
    if std::env::var("KWPIR_BLESS").as_deref() == Ok("1") {
        std::fs::create_dir_all(format!(
            "{}/tests/fixtures/golden",
            env!("CARGO_MANIFEST_DIR")
        ))
        .unwrap();
        std::fs::write(&path, actual).unwrap();
        return;
    }
    let want = std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("{path}: {e} (run with KWPIR_BLESS=1 to create it)"));
    assert_eq!(
        actual, want,
        "golden file {name} differs (KWPIR_BLESS=1 rewrites it)"
    );
}

fn set(rows: &mut [Rec], variant: &str, col: &str, val: &str) {
    let mut n = 0;
    for r in rows.iter_mut().filter(|r| r.variant() == variant) {
        r.insert(col.to_string(), val.to_string());
        n += 1;
    }
    assert!(n > 0, "no row for {variant}");
}

/// The lines of `tables.tex` between two markers.
fn block<'a>(tex: &'a str, name: &str) -> Vec<&'a str> {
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

#[test]
fn table_ii_reproduces_the_paper_strings_exactly() {
    let r = report(None, BaselineMode::Both);
    let body = block(&r.files["tables.tex"], "tab:steps");
    // Every row of Table II as paper/main/main.tex lines 1653-1697 print it.
    let want = [
        r"\multicolumn{7}{@{}l}{\textit{Square shape (\simplepir), $n=1275$}}\\",
        r"\kpirkvs, $\Sigma_{\mathsf{gen}}$ & $3{\cdot}3{\cdot}3$ & $3.39$ & $196.6$ & $194.6$ & $82.7$ & $148.8$ \\",
        r"\ibff-S, $\Sigma_{\mathsf{part}}$ & $1{\cdot}3{\cdot}3$ & $1.13$ & $113.1$ & $112.8$ & $143.8$ & $50.4$ \\",
        r"\lanepir-S, $\Sigma_{\mathsf{lane}}$ & $1{\cdot}1{\cdot}1$ & $\mathbf{1.01}$ & $\mathbf{61.1}$ & $\mathbf{62.0}$ & $\mathbf{79.1}$ & $\mathbf{44.4}$ \\",
        r"\midrule",
        r"\multicolumn{7}{@{}l}{\textit{Tall shape (\frodo), $n=1566$}}\\",
        r"\kpirkvs, $\Sigma_{\mathsf{gen}}$ & $3{\cdot}3{\cdot}3$ & $3.39$ & $13\,566$ & $2.82$ & $\mathbf{1.47}$ & $223.4$ \\",
        r"\ibff-F, $\Sigma_{\mathsf{part}}$ & $1{\cdot}3{\cdot}3$ & $1.13$ & $4\,522$ & $2.82$ & $4.42$ & $71.1$ \\",
        r"$\Sigma_{\mathsf{hom}}$, $d$ hints & $1{\cdot}3{\cdot}1$ & $1.13$ & $4\,522$ & $\mathbf{0.94}$ & $4.42$ & $71.1^{\dagger}$ \\",
        r"\chalamet layout, one hint & $1{\cdot}1{\cdot}1$ & $1.13$ & $4\,522$ & $\mathbf{0.94}$ & $\mathbf{1.47}$ & $74.1$ \\",
        r"\lanepir-F, $\Sigma_{\mathsf{lane}}$ & $1{\cdot}1{\cdot}1$ & $\mathbf{1.01}$ & $\mathbf{1\,010}$ & $3.76$ & $5.89$ & $\mathbf{65.3}$ \\",
    ];
    assert_eq!(body, want);
}

#[test]
fn table_iii_reproduces_the_paper_strings_exactly() {
    let r = report(None, BaselineMode::Both);
    let body = block(&r.files["tables.tex"], "tab:sota");
    // Lines 1752-1781 of paper/main/main.tex.
    let want = [
        r"\multicolumn{8}{@{}l}{\textit{Square shape (\simplepir), $n=1275$}}\\",
        r"\kpirindex & $61.3$ & $72.4$ & $92.3$ & $311$ & $1.180$ & $49.9$ & $253.9$ \\",
        r"\risepir-S & $127.1$ & $124.1$ & $158.2$ & $\mathbf{0}$ & $1.049$ & $46.0$ & $175.7$ \\",
        r"\lanepir-S & $\mathbf{61.1}$ & $\mathbf{62.0}$ & $\mathbf{79.1}$ & $\mathbf{0}$ & $\mathbf{1.009}$ & $\mathbf{42.9}$ & $\mathbf{165.0}$ \\",
        r"\midrule",
        r"\multicolumn{8}{@{}l}{\textit{Tall shape (\frodo), $n=1566$}}\\",
        r"\chalamet & $4\,522$ & $\mathbf{0.92}$ & $\mathbf{1.44}$ & $\mathbf{0}$ & $1.130$ & $70.1$ & $282.5$ \\",
        r"\risepir-F & $4\,194$ & $3.77$ & $5.91$ & $\mathbf{0}$ & $1.049$ & $62.3$ & $247.5$ \\",
        r"\lanepir-F & $\mathbf{1\,010}$ & $3.76$ & $5.89$ & $\mathbf{0}$ & $\mathbf{1.010}$ & $\mathbf{57.8}$ & $\mathbf{230.7}$ \\",
    ];
    assert_eq!(body, want);
}

#[test]
fn every_table_id_prints_the_papers_current_string() {
    let r = report(None, BaselineMode::Both);
    let mut n = 0;
    for e in paper_ids()
        .iter()
        .filter(|e| matches!(e.group, Group::T2 | Group::T3))
        .filter(|e| !e.current.is_empty() && !e.current.starts_with('~'))
    {
        let got = r
            .values
            .get(&e.id)
            .unwrap_or_else(|| panic!("{} has no value", e.id));
        assert_eq!(got, e.current, "{}", e.id);
        n += 1;
    }
    assert_eq!(
        n,
        8 * 8 + 6 * 7,
        "T2: 8 rows x 8 fields, T3: 6 rows x 7 fields"
    );
}

#[test]
fn the_golden_files_match() {
    let r = report(Some("external_ok"), BaselineMode::Both);
    golden("tables.tex", &r.files["tables.tex"]);
    golden("est-map.md", &r.files["est-map.md"]);
    golden("summary.md", &r.files["summary.md"]);
    golden("setup.tex", &r.files["setup.tex"]);
    golden("drift.md", &r.files["drift.md"]);
    golden("drift.csv", &r.files["drift.csv"]);
    golden(
        "e2_expansion.csv",
        &r.files["figures/data/e2_expansion.csv"],
    );
    let f = report(Some("external_fail"), BaselineMode::Both);
    golden("tables_external_fail.tex", &f.files["tables.tex"]);
}

#[test]
fn the_figure_data_reproduces_the_existing_figure_file() {
    let r = report(None, BaselineMode::Both);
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
// The Table III rule
// ---------------------------------------------------------------------------

#[test]
fn a_failing_pair_prints_the_authors_code_with_a_dagger() {
    let r = report(Some("external_fail"), BaselineMode::Both);
    let body = block(&r.files["tables.tex"], "tab:sota");
    let chal = body.iter().find(|l| l.starts_with(r"\chalamet")).unwrap();
    // 1000 / mean_qps: 59.0 and 238.0 ms; the sizes and e come from the authors' CSV.
    assert_eq!(
        *chal,
        r"\chalamet$^{\dagger}$ & $4\,522$ & $\mathbf{0.93}$ & $\mathbf{1.44}$ & $\mathbf{0}$ & $1.130$ & $59.0$ & $238.0$ \\"
    );
    let tex = &r.files["tables.tex"];
    assert!(tex.contains("Authors' code for \\chalamet"), "{tex}");
    // The other pairs are within 5 percent: native, no dagger.
    assert!(body.iter().any(|l| l.starts_with(r"\kpirindex & ")));
    assert!(body.iter().any(|l| l.starts_with(r"\risepir-S & ")));
    assert_eq!(
        r.drift.pair_status("CHAL-F"),
        Some(keyword_pir_bench::report::DriftStatus::Fail)
    );
    // The native row stays in the artifact: summary.md still has the native number.
    assert!(r.files["summary.md"].contains("authors' code"));
    assert!(r.files["drift.md"].contains("FAIL"));
}

#[test]
fn a_failing_pair_with_native_only_keeps_the_native_row() {
    let r = report(Some("external_fail"), BaselineMode::Native);
    let body = block(&r.files["tables.tex"], "tab:sota");
    assert!(
        body.iter()
            .any(|l| l.starts_with(r"\chalamet & $4\,522$ & $\mathbf{0.92}$"))
    );
    assert!(
        !r.files.contains_key("drift.md"),
        "native mode computes no drift"
    );
}

#[test]
fn external_mode_prints_every_pair_row_from_the_authors_code() {
    let r = report(Some("external_ok"), BaselineMode::External);
    let body = block(&r.files["tables.tex"], "tab:sota");
    for label in [
        r"\kpirindex$^{\dagger}$",
        r"\risepir-S$^{\dagger}$",
        r"\chalamet$^{\dagger}$",
        r"\risepir-F$^{\dagger}$",
    ] {
        assert!(
            body.iter().any(|l| l.starts_with(&format!("{label} & "))),
            "{label}"
        );
    }
    // LanePIR has no external twin.
    assert!(body.iter().any(|l| l.starts_with(r"\lanepir-S & ")));
    // KPIR-index: the authors' CSV time is 50.2 ms and 255.0 ms.
    let kpi = body.iter().find(|l| l.starts_with(r"\kpirindex")).unwrap();
    assert!(kpi.contains("$50.2$ & $255.0$"), "{kpi}");
}

#[test]
fn a_pair_in_the_warn_band_prints_native_with_a_footnote() {
    let mut i = input(Some("external_ok"));
    // KPIR-index at 256 B: native 49.9 ms against 53.5 ms is 6.7 percent off.
    let k = i.external.kpir_index.as_mut().unwrap();
    k.rows[0].insert("mean_ans_ms".into(), "53.5".into());
    let r = report_of(&i, BaselineMode::Both);
    let body = block(&r.files["tables.tex"], "tab:sota");
    let kpi = body.iter().find(|l| l.starts_with(r"\kpirindex")).unwrap();
    assert!(
        kpi.starts_with(r"\kpirindex$^{\ddagger}$ & $61.3$"),
        "{kpi}"
    );
    assert!(kpi.contains("$49.9$ & $253.9$"), "{kpi}");
    let notes = block(&r.files["tables.tex"], "tab:sota-notes");
    assert!(
        notes
            .iter()
            .any(|l| l.contains("differs from the authors' code by -6.7 percent at 256 B")),
        "{notes:?}"
    );
}

#[test]
fn a_cut_native_row_falls_back_to_the_authors_code() {
    let mut i = input(Some("external_ok"));
    let t3 = i.table3.as_mut().unwrap();
    t3.retain(|r| r.s("recipe") != "risepir-s");
    let r = report_of(&i, BaselineMode::Both);
    let body = block(&r.files["tables.tex"], "tab:sota");
    let rise = body.iter().find(|l| l.starts_with(r"\risepir-S")).unwrap();
    assert!(
        rise.starts_with(r"\risepir-S$^{\dagger}$ & $127.1$ & $124.1$"),
        "{rise}"
    );
    // Cutting a native row is a warning, not a failure: the dagger row replaces it.
    assert!(r.failures().is_empty(), "{:?}", r.failures());
}

// ---------------------------------------------------------------------------
// Selection
// ---------------------------------------------------------------------------

#[test]
fn table_ii_and_table_iii_read_their_own_runs() {
    let r = report(None, BaselineMode::Both);
    // LanePIR-S at 256 B runs on both VMs: 44.4 ms in the Table II run, 42.9 ms in Table III.
    assert_eq!(r.values["T2-S-LANE-TIME"], "44.4");
    assert_eq!(r.values["T3-LANE-S-T256"], "42.9");
    // Feeding both files to both tables changes nothing: each table reads its own `table` value.
    let mut i = input(None);
    let mut both = i.table2.take().unwrap();
    both.extend(i.table3.take().unwrap());
    i.table2 = Some(both.clone());
    i.table3 = Some(both);
    let r2 = report_of(&i, BaselineMode::Both);
    assert_eq!(r2.files["tables.tex"], r.files["tables.tex"]);
}

#[test]
fn a_table_without_a_source_is_not_requested() {
    let mut i = input(None);
    i.table3 = None;
    let r = report_of(&i, BaselineMode::Both);
    assert!(r.files["tables.tex"].contains("% Table III: not requested"));
    assert!(!r.values.contains_key("T3-LANE-S-QRY"));
    assert!(r.values.contains_key("T2-S-LANE-QRY"));
    assert!(
        r.failures().is_empty(),
        "a missing table is not a missing row: {:?}",
        r.failures()
    );
}

#[test]
fn only_the_latest_run_of_a_cell_is_used() {
    let mut i = input(None);
    let t2 = i.table2.as_mut().unwrap();
    let mut old = t2
        .iter()
        .find(|r| r.variant() == "lanepir-s@256")
        .unwrap()
        .clone();
    old.insert("run_id".into(), "20250101T000000Z-old".into());
    old.insert("answer_mean_ns".into(), "99000000".into());
    old.insert("answer_meas_mean_ns".into(), "99000000".into());
    t2.push(old);
    let r = report_of(&i, BaselineMode::Both);
    assert_eq!(r.values["T2-S-LANE-TIME"], "44.4");
}

#[test]
fn repeats_of_the_latest_run_are_averaged() {
    let mut i = input(None);
    let t2 = i.table2.as_mut().unwrap();
    set(t2, "kpir-kvs-s@256,d3", "answer_mean_ns", "148000000");
    set(t2, "kpir-kvs-s@256,d3", "answer_meas_mean_ns", "148000000");
    let mut again = t2
        .iter()
        .find(|r| r.variant() == "kpir-kvs-s@256,d3")
        .unwrap()
        .clone();
    again.insert("answer_mean_ns".into(), "149600000".into());
    again.insert("answer_meas_mean_ns".into(), "149600000".into());
    t2.push(again);
    let r = report_of(&i, BaselineMode::Both);
    assert_eq!(r.values["T2-S-GEN-TIME"], "148.8");
    assert!(r.failures().is_empty(), "{:?}", r.failures());
}

#[test]
fn repeats_that_disagree_on_a_size_are_an_error() {
    let mut i = input(None);
    let t2 = i.table2.as_mut().unwrap();
    let mut again = t2
        .iter()
        .find(|r| r.variant() == "ibff-s@256,d3")
        .unwrap()
        .clone();
    again.insert("query_bytes".into(), "113200".into());
    t2.push(again);
    let r = report_of(&i, BaselineMode::Both);
    assert!(
        r.failures()
            .iter()
            .any(|f| f.message.contains("repeats disagree on `query_bytes`"))
    );
}

#[test]
fn only_contract_typed_secure_rows_reach_a_table() {
    let mut i = input(None);
    let t2 = i.table2.as_mut().unwrap();
    let base = t2
        .iter()
        .find(|r| r.variant() == "lanepir-s@256")
        .unwrap()
        .clone();
    for (col, val, expect) in [
        ("contract", "0", "contract = 0"),
        ("path", "dyn", "path = dyn"),
        ("insecure", "1", "insecure = 1"),
    ] {
        let mut r = base.clone();
        r.insert("run_id".into(), "20270101T000000Z-newer".into()); // newer, so it would win
        r.insert("answer_mean_ns".into(), "1000000".into());
        r.insert(col.into(), val.into());
        if col == "contract" {
            r.insert("non_contract".into(), "samples".into());
        }
        t2.push(r);
        let _ = expect;
    }
    let r = report_of(&i, BaselineMode::Both);
    assert_eq!(
        r.values["T2-S-LANE-TIME"], "44.4",
        "excluded rows must not win"
    );
    let s = &r.files["summary.md"];
    for expect in ["contract = 0 (samples)", "path = dyn", "insecure = 1"] {
        assert!(
            s.contains(expect),
            "summary.md should list the excluded row: {expect}\n{s}"
        );
    }
}

#[test]
fn bold_marks_every_tied_best_and_the_zero_map() {
    let r = report(None, BaselineMode::Both);
    let tex = &r.files["tables.tex"];
    // 0.94 twice (hom and Chalamet layout), 1.47 twice (kvs and Chalamet layout).
    assert_eq!(tex.matches(r"$\mathbf{0.94}$").count(), 2);
    assert_eq!(tex.matches(r"$\mathbf{1.47}$").count(), 2);
    // Map 0: bold in the three rows that have it, in each shape block.
    assert_eq!(tex.matches(r"$\mathbf{0}$").count(), 5);
}

#[test]
fn a_missing_row_prints_not_run() {
    let mut i = input(None);
    i.table2
        .as_mut()
        .unwrap()
        .retain(|r| r.variant() != "chalamet-layout-f@256");
    let r = report_of(&i, BaselineMode::Both);
    assert!(
        r.files["tables.tex"]
            .contains(r"\chalamet layout, one hint & \multicolumn{6}{c}{not run} \\")
    );
    assert!(r.files["summary.md"].contains("| `T2-F-CHL` | `chalamet-layout-f@256` | not run |"));
    // The bold of the remaining rows is recomputed without it.
    assert!(r.files["tables.tex"].contains(r"$\mathbf{0.94}$"));
}

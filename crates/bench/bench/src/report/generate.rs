//! Row checks and [`generate`]: the parsed inputs to a [`Report`].

use super::select::Selection;
use super::*;
use keyword_pir_recipe::PinValue;
use std::collections::BTreeMap;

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

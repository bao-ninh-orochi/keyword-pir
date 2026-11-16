//! `keyword-pir-bench`: one binary with the subcommands `list`, `params`, `pins`, `expand`, `appb`, `setup`,
//! `report` and `drift`.
//!
//! Exit codes: 0 ok, 1 error, 2 usage (clap), 3 pin drift, 4 `report --verify` failed, 5 `drift` FAIL,
//! 6 the expansion gate (D70).

use clap::Parser;
use keyword_pir_bench::catalog::Catalog;
use keyword_pir_bench::cli::{Cli, Cmd, parse_format};
use keyword_pir_bench::error::BenchError;
use keyword_pir_bench::pins::PinMode;
use keyword_pir_bench::report::{self, BaselineMode, ReportOptions};
use keyword_pir_bench::{list, run};

fn main() {
    let cli = Cli::parse();
    match dispatch(cli) {
        Ok(code) => std::process::exit(code),
        Err(e) => {
            eprintln!("keyword-pir-bench: {e}");
            std::process::exit(e.exit_code());
        }
    }
}

fn dispatch(cli: Cli) -> Result<i32, BenchError> {
    match cli.cmd {
        Cmd::List {
            format,
            recipes_dir,
        } => {
            let c = Catalog::load(Some(&recipes_dir))?;
            print!("{}", list::render(&c, parse_format(&format)?)?);
            Ok(0)
        }
        Cmd::Params { common, select } => {
            run::params(&common, &select)?;
            Ok(0)
        }
        Cmd::Pins {
            common,
            select,
            write,
            verify_only,
        } => {
            let mode = if write {
                PinMode::Rewrite
            } else if verify_only {
                PinMode::VerifyOnly
            } else {
                PinMode::WriteMissing
            };
            let report = run::pins(&common, &select, mode)?;
            if report.drifted > 0 {
                eprintln!(
                    "keyword-pir-bench: {} variants drifted from their pins",
                    report.drifted
                );
                return Ok(3);
            }
            if report.unpinned > 0 {
                eprintln!(
                    "keyword-pir-bench: {} variants have no pins",
                    report.unpinned
                );
                return Ok(1);
            }
            Ok(0)
        }
        Cmd::Expand {
            common,
            beta,
            eta,
            lanes,
            seeds,
            variants,
            jobs,
        } => {
            let rows = run::expand_cmd(
                &common,
                &run::ExpandKnobs {
                    beta,
                    eta,
                    lanes: &lanes,
                    seeds: seeds.as_deref(),
                    variants: &variants,
                    jobs,
                },
            )?;
            println!(
                "expand: {} rows -> {}",
                rows.len(),
                run::csv_path(
                    &common.results(),
                    keyword_pir_bench::csv::Kind::Bench(
                        keyword_pir_recipe::result::Bench::Expansion
                    )
                )
                .display()
            );
            Ok(0)
        }
        Cmd::Appb {
            common,
            lanes,
            seeds,
            arity,
        } => {
            let rows = run::appb_cmd(&common, &lanes, seeds.as_deref(), arity)?;
            println!(
                "appb: {} rows -> {}",
                rows.len(),
                run::csv_path(&common.results(), keyword_pir_bench::csv::Kind::Appb).display()
            );
            Ok(0)
        }
        Cmd::Setup(args) => {
            run::setup(&args)?;
            Ok(0)
        }
        Cmd::Report {
            common,
            table2_from,
            table3_from,
            setup_from,
            out_dir,
            baselines,
            session,
            verify,
            figure_baseline,
            paper,
        } => {
            let results = common.results();
            let out = out_dir.unwrap_or_else(|| results.join("report"));
            let opts = ReportOptions {
                results_dir: results,
                table2_from,
                table3_from,
                setup_from,
                out_dir: Some(out.clone()),
                baselines: baselines.parse::<BaselineMode>().map_err(invalid)?,
                session,
                verify,
                dev: common.dev,
                figure_baseline,
                paper,
                recipes_dir: Some(common.recipes_dir.clone()),
                ..ReportOptions::default()
            };
            let report = report::run(&opts);
            report::write(&report, &out).map_err(invalid)?;
            for i in &report.issues {
                eprintln!("report: {:?} {:?}: {}", i.severity, i.kind, i.message);
            }
            println!("report: {} files -> {}", report.files.len(), out.display());
            let code = report.exit_code(verify);
            if code != 0 {
                eprintln!("keyword-pir-bench: report --verify failed (exit {code})");
            }
            Ok(code)
        }
        Cmd::Drift {
            common,
            table2_from,
            table3_from,
            out_dir,
            session,
        } => {
            let results = common.results();
            let out = out_dir.unwrap_or_else(|| results.join("report"));
            let opts = ReportOptions {
                results_dir: results,
                table2_from,
                table3_from,
                session,
                dev: common.dev,
                ..ReportOptions::default()
            };
            // Unreadable files and an empty comparison are Fail issues of the table.
            let (table, _) = report::drift_only(&opts);
            std::fs::create_dir_all(&out).map_err(|e| invalid(e.to_string()))?;
            std::fs::write(out.join("drift.md"), table.to_markdown())
                .map_err(|e| invalid(e.to_string()))?;
            std::fs::write(out.join("drift.csv"), table.to_csv())
                .map_err(|e| invalid(e.to_string()))?;
            for i in &table.issues {
                eprintln!("drift: {}", i.message);
            }
            println!(
                "drift: {} comparisons -> {}",
                table.compared(),
                out.display()
            );
            let failed = table.failed()
                || table
                    .issues
                    .iter()
                    .any(|i| i.severity == report::Severity::Fail);
            Ok(if failed { 5 } else { 0 })
        }
    }
}

#[allow(clippy::needless_pass_by_value)] // call sites pass a `&str` or a `String`, never a reference to one
fn invalid(what: impl ToString) -> BenchError {
    BenchError::InvalidArgs {
        what: what.to_string(),
    }
}

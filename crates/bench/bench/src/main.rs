//! `keyword-pir-bench`: one binary with the subcommands `list`, `params`, `pins`, `expand`, `appb` and `setup`.
//! `report` and `drift` are declared and answer "not yet wired" until the report PR (9b).
//!
//! Exit codes: 0 ok, 1 error, 2 usage (clap), 3 pin drift.

use clap::Parser;
use keyword_pir_bench::catalog::Catalog;
use keyword_pir_bench::cli::{Cli, Cmd, parse_format};
use keyword_pir_bench::error::BenchError;
use keyword_pir_bench::pins::PinMode;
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
                beta,
                eta,
                &lanes,
                seeds.as_deref(),
                &variants,
                jobs,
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
        Cmd::Report => Err(BenchError::NotWired {
            what: "report".into(),
        }),
        Cmd::Drift => Err(BenchError::NotWired {
            what: "drift".into(),
        }),
    }
}

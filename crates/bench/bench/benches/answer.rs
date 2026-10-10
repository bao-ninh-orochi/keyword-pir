//! `answer`: the paper's Ans column and every wire size, measured under the shared Criterion contract over a pool of
//! 64 keyword queries (09 sections 1 and 2). One row per run in `answer.csv`.
//!
//! `cargo bench -p keyword-pir-bench --bench answer -- --recipe lanepir-s@256`
//!
//! The recipe is dispatched through `keyword-pir-zoo`, so the timed call is the typed `K::answer`. Any guard,
//! self-check, size or pin failure exits non-zero and writes no row.

use clap::Parser;
use keyword_pir_bench::cli::AnswerArgs;
use keyword_pir_bench::run;

fn main() {
    let args = AnswerArgs::parse();
    if let Err(e) = run::answer(&args) {
        eprintln!("answer: {e}");
        std::process::exit(e.exit_code());
    }
}

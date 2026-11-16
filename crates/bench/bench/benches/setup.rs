//! `setup`: wall-clock trials of Setup with their phases (`fit`, `place`, `solve`, `peel`, `hint`), single-threaded,
//! one row per trial in `setup.csv` (`docs/bench.md`).
//!
//! `cargo bench -p keyword-pir-bench --bench setup -- --recipe lanepir-s@256 --trials 3`

use clap::Parser;
use keyword_pir_bench::cli::SetupArgs;
use keyword_pir_bench::run;

fn main() {
    let args = SetupArgs::parse();
    if let Err(e) = run::setup(&args) {
        eprintln!("setup: {e}");
        std::process::exit(e.exit_code());
    }
}

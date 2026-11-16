//! `kernel_parity`: the typed Sigma_lane `answer` against the PIR's own `answer` on the same matrix, within 3
//! percent (`docs/bench.md`). A manual gate for the author's machine: it is never run in CI or by `--dev`.
//!
//! `cargo bench -p keyword-pir-bench --bench kernel_parity -- --recipe lanepir-f@256`

use clap::Parser;
use keyword_pir_bench::cli::ParityArgs;
use keyword_pir_bench::run;

fn main() {
    let args = ParityArgs::parse();
    if let Err(e) = run::kernel_parity(&args) {
        eprintln!("kernel_parity: {e}");
        std::process::exit(e.exit_code());
    }
}

//! The `keyword-pir` binary: the built-in catalogue and the embedded recipes behind the command line.
//! It has no Criterion dependency, so it can never produce contract timings (D37).

fn main() -> std::process::ExitCode {
    keyword_pir_cli::main(keyword_pir_catalogue::builtin())
}

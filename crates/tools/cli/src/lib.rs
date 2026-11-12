//! # keyword-pir-cli
//!
//! The `keyword-pir` command line (`07` section 5): look at the catalogue (`list`, `show`, `zoo`), read the
//! compatibility matrix (`matrix`, `why-not`), resolve and plan a composition (`explain`, `explain-expr`,
//! `estimate`), build and check one on a small store (`run`, `trace`), and keep the generated documents fresh
//! (`docs`).
//!
//! Exit codes: 0 ok; 1 an internal error; 2 an incompatible combination; 3 a correctness failure in `run`; 4 a
//! usage error.
//!
//! The crate depends on no Criterion, so no command here can produce a contract number (D37): `run` stamps
//! `contract = false` and takes its timings from the core `Stopwatch`.
//!
//! An external researcher links their own plugin and keeps this front end:
//!
//! ```ignore
//! fn main() -> std::process::ExitCode {
//!     let mut r = keyword_pir_catalogue::builtin();
//!     my_pir::register(&mut r).expect("a fresh id");
//!     keyword_pir_cli::main(r)
//! }
//! ```
//!
//! Server work is described as "Answer runs k times, each on a database of N cells".

pub mod args;
pub mod catalogue_cmds;
pub mod docs;
pub mod explain;
pub mod fmtx;
pub mod matrix_cmds;
pub mod provenance;
pub mod run;
pub mod target;

use args::{Cli, Cmd};
use clap::Parser;
use keyword_pir_catalogue::register_recipes;
use keyword_pir_recipe::Recipe;
use keyword_pir_registry::Registry;
use std::io::Write;
use std::process::ExitCode;

/// Exit codes of `07` section 5.
pub mod exit {
    /// Success.
    pub const OK: u8 = 0;
    /// An internal error.
    pub const INTERNAL: u8 = 1;
    /// An incompatible combination.
    pub const INCOMPATIBLE: u8 = 2;
    /// A correctness failure in `run`.
    pub const CHECK: u8 = 3;
    /// A usage error.
    pub const USAGE: u8 = 4;
}

/// A command's failure: a message for stderr and an exit code.
#[derive(Debug)]
pub struct Failure {
    /// The exit code (see [`exit`]).
    pub code: u8,
    /// The message.
    pub message: String,
}

impl Failure {
    /// A usage error (exit 4).
    pub fn usage(message: impl Into<String>) -> Self {
        Failure {
            code: exit::USAGE,
            message: message.into(),
        }
    }

    /// An incompatible combination (exit 2).
    pub fn incompatible(message: impl Into<String>) -> Self {
        Failure {
            code: exit::INCOMPATIBLE,
            message: message.into(),
        }
    }

    /// An internal error (exit 1).
    pub fn internal(message: impl Into<String>) -> Self {
        Failure {
            code: exit::INTERNAL,
            message: message.into(),
        }
    }
}

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for Failure {}

/// A core error by what it says about the caller: bad parameters are a usage error (4), a combination the
/// framework refuses is incompatible (2, with the `E-ALIGN` code of a misaligned one), anything else internal (1).
impl From<keyword_pir_core::Error> for Failure {
    fn from(e: keyword_pir_core::Error) -> Self {
        use keyword_pir_core::ErrorKind;
        let msg = e.to_string();
        match e.kind() {
            ErrorKind::Misaligned => Failure::incompatible(format!("E-ALIGN: {msg}")),
            ErrorKind::Unsupported => Failure::incompatible(msg),
            ErrorKind::InvalidParams => Failure::usage(msg),
            _ => Failure::internal(msg),
        }
    }
}

/// What a command prints on stdout and the exit code it asks for.
#[derive(Debug)]
pub struct Output {
    /// The text for stdout.
    pub text: String,
    /// The text for stderr (a failure summary next to a report that still goes to stdout); empty for none.
    pub err: String,
    /// The exit code.
    pub code: u8,
}

impl Output {
    /// Text and exit 0.
    pub fn ok(text: impl Into<String>) -> Self {
        Output {
            text: text.into(),
            err: String::new(),
            code: exit::OK,
        }
    }
}

/// A command's result.
pub type CmdResult = Result<Output, Failure>;

/// The registry with its recipes: what every command reads.
pub struct Ctx {
    /// The catalogue, with the zoo triples registered.
    pub reg: Registry,
    /// The embedded recipes, in file order.
    pub recipes: Vec<Recipe>,
}

impl Ctx {
    /// Register the zoo triples of the embedded recipes in `reg`.
    ///
    /// # Errors
    /// [`Failure`] when an embedded recipe does not parse or register.
    pub fn new(mut reg: Registry) -> Result<Ctx, Failure> {
        let recipes = keyword_pir_zoo::load_embedded()
            .map_err(|e| Failure::internal(format!("embedded recipes: {e}")))?;
        register_recipes(&mut reg, &recipes)?;
        Ok(Ctx { reg, recipes })
    }
}

/// Run one command line (without the program name) against `ctx`.
///
/// # Errors
/// [`Failure`] with its exit code, as for every command; a usage error carries clap's text.
pub fn execute(ctx: &Ctx, argv: &[String]) -> CmdResult {
    let cli = match Cli::try_parse_from(
        std::iter::once("keyword-pir".to_string()).chain(argv.iter().cloned()),
    ) {
        Ok(c) => c,
        Err(e) => {
            return match e.kind() {
                clap::error::ErrorKind::DisplayHelp
                | clap::error::ErrorKind::DisplayVersion
                | clap::error::ErrorKind::DisplayHelpOnMissingArgumentOrSubcommand => {
                    Ok(Output::ok(e.to_string()))
                }
                _ => {
                    // clap's text starts with `error: `, and `main` adds the same prefix.
                    let text = e.to_string();
                    let text = text.trim_end();
                    Err(Failure::usage(
                        text.strip_prefix("error: ").unwrap_or(text).to_string(),
                    ))
                }
            };
        }
    };
    match cli.cmd {
        Cmd::List(a) => catalogue_cmds::list(ctx, &a),
        Cmd::Show(a) => catalogue_cmds::show(ctx, &a),
        Cmd::Zoo(a) => catalogue_cmds::zoo(ctx, &a),
        Cmd::Matrix(a) => matrix_cmds::matrix(ctx, &a),
        Cmd::WhyNot(a) => matrix_cmds::why_not(ctx, &a),
        Cmd::Explain(a) => explain::explain(ctx, &a),
        Cmd::ExplainExpr(a) => explain::explain_expr(ctx, &a),
        Cmd::Estimate(a) => explain::estimate(ctx, &a),
        Cmd::Run(a) => run::run(ctx, &a),
        Cmd::Trace(a) => run::trace(ctx, &a),
        Cmd::Docs(a) => docs::docs(ctx, &a),
    }
}

/// The arguments as text.
///
/// # Errors
/// A usage [`Failure`] naming the argument when one is not valid UTF-8 (`std::env::args` would panic).
pub fn utf8_args(
    args: impl IntoIterator<Item = std::ffi::OsString>,
) -> Result<Vec<String>, Failure> {
    args.into_iter()
        .enumerate()
        .map(|(i, a)| {
            a.into_string().map_err(|bad| {
                Failure::usage(format!("argument {} is not valid UTF-8: {bad:?}", i + 1))
            })
        })
        .collect()
}

/// The program: parse the arguments, run the command, print, and return the exit code.
#[must_use]
pub fn main(registry: Registry) -> ExitCode {
    let result = utf8_args(std::env::args_os().skip(1))
        .and_then(|argv| Ctx::new(registry).and_then(|ctx| execute(&ctx, &argv)));
    match result {
        Ok(out) => {
            let mut stdout = std::io::stdout().lock();
            // A closed pipe (`| head`) is not an error of ours.
            let _ = stdout.write_all(out.text.as_bytes());
            let _ = stdout.flush();
            if !out.err.is_empty() {
                eprint!("{}", out.err);
            }
            ExitCode::from(out.code)
        }
        Err(f) => {
            eprintln!("error: {f}");
            ExitCode::from(f.code)
        }
    }
}

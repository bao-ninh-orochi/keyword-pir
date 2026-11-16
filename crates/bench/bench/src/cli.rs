// PORTED-FROM: LanePIR crates/lanepir-bench/src/cli.rs @ 13b6a5a4cc3f17970893baf998638be9bd0509ad (Apache-2.0)
// Changed: `--config` becomes `--recipe <variant>`; the scale flags (`--dev`, `--m`, `--value-bytes`), the recipe and results directories, the subcommands of the one binary `keyword-pir-bench` and the override flags that clear `contract` (D40) are new; the hidden `--bench` swallow is kept.

//! The command line: flags shared by every bench target and subcommand, the bench-target arguments, and the
//! subcommands of the binary `keyword-pir-bench`.

use std::path::PathBuf;

use clap::{Args, Parser, Subcommand};

use crate::catalog::{Scale, Selection};
use crate::error::BenchError;
use crate::list::Format;

/// Flags common to every bench target and subcommand.
#[derive(Args, Debug, Clone)]
pub struct Common {
    /// Results directory (CSVs, `run.json`, the dev pin cache). Default: `$KWPIR_RESULTS_DIR`, else `results/`.
    #[arg(long)]
    pub results_dir: Option<PathBuf>,

    /// Directory of the recipe files; pins are written here at the paper scale. The embedded copies are used
    /// when it does not exist.
    #[arg(long, default_value = "recipes")]
    pub recipes_dir: PathBuf,

    /// Dev (smoke) scale: `m = 8192`, 32-byte values. Rows carry `table = dev`; pins go to the results cache.
    #[arg(long)]
    pub dev: bool,

    /// Override the number of key-value pairs (a rescaled run, like `--dev`).
    #[arg(long)]
    pub m: Option<u64>,

    /// Override the value size in bytes.
    #[arg(long)]
    pub value_bytes: Option<u32>,

    /// Soft ceiling on live memory in GiB for the pre-flight guard (default: 90 percent of RAM).
    #[arg(long)]
    pub max_mem_gb: Option<f64>,

    /// Run against a debug build instead of refusing to start (the rows are then non-contract).
    #[arg(long, hide = true)]
    pub allow_debug: bool,

    /// Run a paper-scale recipe whose pins are not written yet (the row is then non-contract).
    #[arg(long)]
    pub allow_unpinned: bool,

    /// Accepted and ignored: `cargo bench` appends `--bench` to the argv of every `harness = false` target.
    #[arg(long, hide = true)]
    pub bench: bool,
}

impl Common {
    /// The scale these flags ask for.
    #[must_use]
    pub fn scale(&self) -> Scale {
        Scale {
            dev: self.dev,
            m: self.m,
            value_bytes: self.value_bytes,
        }
    }

    /// The results directory.
    #[must_use]
    pub fn results(&self) -> PathBuf {
        self.results_dir
            .clone()
            .unwrap_or_else(crate::csv::results_dir)
    }
}

/// Which variants a subcommand works on.
#[derive(Args, Debug, Clone, Default)]
pub struct Select {
    /// Variant id or base id; repeatable (a base id means every variant). Default: every paper variant.
    #[arg(long = "recipe")]
    pub recipes: Vec<String>,

    /// Keep recipes with any of these tags (repeatable).
    #[arg(long = "tag")]
    pub tags: Vec<String>,

    /// Keep recipes feeding these tables: `2`, `3`, `setup`, `fig-expansion` (comma separated).
    #[arg(long, value_delimiter = ',')]
    pub tables: Vec<String>,
}

impl Select {
    /// As a [`Selection`].
    #[must_use]
    pub fn selection(&self) -> Selection {
        Selection {
            recipes: self.recipes.clone(),
            tags: self.tags.clone(),
            tables: self.tables.clone(),
        }
    }
}

/// The Criterion contract's tunables; the defaults are the contract, any other value clears `contract`.
#[derive(Args, Debug, Clone)]
pub struct Knobs {
    /// Criterion sample size.
    #[arg(long = "samples", default_value_t = 100)]
    pub samples: usize,

    /// Criterion warm-up in seconds.
    #[arg(long, default_value_t = 3.0)]
    pub warmup_secs: f64,

    /// Criterion measurement time in seconds.
    #[arg(long, default_value_t = 5.0)]
    pub measurement_secs: f64,
}

/// Arguments of the `answer` bench target.
#[derive(Parser, Debug, Clone)]
#[command(
    about = "Measures the server Answer of one recipe variant under the shared Criterion contract"
)]
pub struct AnswerArgs {
    /// Common flags.
    #[command(flatten)]
    pub common: Common,

    /// The variant to run, for example `lanepir-s@256` (a bare base id means its first variant).
    #[arg(long)]
    pub recipe: String,

    /// Criterion tunables.
    #[command(flatten)]
    pub knobs: Knobs,

    /// Override the recipe's master seed (clears `contract`).
    #[arg(long)]
    pub seed: Option<u64>,

    /// Present and absent keys of the self-check, at least 1 (clears `contract` unless 16).
    #[arg(long, value_parser = parse_selfcheck_keys)]
    pub selfcheck_keys: Option<usize>,
}

/// The wall-clock trials of the `setup` bench by default: the contract's three, which `setup-times` states.
pub const DEFAULT_TRIALS: u32 = 3;

/// Arguments of the `setup` bench target and subcommand.
#[derive(Parser, Debug, Clone)]
#[command(about = "Times Setup of one recipe variant: wall-clock trials with their phases")]
pub struct SetupArgs {
    /// Common flags.
    #[command(flatten)]
    pub common: Common,

    /// The variant to run.
    #[arg(long)]
    pub recipe: String,

    /// Wall-clock trials (the contract is 3).
    #[arg(long, default_value_t = DEFAULT_TRIALS, value_parser = clap::value_parser!(u32).range(1..))]
    pub trials: u32,

    /// End-to-end check after the `last` trial, after `every` trial, or `none`.
    #[arg(long, default_value = "last", value_parser = ["last", "every", "none"])]
    pub selfcheck: String,
}

/// Arguments of the `kernel_parity` bench target.
#[derive(Parser, Debug, Clone)]
#[command(
    about = "Compares the typed Sigma_lane Answer with the PIR's own Answer on the same matrix (manual gate)"
)]
pub struct ParityArgs {
    /// Common flags.
    #[command(flatten)]
    pub common: Common,

    /// A `linear` variant (default `lanepir-f@256`).
    #[arg(long, default_value = "lanepir-f@256")]
    pub recipe: String,

    /// Criterion tunables.
    #[command(flatten)]
    pub knobs: Knobs,
}

/// The binary `keyword-pir-bench`.
#[derive(Parser, Debug)]
#[command(
    name = "keyword-pir-bench",
    version,
    about = "Bench, pins and studies of the keyword-PIR framework"
)]
pub struct Cli {
    /// The subcommand.
    #[command(subcommand)]
    pub cmd: Cmd,
}

/// The subcommands.
#[derive(Subcommand, Debug)]
pub enum Cmd {
    /// List the recipes and variants (`--format sh` prints the bash arrays of `scripts/lib.sh`).
    List {
        /// `table`, `json` or `sh`.
        #[arg(long, default_value = "table", value_parser = ["table", "json", "sh"])]
        format: String,
        /// Directory of the recipe files (embedded copies if absent).
        #[arg(long, default_value = "recipes")]
        recipes_dir: PathBuf,
    },
    /// Analytic parameters and costs of the variants (plans only; nothing is allocated).
    Params {
        /// Common flags.
        #[command(flatten)]
        common: Common,
        /// Which variants.
        #[command(flatten)]
        select: Select,
    },
    /// Write missing pins, verify present ones (exit 3 on drift).
    Pins {
        /// Common flags.
        #[command(flatten)]
        common: Common,
        /// Which variants.
        #[command(flatten)]
        select: Select,
        /// Overwrite existing pins: a deliberate re-pin (D74).
        #[arg(long, conflicts_with = "verify_only")]
        write: bool,
        /// Never write; report missing pins.
        #[arg(long)]
        verify_only: bool,
    },
    /// The expansion study of Fig. expansion: smallest rho placing every key, by lane count and layout.
    Expand {
        /// Common flags.
        #[command(flatten)]
        common: Common,
        /// Ribbon band width (32, 64, 128, 256).
        #[arg(long, default_value_t = 128)]
        beta: u32,
        /// Any-lane window.
        #[arg(long)]
        eta: Option<u32>,
        /// Lane counts, comma separated. Default: the recipe's grid (`--dev`: 1,4,16).
        #[arg(long, value_delimiter = ',')]
        lanes: Vec<u32>,
        /// Seeds: `1..5` (inclusive) or `1,2,3`.
        #[arg(long)]
        seeds: Option<String>,
        /// Layouts: `any-lane`, `hash-lane` (`single` runs at L = 1 only, D70).
        #[arg(long, value_delimiter = ',', default_value = "any-lane,hash-lane")]
        variants: Vec<String>,
        /// Worker threads over `(layout, L, seed)` jobs.
        #[arg(long)]
        jobs: Option<u32>,
    },
    /// The Appendix B count: keys whose BFF probes share a lane of a row-major layout.
    Appb {
        /// Common flags.
        #[command(flatten)]
        common: Common,
        /// Lane counts (default: the recipe's, `--dev`: 7).
        #[arg(long, value_delimiter = ',')]
        lanes: Vec<u32>,
        /// Seeds: `1..3` (inclusive) or `1,2,3`.
        #[arg(long)]
        seeds: Option<String>,
        /// BFF arity.
        #[arg(long)]
        arity: Option<u32>,
    },
    /// Setup phase times of one variant (same as the `setup` bench target).
    Setup(SetupArgs),
    /// The report generator: `tables.tex`, `summary.md`, `est-map.md`, `setup.tex`, the figure data and the drift
    /// table from the CSVs of the results directory (exit 4 on `--verify` failure, 6 on the expansion gate alone).
    Report {
        /// Common flags (`--results-dir`, `--recipes-dir`, `--dev`).
        #[command(flatten)]
        common: Common,
        /// Directory whose `answer.csv` feeds Tables II to IV (none: they are not requested); every variant is
        /// taken from it by recipe, whatever its `table` tag. Its `expansion.csv`, `appb.csv` and `params.csv` feed
        /// the expansion study, Appendix B and the plan columns. Without it `params.csv` comes from
        /// `--table3-from` or the results directory.
        #[arg(long)]
        table2_from: Option<PathBuf>,
        /// A second directory with `answer.csv` rows (the earlier two-machine layout); its rows join those of
        /// `--table2-from`. Its `setup.csv` (without `--setup-from`) and `baselines/` feed Table V and the drift
        /// table; without it they come from the results directory.
        #[arg(long)]
        table3_from: Option<PathBuf>,
        /// A directory whose `setup.csv` feeds Table V; repeat it when the setups ran on several instances (the
        /// paper run: 256 B and 1024 B).
        #[arg(long)]
        setup_from: Vec<PathBuf>,
        /// Where the report is written. Default: `<results-dir>/report`.
        #[arg(long)]
        out_dir: Option<PathBuf>,
        /// `native` skips the drift table; `external` and `both` compute it when `baselines/` exists. The tables
        /// always print native rows.
        #[arg(long, default_value = "both", value_parser = ["native", "external", "both"])]
        baselines: String,
        /// A native row and its authors'-code pair must share a `run_id`.
        #[arg(long)]
        session: bool,
        /// Exit non-zero on a contract violation, a missing row, pin drift or a failed gate.
        #[arg(long)]
        verify: bool,
        /// The existing `e2_expansion.csv`, for the D70 gate.
        #[arg(long)]
        figure_baseline: Option<PathBuf>,
        /// The paper's `main.tex`: warn when its sha256 differs from the one the contract was read from.
        #[arg(long)]
        paper: Option<PathBuf>,
    },
    /// Drift of the native rows against the authors' code (`<results-dir>/baselines`); exit 5 on FAIL, on an
    /// unreadable file and when nothing was compared.
    Drift {
        /// Common flags.
        #[command(flatten)]
        common: Common,
        /// Directory whose `answer.csv` holds the native rows (default: the results directory).
        #[arg(long)]
        table2_from: Option<PathBuf>,
        /// A second directory with native rows; its `baselines/` is compared (default: the results directory).
        #[arg(long)]
        table3_from: Option<PathBuf>,
        /// Where `drift.md` and `drift.csv` are written. Default: `<results-dir>/report`.
        #[arg(long)]
        out_dir: Option<PathBuf>,
        /// The pair must share a `run_id`.
        #[arg(long)]
        session: bool,
    },
}

/// The value of `--selfcheck-keys`: a count of at least 1, so that something is decoded and sized.
fn parse_selfcheck_keys(s: &str) -> Result<usize, String> {
    match s.parse::<usize>() {
        Ok(n) if n >= 1 => Ok(n),
        _ => Err(format!("`{s}` is not a number of keys, at least 1")),
    }
}

/// The most seeds one `a..b` range may name: it is expanded into a `Vec`, so an unbounded range would allocate
/// without limit.
pub const MAX_SEEDS: u64 = 10_000;

/// Parse `1..5` (inclusive; at most [`MAX_SEEDS`] seeds) or `1,2,3`.
///
/// # Errors
/// [`BenchError::InvalidArgs`] for anything else.
pub fn parse_seeds(s: &str) -> Result<Vec<u64>, BenchError> {
    let bad = || BenchError::InvalidArgs {
        what: format!("seeds `{s}`: use a..b (inclusive) or a,b,c"),
    };
    if let Some((a, b)) = s.split_once("..") {
        let (a, b): (u64, u64) = (
            a.trim().parse().map_err(|_| bad())?,
            b.trim().parse().map_err(|_| bad())?,
        );
        if a > b || b - a >= MAX_SEEDS {
            return Err(bad());
        }
        return Ok((a..=b).collect());
    }
    s.split(',')
        .map(|x| x.trim().parse::<u64>().map_err(|_| bad()))
        .collect()
}

/// Parse the `--format` of `list`.
///
/// # Errors
/// [`BenchError::InvalidArgs`] for an unknown format.
pub fn parse_format(s: &str) -> Result<Format, BenchError> {
    match s {
        "table" => Ok(Format::Table),
        "json" => Ok(Format::Json),
        "sh" => Ok(Format::Sh),
        other => Err(BenchError::InvalidArgs {
            what: format!("format `{other}`"),
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::CommandFactory;

    #[test]
    fn the_command_line_is_well_formed() {
        Cli::command().debug_assert();
        AnswerArgs::command().debug_assert();
        SetupArgs::command().debug_assert();
        ParityArgs::command().debug_assert();
    }

    #[test]
    fn selfcheck_keys_must_be_at_least_one() {
        let ok =
            AnswerArgs::try_parse_from(["answer", "--recipe", "dev-s", "--selfcheck-keys", "4"]);
        assert_eq!(ok.unwrap().selfcheck_keys, Some(4));
        for bad in ["0", "-1", "x"] {
            let e = AnswerArgs::try_parse_from([
                "answer",
                "--recipe",
                "dev-s",
                "--selfcheck-keys",
                bad,
            ]);
            assert!(e.is_err(), "{bad}");
        }
    }

    #[test]
    fn seeds_parse_as_ranges_and_lists() {
        assert_eq!(parse_seeds("1..3").unwrap(), [1, 2, 3]);
        assert_eq!(parse_seeds("4,9").unwrap(), [4, 9]);
        assert!(parse_seeds("3..1").is_err());
        assert_eq!(parse_seeds(" 1 .. 3 ").unwrap(), [1, 2, 3]);
        assert_eq!(parse_seeds("1..10000").unwrap().len(), 10_000);
        assert!(parse_seeds("1..10001").is_err());
        assert!(parse_seeds("0..18446744073709551615").is_err());
        assert!(parse_seeds("x").is_err());
    }

    #[test]
    fn report_and_drift_parse() {
        let c = Cli::try_parse_from([
            "keyword-pir-bench",
            "report",
            "--dev",
            "--table2-from",
            "a",
            "--table3-from",
            "b",
            "--setup-from",
            "c",
            "--setup-from",
            "d",
            "--baselines",
            "native",
            "--verify",
            "--session",
        ])
        .unwrap();
        match c.cmd {
            Cmd::Report {
                verify: true,
                session: true,
                setup_from,
                ..
            } => assert_eq!(setup_from.len(), 2),
            other => panic!("{other:?}"),
        }
        assert!(
            Cli::try_parse_from(["keyword-pir-bench", "report", "--baselines", "quoted"]).is_err()
        );
        let d = Cli::try_parse_from(["keyword-pir-bench", "drift", "--results-dir", "r"]).unwrap();
        assert!(matches!(d.cmd, Cmd::Drift { .. }));
    }

    #[test]
    fn cargo_bench_flag_is_swallowed() {
        let a = AnswerArgs::try_parse_from(["answer", "--recipe", "dev-s", "--bench"]).unwrap();
        assert!(a.common.bench);
        assert_eq!(a.knobs.samples, 100);
    }
}

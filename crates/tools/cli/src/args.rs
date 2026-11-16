//! The command line of `07` section 5, as clap derive types.
use clap::{Args, Parser, Subcommand, ValueEnum};

/// `keyword-pir`: compose, check and plan keyword PIRs.
#[derive(Parser, Debug)]
#[command(
    name = "keyword-pir",
    version,
    about = "Compose, check and plan keyword PIRs: a construction, an index PIR and an adapter expression",
    long_about = "A keyword PIR is a triple (construction, index PIR, adapter expression). This tool lists the \
catalogue, evaluates the compatibility matrix, plans costs without a Setup, and builds a composition on a small \
store to check that present keys decode and absent keys give bottom. It never produces contract timings: those \
come from the bench crate (D37).\n\nExit codes: 0 ok; 1 internal error; 2 incompatible combination; 3 correctness \
failure in `run`; 4 usage error.",
    term_width = 100,
    max_term_width = 100
)]
pub struct Cli {
    /// The command.
    #[command(subcommand)]
    pub cmd: Cmd,
}

/// The commands.
#[derive(Subcommand, Debug)]
pub enum Cmd {
    /// List the catalogue (index PIRs, adapters, compilers, constructions)
    List(ListArgs),
    /// Show one entry: parameters, capabilities, citations, notes
    Show(ShowArgs),
    /// List the named recipes of the zoo and their variants
    Zoo(ZooArgs),
    /// Print the compatibility matrix
    Matrix(MatrixArgs),
    /// Say why a triple is refused, and what to change; exit 2 if it is
    #[command(name = "why-not")]
    WhyNot(WhyNotArgs),
    /// Explain a composition: its parts, the theorem, the matrix cell
    Explain(TargetArgs),
    /// Parse and resolve an adapter expression
    #[command(name = "explain-expr")]
    ExplainExpr(ExplainExprArgs),
    /// Plan the costs and bounds of a composition from plans alone (no Setup)
    Estimate(EstimateArgs),
    /// Build a recipe on a small store and check present and absent keys
    ///
    /// The store is the bench's synthetic one (present keys are the 8-byte little-endian indices, values come
    /// from the recipe's seed). Exit 3 when a present key does not decode, an absent key does not give bottom,
    /// the pins of a paper-scale run drift, the delta target is missed, the measured query or answer bytes
    /// differ from the cost columns, or a recipe documented as refused (`expect_failure`) builds.
    ///
    /// The generator behind Setup and every Query is a fixed seed, so a run is reproducible; the report says so.
    /// A real client's query randomness must be fresh and secret.
    Run(RunArgs),
    /// Show how one key travels through a composition
    Trace(TraceArgs),
    /// Check or regenerate the generated documents
    Docs(DocsArgs),
}

/// The kinds of catalogue entries.
#[derive(ValueEnum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Index PIRs.
    Pirs,
    /// Leaf adapters.
    Adapters,
    /// Compilers.
    Compilers,
    /// Constructions.
    Constructions,
}

/// Maturity levels.
#[derive(ValueEnum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum MaturityArg {
    /// On the paper path.
    Reference,
    /// Runs, not paper-backed.
    Experimental,
    /// Insecure by design.
    InsecureTest,
}

/// `list`.
#[derive(Args, Debug)]
pub struct ListArgs {
    /// Only this kind of entry (default: all)
    pub kind: Option<Kind>,
    /// Only entries with all of these capabilities (comma separated, for example `windowed,sum-decode`)
    #[arg(long, value_delimiter = ',')]
    pub caps: Vec<String>,
    /// Only entries of this maturity
    #[arg(long, value_enum)]
    pub maturity: Option<MaturityArg>,
    /// Print JSON
    #[arg(long)]
    pub json: bool,
}

/// `show`.
#[derive(Args, Debug)]
pub struct ShowArgs {
    /// The catalogue id (for example `frodo`, `bff`, `interleave`, `linear`)
    pub id: String,
    /// Print JSON
    #[arg(long)]
    pub json: bool,
}

/// `zoo`.
#[derive(Args, Debug)]
pub struct ZooArgs {
    /// Only recipes with this tag (`paper`, `table2`, `table3`, ...)
    #[arg(long)]
    pub tag: Option<String>,
    /// Print JSON
    #[arg(long)]
    pub json: bool,
    /// Print the variant ids of the selected recipes, one per line, and nothing else (for scripts)
    #[arg(long, conflicts_with = "json")]
    pub variants: bool,
    /// With `--variants`: drop the variants whose BFF/SCF arity is another number (a variant without an arity
    /// axis stays)
    #[arg(long, requires = "variants", value_name = "D")]
    pub arity: Option<u32>,
}

/// The output formats of `matrix`.
#[derive(ValueEnum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum MatrixFormat {
    /// A Markdown table.
    Md,
    /// An aligned text table.
    Ascii,
    /// JSON.
    Json,
}

/// `matrix`.
#[derive(Args, Debug)]
pub struct MatrixArgs {
    /// Only this construction (`generic`, `partite`, `homomorphic`, `linear`)
    #[arg(long)]
    pub construction: Option<String>,
    /// Only this index PIR (`frodo`, `simple`)
    #[arg(long)]
    pub pir: Option<String>,
    /// The reference store size (the Binary fuse filter's window depends on it)
    #[arg(long, default_value = "1e6", value_parser = parse_count)]
    pub m: u64,
    /// The output format
    #[arg(long, value_enum, default_value = "ascii")]
    pub format: MatrixFormat,
}

/// `why-not`.
#[derive(Args, Debug)]
pub struct WhyNotArgs {
    /// The construction: `generic`, `partite`, `homomorphic` or `linear`
    pub construction: String,
    /// The index PIR: `frodo` or `simple`
    pub pir: String,
    /// The adapter expression, for example `bff{arity=3}`
    pub expr: String,
    /// The reference store size
    #[arg(long, default_value = "1e6", value_parser = parse_count)]
    pub m: u64,
    /// At most this many suggestions
    #[arg(long, default_value_t = 6)]
    pub limit: usize,
}

/// A composition named by a recipe variant, or by three words.
#[derive(Args, Debug)]
pub struct TargetArgs {
    /// A recipe variant (`lanepir-s@256`; a base id means its default variant), or a construction, a PIR and an
    /// adapter expression
    #[arg(required = true, num_args = 1..=3, value_names = ["VARIANT | CONSTRUCTION", "PIR", "EXPR"])]
    pub target: Vec<String>,
}

/// `explain-expr`.
#[derive(Args, Debug)]
pub struct ExplainExprArgs {
    /// The adapter expression
    pub expr: String,
    /// Resolve `auto` for this PIR (`frodo` or `simple`)
    #[arg(long, default_value = "simple")]
    pub pir: String,
    /// The reference store size
    #[arg(long, default_value = "1e6", value_parser = parse_count)]
    pub m: u64,
    /// Print JSON
    #[arg(long)]
    pub json: bool,
}

/// The output formats of `estimate`.
#[derive(ValueEnum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum EstimateFormat {
    /// Aligned text.
    Table,
    /// JSON.
    Json,
    /// One header line and one row.
    Csv,
}

/// `estimate`.
#[derive(Args, Debug)]
pub struct EstimateArgs {
    /// A recipe variant, or a construction, a PIR and an adapter expression
    #[arg(required = true, num_args = 1..=3, value_names = ["VARIANT | CONSTRUCTION", "PIR", "EXPR"])]
    pub target: Vec<String>,
    /// Override a value: `m`, `value_bytes`, `kappa`, `n` or `shape`
    #[arg(long = "set", value_name = "KEY=VALUE")]
    pub set: Vec<String>,
    /// Sweep a value (not available in v1: refused with exit 4, so it is hidden from the help)
    #[arg(long, value_name = "KEY=A,B,C", hide = true)]
    pub sweep: Option<String>,
    /// Divide by the ideal baseline (not available in v1; hidden)
    #[arg(long, hide = true)]
    pub relative: bool,
    /// Fit the exact rho by placement (not available in v1; hidden)
    #[arg(long, hide = true)]
    pub fit: bool,
    /// The output format
    #[arg(long, value_enum, default_value = "table")]
    pub format: EstimateFormat,
}

/// The most pairs `run` and `trace` build (`--m`): 2^27. The commands build the whole composition in memory.
pub const MAX_RUN_M: u64 = 1 << 27;

/// The most pairs `trace` builds when `--m` is not given: its output does not depend on the scale, and the
/// build runs the full Setup.
pub const TRACE_DEFAULT_M: u64 = 20_000;

/// The largest count either number form of [`parse_count`] accepts: 10^15.
const COUNT_MAX: u64 = 1_000_000_000_000_000;

/// The most present keys (and as many absent keys) `run` checks (`--keys`): 2^20.
pub const MAX_RUN_KEYS: u32 = 1 << 20;

/// `run`.
#[derive(Args, Debug)]
pub struct RunArgs {
    /// A recipe variant (`lanepir-s@256`; a base id means its default variant)
    pub variant: String,
    /// The number of pairs, at most 2^27 (default: the recipe's own scale, 10^6 for a paper recipe: minutes and
    /// gigabytes; pass a small `--m` for a quick check)
    #[arg(long, value_parser = parse_count)]
    pub m: Option<u64>,
    /// Present keys and absent keys to check, 1 to 2^20 (at most `--m` present keys are checked)
    #[arg(long, default_value_t = 16)]
    pub keys: u32,
    /// Run an INSECURE entry (`MockPir`)
    #[arg(long)]
    pub allow_insecure: bool,
    /// Write the result document (`keyword-pir/result/v1`) to this file (an existing file is replaced)
    #[arg(long, value_name = "FILE")]
    pub out: Option<std::path::PathBuf>,
}

/// The output formats of `trace`.
#[derive(ValueEnum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum TraceFormat {
    /// JSON.
    Json,
    /// Indented text.
    Ascii,
}

/// `trace`.
#[derive(Args, Debug)]
pub struct TraceArgs {
    /// A recipe variant
    pub variant: String,
    /// The key: text, `0x` and hex digits, or an explicit `text:...` / `hex:...` (a text key that starts with
    /// `0x` is written `text:0x...`)
    #[arg(long)]
    pub key: String,
    /// The number of pairs, at most 2^27 (default: the recipe's own scale, but at most 20 000: a trace needs no
    /// more, and a paper-scale build takes minutes)
    #[arg(long, value_parser = parse_count)]
    pub m: Option<u64>,
    /// Also add the server-side sizes: a `server_view = attached` marker on the construction and the adapter's
    /// cell or matrix count
    #[arg(long)]
    pub server: bool,
    /// Run an INSECURE entry (`MockPir`)
    #[arg(long)]
    pub allow_insecure: bool,
    /// The output format
    #[arg(long, value_enum, default_value = "ascii")]
    pub format: TraceFormat,
}

/// `docs`.
#[derive(Args, Debug)]
#[command(group = clap::ArgGroup::new("mode").required(true).args(["check", "write"]))]
pub struct DocsArgs {
    /// Fail if a generated document is stale or a recipe does not resolve
    #[arg(long)]
    pub check: bool,
    /// Regenerate the documents
    #[arg(long)]
    pub write: bool,
    /// The repository root, which holds `Cargo.toml` and `recipes/` (default: the current directory)
    #[arg(long, default_value = ".")]
    pub root: std::path::PathBuf,
}

/// A count such as `20000`, `1e6` or `1_000_000`.
///
/// # Errors
/// A message when the text is not a positive whole number.
pub fn parse_count(s: &str) -> Result<u64, String> {
    let t: String = s.chars().filter(|c| *c != '_').collect();
    if let Ok(v) = t.parse::<u64>() {
        return if (1..=COUNT_MAX).contains(&v) {
            Ok(v)
        } else {
            Err(format!("`{s}` is not between 1 and 10^15"))
        };
    }
    let x: f64 = t.parse().map_err(|_| format!("`{s}` is not a number"))?;
    if !((1.0..=1e15).contains(&x) && x.fract() == 0.0) {
        return Err(format!("`{s}` is not a whole number between 1 and 10^15"));
    }
    // A whole float in range: the cast is exact.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    Ok(x as u64)
}

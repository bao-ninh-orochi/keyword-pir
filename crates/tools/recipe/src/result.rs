//! Result schema: the JSON sidecar of `07` section 4.3 and the CSV columns of `09` section 5.
//!
//! - [`ResultSidecar`] is the serde struct of the `keyword-pir/result/v1` JSON
//!   document (this crate does not depend on `serde_json`; callers pick the format).
//! - [`columns`] and [`header`] define the append-only CSVs (`answer`, `setup`,
//!   `params`, `expansion`; D81 (2): `09` wins where `07` differs) and [`run_header`]
//!   the one-row-per-phase CSV of `07` section 4.3 with `pred_X` / `drift_X`
//!   cost columns. `schema/*.v1.toml` describe the same columns; a test checks
//!   they agree.
//! - [`csv_field`] and [`csv_unfield`] are the comma mapping of D81 (1): a CSV
//!   field never contains `,`, so a variant id or an adapter expression is
//!   written with `;` in place of `,`.

use crate::error::{RecipeError, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fmt;

/// The `schema` string of the JSON sidecar.
pub const RESULT_SCHEMA: &str = "keyword-pir/result/v1";

/// The `table` column: which paper table a row was produced for (D74).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Table {
    /// Table II.
    T2,
    /// Table III.
    T3,
    /// Setup times.
    Setup,
    /// The expansion figure.
    Exp,
    /// Dev or smoke scale.
    Dev,
}

impl Table {
    /// All values, in documentation order.
    pub const ALL: [Table; 5] = [Table::T2, Table::T3, Table::Setup, Table::Exp, Table::Dev];

    /// `t2`, `t3`, `setup`, `exp` or `dev`.
    pub fn as_str(self) -> &'static str {
        match self {
            Table::T2 => "t2",
            Table::T3 => "t3",
            Table::Setup => "setup",
            Table::Exp => "exp",
            Table::Dev => "dev",
        }
    }
}

impl std::str::FromStr for Table {
    type Err = String;

    fn from_str(s: &str) -> std::result::Result<Self, String> {
        Table::ALL
            .into_iter()
            .find(|t| t.as_str() == s)
            .ok_or_else(|| format!("table must be t2, t3, setup, exp or dev, not `{s}`"))
    }
}

impl fmt::Display for Table {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// What a result document records.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ResultKind {
    /// Answer timing.
    Answer,
    /// Setup phases.
    Setup,
    /// Analytic costs only.
    Costs,
    /// A CLI `run` (indicative, never a contract row).
    Run,
    /// Expansion study.
    Expansion,
}

/// A JSON scalar for free-form maps (`bounds`, `cost`, `resolved.pir`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Scalar {
    /// Boolean.
    Bool(bool),
    /// Integer.
    Int(i64),
    /// Float.
    Float(f64),
    /// String.
    Str(String),
}

/// `recipe` block.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RecipeRef {
    /// Base id.
    pub id: String,
    /// Variant id (with the comma; the CSV form uses `;`).
    pub variant: String,
    /// `sha256:<hex>` recipe hash.
    pub hash: String,
    /// The paper tables the row feeds, for example `II+III`.
    pub table: String,
}

/// `provenance` block.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Provenance {
    /// Run id.
    pub run_id: String,
    /// Framework version.
    pub framework_version: String,
    /// Git commit (12 hex, `-dirty` suffix).
    pub git_commit: String,
    /// Hash of the catalogue.
    pub catalogue_hash: String,
    /// Machine tag.
    pub machine: String,
    /// CPU model.
    pub cpu: String,
    /// `rustc` version.
    pub rustc: String,
    /// `RUSTFLAGS` (`none` for the contract).
    pub rustflags: String,
    /// Target features string.
    pub target_features: String,
    /// Operating system.
    pub os: String,
    /// UTC timestamp.
    pub utc: String,
}

/// `execution` block.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Execution {
    /// `typed` or `dyn`.
    pub path: String,
    /// `reference` or `fast`.
    pub profile: String,
    /// True only for rows that meet the measurement contract.
    pub contract: bool,
    /// Why the row is not a contract row.
    pub non_contract_reason: Option<String>,
    /// Threads used.
    pub threads: u32,
    /// `none` or the SIMD level.
    pub simd: String,
    /// True for MockPir rows.
    pub insecure: bool,
}

/// `resolved.store`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StoreRef {
    /// Number of pairs.
    pub m: u64,
    /// Value size in bytes.
    pub value_bytes: u32,
}

/// `resolved` block.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ResolvedInfo {
    /// Construction id.
    pub construction: String,
    /// PIR parameters.
    pub pir: BTreeMap<String, Scalar>,
    /// Canonical adapter expression.
    pub adapter: String,
    /// Store scale.
    pub store: StoreRef,
    /// Master seed text.
    pub seed: String,
    /// The correctness target, `null` for none.
    pub delta_target: Option<i32>,
}

/// `shape` block.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ShapeInfo {
    /// Cells of the data structure.
    pub n_cells: Option<u64>,
    /// Expansion `e = N / m`.
    pub expansion: Option<f64>,
    /// Matrix rows.
    pub rho: Option<u64>,
    /// Lanes.
    pub lanes: Option<u64>,
    /// Matrix columns.
    pub omega: Option<u64>,
    /// Record width in `Z_p` elements.
    pub w: Option<u64>,
    /// `kappa`.
    pub kappa: Option<u32>,
}

/// One planned-versus-built comparison.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DriftEntry {
    /// Cost column name.
    pub column: String,
    /// Planned value.
    pub planned: f64,
    /// Built value.
    pub built: f64,
    /// `(built - planned) / planned`.
    pub drift: f64,
}

/// `cost` block.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CostInfo {
    /// Analytic plan.
    pub planned: BTreeMap<String, Scalar>,
    /// Values read off the built scheme.
    pub built: BTreeMap<String, Scalar>,
    /// Differences.
    pub drift: Vec<DriftEntry>,
}

/// `timing` block.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Timing {
    /// `answer`, `setup`, ...
    pub phase: String,
    /// Samples taken.
    pub samples: u32,
    /// Warm-up seconds.
    pub warmup_s: f64,
    /// Measurement seconds.
    pub measurement_s: f64,
    /// Mean in ns.
    pub mean_ns: f64,
    /// Minimum in ns.
    pub min_ns: f64,
    /// Maximum in ns.
    pub max_ns: f64,
    /// Standard deviation in ns.
    pub stddev_ns: f64,
}

/// `checks` block.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ChecksInfo {
    /// Present keys that decoded.
    pub present_ok: u32,
    /// Absent keys that gave bottom.
    pub absent_bot: u32,
    /// `ok`, `written`, `unpinned`, `n/a` or `drift`.
    pub pins: String,
}

/// The JSON sidecar of one result (`07` section 4.3).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ResultSidecar {
    /// Always [`RESULT_SCHEMA`].
    pub schema: String,
    /// What the document records.
    pub kind: ResultKind,
    /// The recipe.
    pub recipe: RecipeRef,
    /// Provenance.
    pub provenance: Provenance,
    /// Execution.
    pub execution: Execution,
    /// Resolved parameters.
    pub resolved: ResolvedInfo,
    /// Built shape.
    pub shape: ShapeInfo,
    /// Bounds, by name.
    pub bounds: BTreeMap<String, Scalar>,
    /// Costs.
    pub cost: CostInfo,
    /// Timing (absent for analytic documents).
    pub timing: Option<Timing>,
    /// Correctness checks.
    pub checks: ChecksInfo,
}

// ---------------------------------------------------------------------------
// CSV columns
// ---------------------------------------------------------------------------

/// The type of a CSV column.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColType {
    /// Text without `,` (D81 (1)).
    Str,
    /// Integer.
    Int,
    /// Float.
    Float,
    /// `0` or `1`.
    Flag,
}

impl ColType {
    /// `str`, `int`, `float` or `flag` (the spelling in `schema/*.toml`).
    pub fn as_str(self) -> &'static str {
        match self {
            ColType::Str => "str",
            ColType::Int => "int",
            ColType::Float => "float",
            ColType::Flag => "flag",
        }
    }
}

/// One CSV column.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Column {
    /// Header name.
    pub name: &'static str,
    /// Group (`provenance`, `configuration`, `measurement`, `agg`, `cost`, `digests`, ...).
    pub group: &'static str,
    /// Value type.
    pub ty: ColType,
    /// One-line description.
    pub doc: &'static str,
}

/// The four append-only CSVs of the bench.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bench {
    /// `answer.csv`.
    Answer,
    /// `setup.csv`.
    Setup,
    /// `params.csv`.
    Params,
    /// `expansion.csv`.
    Expansion,
}

impl Bench {
    /// All four, in schema-file order.
    pub const ALL: [Bench; 4] = [Bench::Answer, Bench::Setup, Bench::Params, Bench::Expansion];

    /// `answer`, `setup`, `params` or `expansion` (also the value of the `bench` column).
    pub fn as_str(self) -> &'static str {
        match self {
            Bench::Answer => "answer",
            Bench::Setup => "setup",
            Bench::Params => "params",
            Bench::Expansion => "expansion",
        }
    }

    /// The value of the `schema` column, for example `keyword-pir/answer/v1`.
    pub fn schema_id(self) -> String {
        format!("keyword-pir/{}/v1", self.as_str())
    }

    /// The file name under `schema/`, for example `answer.v1.toml`.
    pub fn schema_file(self) -> String {
        format!("{}.v1.toml", self.as_str())
    }
}

use ColType::{Flag, Float, Int, Str};

type Def = (&'static str, ColType, &'static str);

const PROVENANCE: &[Def] = &[
    ("bench", Str, "answer, setup, params or expansion"),
    ("recipe", Str, "base recipe id"),
    ("variant", Str, "variant id with ',' written ';' (D81 (1))"),
    ("config", Str, "first 12 hex digits of the recipe hash"),
    ("schema", Str, "keyword-pir/<bench>/v1"),
    ("table", Str, "t2, t3, setup, exp or dev"),
    ("run_id", Str, "run id"),
    (
        "git_commit",
        Str,
        "12 hex digits, -dirty suffix when the tree is dirty",
    ),
    ("machine", Str, "machine tag"),
    ("rustc", Str, "rustc version"),
    ("rustflags", Str, "RUSTFLAGS, none for the contract"),
    (
        "target_features",
        Str,
        "target features, none for the contract",
    ),
    ("setup_mode", Str, "reference, parallel or none"),
    ("profile", Str, "reference or fast"),
    ("path", Str, "typed or dyn"),
    ("insecure", Flag, "1 for MockPir rows"),
];

const CONFIGURATION: &[Def] = &[
    (
        "construction",
        Str,
        "generic, partite, homomorphic or linear",
    ),
    ("pir", Str, "frodo, simple or mock"),
    (
        "adapter",
        Str,
        "canonical adapter expression with ',' written ';'",
    ),
    ("shape", Str, "matrix shape policy"),
    ("value_bytes", Int, "value size in bytes"),
    ("m", Int, "number of key-value pairs"),
    ("d", Int, "arity of the BFF or SCF, blank otherwise"),
    ("f", Int, "fingerprint bits"),
    ("kappa", Int, "bits per cell, p = 2^kappa"),
    ("w", Int, "record width in Z_p elements"),
    ("n", Int, "LWE dimension"),
    ("rho", Int, "matrix rows"),
    ("omega", Int, "matrix columns"),
    ("lanes", Int, "lanes L"),
    ("beta", Int, "Ribbon band width"),
    ("eta", Int, "any-lane window"),
    ("l0", Int, "initial lane count L0"),
    ("cells_total", Int, "cells N of the data structure"),
    ("dev", Flag, "1 for dev-scale rows"),
    (
        "contract",
        Flag,
        "1 only for rows meeting the measurement contract",
    ),
    (
        "non_contract",
        Str,
        "reasons joined by ';', empty when contract = 1",
    ),
    ("seed", Str, "master seed text"),
];

const MEASUREMENT: &[Def] = &[
    ("pool", Int, "pool of queries"),
    (
        "selfcheck_present",
        Int,
        "present keys checked before timing",
    ),
    ("selfcheck_absent", Int, "absent keys checked before timing"),
    ("sample_size", Int, "samples"),
    ("warmup_s", Float, "warm-up seconds"),
    ("measurement_s", Float, "measurement seconds"),
    ("samples_total", Int, "samples taken"),
    ("answer_mean_ns", Float, "mean of Answer in ns"),
    ("answer_min_ns", Float, "minimum in ns"),
    ("answer_max_ns", Float, "maximum in ns"),
    ("answer_stddev_ns", Float, "standard deviation in ns"),
    ("answer_median_ns", Float, "median in ns"),
    (
        "answer_meas_mean_ns",
        Float,
        "mean of the measurement phase in ns",
    ),
    (
        "answer_meas_stddev_ns",
        Float,
        "standard deviation of the measurement phase in ns",
    ),
];

const AGG: &[Def] = &[
    (
        "agg_mean_ns",
        Float,
        "mean of the aggregation alone (homomorphic only), blank otherwise",
    ),
    ("agg_min_ns", Float, "minimum of the aggregation"),
    ("agg_max_ns", Float, "maximum of the aggregation"),
    (
        "agg_stddev_ns",
        Float,
        "standard deviation of the aggregation",
    ),
    ("agg_samples", Int, "samples of the aggregation"),
];

const COST: &[Def] = &[
    ("num_queries", Int, "index queries per keyword query"),
    ("num_answers", Int, "answers per keyword query"),
    ("query_bytes", Int, "query payload bytes"),
    ("answer_bytes", Int, "answer payload bytes"),
    ("hint_bytes", Int, "hint payload bytes"),
    ("public_bytes", Int, "public parameter payload bytes"),
    ("map_bytes", Int, "client map payload bytes"),
    ("answer_runs", Int, "number of times Answer runs"),
    (
        "cells_per_run",
        Int,
        "cells of the database of one Answer run",
    ),
    ("cells_touched", Int, "cells processed by all Answer runs"),
    ("work_factor", Float, "cells_touched / cells_total"),
    ("expansion", Float, "expansion e = N / m"),
    ("log2_delta_pi", Float, "log2 of the adapter failure bound"),
    ("delta_form", Str, "lanepir_bounds_rs or subgaussian (D69)"),
    ("log2_delta_r", Float, "log2 of the reduction failure bound"),
    ("log2_xi_r", Float, "log2 of the false-positive bound"),
    (
        "delta_target",
        Float,
        "log2 target of the recipe, blank for none",
    ),
    (
        "basis",
        Str,
        "pinned, fit or analytic: how rho and lanes were obtained",
    ),
];

const DIGESTS: &[Def] = &[
    ("db_digest", Str, "digest of the processed database"),
    ("hint_digest", Str, "digest of the hint"),
];

const SETUP_EXTRA: &[Def] = &[
    ("trial", Int, "trial number, from 1"),
    ("trials", Int, "trials planned"),
    ("fit_s", Float, "seconds in the fit phase"),
    ("place_s", Float, "seconds in the place phase"),
    ("solve_s", Float, "seconds in the solve phase"),
    ("peel_s", Float, "seconds in the peel phase"),
    ("hint_s", Float, "seconds in the hint phase"),
    ("encode_s", Float, "fit + place + solve + peel"),
    ("total_s", Float, "wall clock of the whole Setup call"),
    ("db_digest", Str, "digest of the processed database"),
    ("hint_digest", Str, "digest of the hint"),
    ("attempts", Int, "placement attempts"),
    ("selfcheck", Str, "last, every or none"),
];

const PARAMS_EXTRA: &[Def] = &[
    ("p", Int, "modulus p = 2^kappa"),
    ("sigma", Float, "noise standard deviation"),
    (
        "log2_fp_present",
        Float,
        "log2 fingerprint term for present keys",
    ),
    (
        "log2_fp_absent",
        Float,
        "log2 fingerprint term for absent keys",
    ),
    ("log2_delta_col", Float, "log2 column failure bound"),
    ("pin_rho", Int, "pinned rho, blank if unpinned"),
    ("pin_lanes", Int, "pinned lanes, blank if unpinned"),
    ("pin_status", Str, "ok, written, unpinned or drift"),
];

const EXPANSION_EXTRA: &[Def] = &[
    ("policy", Str, "any-lane, hash-lane or single"),
    ("m", Int, "number of keys"),
    ("beta", Int, "Ribbon band width"),
    ("eta", Int, "any-lane window"),
    ("lanes_requested", Int, "lanes asked for"),
    ("lanes_used", Int, "lanes opened"),
    ("seed", Int, "placement seed"),
    ("rho", Int, "smallest rho that places every key"),
    ("expansion", Float, "L_used * rho / m"),
    ("search_evals", Int, "placements evaluated by the search"),
    ("search_repairs", Int, "repair rounds"),
    ("search_stable", Flag, "1 if the search ended stable"),
    ("steps_per_key", Float, "mean lanes tested per key"),
    ("last_lane_fill", Float, "fill of the last lane"),
    ("max_lane_load", Float, "largest lane load"),
    ("min_lane_load", Float, "smallest lane load"),
    ("wall_s", Float, "wall-clock seconds"),
    ("jobs", Int, "parallel processes"),
];

fn push(out: &mut Vec<Column>, group: &'static str, defs: &[Def]) {
    out.extend(defs.iter().map(|&(name, ty, doc)| Column {
        name,
        group,
        ty,
        doc,
    }));
}

/// The columns of one bench CSV, in header order.
///
/// - `answer`: provenance (16), configuration (22), measurement (14), `agg_*` (5),
///   cost (18), digests (2): 77 columns.
/// - `setup`: provenance, configuration, then the setup phases (13).
/// - `params`: provenance, configuration, cost (18), then 8 parameter columns.
/// - `expansion`: provenance, then 18 placement columns.
pub fn columns(b: Bench) -> Vec<Column> {
    let mut out = Vec::new();
    push(&mut out, "provenance", PROVENANCE);
    match b {
        Bench::Answer => {
            push(&mut out, "configuration", CONFIGURATION);
            push(&mut out, "measurement", MEASUREMENT);
            push(&mut out, "agg", AGG);
            push(&mut out, "cost", COST);
            push(&mut out, "digests", DIGESTS);
        }
        Bench::Setup => {
            push(&mut out, "configuration", CONFIGURATION);
            push(&mut out, "setup", SETUP_EXTRA);
        }
        Bench::Params => {
            push(&mut out, "configuration", CONFIGURATION);
            push(&mut out, "cost", COST);
            push(&mut out, "params", PARAMS_EXTRA);
        }
        Bench::Expansion => push(&mut out, "expansion", EXPANSION_EXTRA),
    }
    out
}

/// The header line of a bench CSV (names joined by `,`, no newline).
pub fn header(b: Bench) -> String {
    columns(b)
        .iter()
        .map(|c| c.name)
        .collect::<Vec<_>>()
        .join(",")
}

/// The nine provenance columns that the existing benches already carry.
const RUN_PROVENANCE: [&str; 9] = [
    "bench",
    "config",
    "run_id",
    "git_commit",
    "machine",
    "rustc",
    "rustflags",
    "target_features",
    "setup_mode",
];

/// The cost columns that have a numeric value, hence a `pred_X` and a `drift_X`.
pub fn numeric_cost_columns() -> Vec<&'static str> {
    COST.iter().filter(|c| c.1 != Str).map(|c| c.0).collect()
}

/// The header of the CLI `run` CSV (`07` section 4.3): `schema_version`, the nine
/// existing provenance columns plus `framework_version` and `catalogue_hash`,
/// `recipe`, `variant`, `table`, `path`, `profile`, `contract`, `insecure`,
/// `non_contract_reason`, then for each numeric cost column `X`: `X`, `pred_X`, `drift_X`.
pub fn run_header() -> String {
    let mut cols: Vec<String> = vec!["schema_version".into()];
    cols.extend(RUN_PROVENANCE.iter().map(ToString::to_string));
    cols.extend(["framework_version", "catalogue_hash"].map(String::from));
    cols.extend(
        [
            "recipe",
            "variant",
            "table",
            "path",
            "profile",
            "contract",
            "insecure",
            "non_contract_reason",
        ]
        .map(String::from),
    );
    for x in numeric_cost_columns() {
        cols.push(x.to_string());
        cols.push(format!("pred_{x}"));
        cols.push(format!("drift_{x}"));
    }
    cols.join(",")
}

// ---------------------------------------------------------------------------
// Comma mapping (D81 (1))
// ---------------------------------------------------------------------------

/// Make `s` a legal CSV field: `,` becomes `;`. No quoting exists, so a newline
/// or carriage return is an error.
///
/// # Errors
/// [`RecipeError::Csv`] for `\n` or `\r`.
pub fn csv_field(s: &str) -> Result<String> {
    if s.contains(['\n', '\r']) {
        return Err(RecipeError::Csv(
            "a CSV field cannot contain a newline".into(),
        ));
    }
    Ok(s.replace(',', ";"))
}

/// Inverse of [`csv_field`] for variant ids and adapter expressions, which contain
/// no `;` of their own: every `;` becomes `,`. Do not use it on `non_contract`,
/// whose `;` separates reasons.
pub fn csv_unfield(s: &str) -> String {
    s.replace(';', ",")
}

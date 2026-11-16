//! The recipe schema `keyword-pir/recipe/v1` (D36, D65, D69, D74).
//!
//! [`Recipe::parse`] reads a recipe file, [`Recipe::variants`] lists its variant ids
//! (`<base>@<value_bytes>[,d<arity>]`), and [`Recipe::resolve`] turns one variant into
//! a [`ResolvedRecipe`]: `${..}` substituted, overrides applied, `auto` resolved,
//! the adapter expression in canonical form, and a `recipe_hash`.
//!
//! Sweeps (`kind = "sweep"`) carry a `[sweep]` table whose `driver` is one of
//! `expand`, `setup`, `appb`, `plan`; each driver has its own strict field set.

use crate::error::{RecipeError, Result, ValueError};
use crate::expr::{AdapterExpr, Flavor};
use crate::pins::{self, PinTable};
use keyword_pir_core::Seed;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fmt;
use std::str::FromStr;

/// The only schema string of recipe files.
pub const SCHEMA: &str = "keyword-pir/recipe/v1";

/// The store size of the paper (pins and `n_cells` pins apply only here).
pub const PAPER_SCALE_M: u64 = 1_000_000;

/// The range of `pir.kappa`, the bits per matrix element (D50). `catalogue/tests/ranges.rs` checks that the
/// registry states the same range.
pub const PIR_KAPPA_RANGE: (u32, u32) = (1, 16);

/// The largest `pir.n`, the LWE dimension (the smallest is 1; `"auto"` is the scheme default): the limit of the LWE
/// crate (`MAX_LWE_DIM`, which `LwePir` enforces). The registry takes the same bound, so a recipe that parses also
/// builds on the erased path.
pub const PIR_N_MAX: u32 = 8192;

fn schema_err(base: &str, msg: impl fmt::Display) -> RecipeError {
    RecipeError::Schema(format!("{base}: {msg}"))
}

// ---------------------------------------------------------------------------
// Variant ids
// ---------------------------------------------------------------------------

/// A variant id: `<base>@<value_bytes>[,d<arity>]`; a sweep has only the base.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct VariantId {
    /// Base id (kebab-case).
    pub base: String,
    /// Value size in bytes (`None` for sweeps).
    pub value_bytes: Option<u32>,
    /// BFF/SCF arity (`None` unless the recipe declares the `arity` axis).
    pub arity: Option<u32>,
}

/// A kebab-case base id: lowercase letters and digits joined by single dashes.
#[must_use]
pub fn valid_base_id(s: &str) -> bool {
    !s.is_empty()
        && s.split('-').all(|p| {
            !p.is_empty()
                && p.bytes()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        })
}

impl VariantId {
    /// The pin key `<value_bytes>[,d<arity>]` (`None` for a sweep).
    #[must_use]
    pub fn pin_key(&self) -> Option<String> {
        let vb = self.value_bytes?;
        Some(match self.arity {
            Some(a) => format!("{vb},d{a}"),
            None => vb.to_string(),
        })
    }

    /// The id as written inside a CSV field: `,` becomes `;` (D81 (1)).
    #[must_use]
    pub fn to_csv(&self) -> String {
        crate::result::csv_escape(&self.to_string())
    }

    /// Inverse of [`to_csv`](Self::to_csv).
    ///
    /// # Errors
    /// [`RecipeError::Variant`] when the text is not a variant id.
    pub fn from_csv(s: &str) -> Result<Self> {
        s.replace(';', ",").parse()
    }
}

impl fmt::Display for VariantId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.base)?;
        if let Some(k) = self.pin_key() {
            write!(f, "@{k}")?;
        }
        Ok(())
    }
}

impl FromStr for VariantId {
    type Err = RecipeError;

    fn from_str(s: &str) -> Result<Self> {
        let bad =
            || RecipeError::Variant(format!("`{s}` is not <base>[@<value_bytes>[,d<arity>]]"));
        let (base, rest) = match s.split_once('@') {
            Some((b, r)) => (b, Some(r)),
            None => (s, None),
        };
        if !valid_base_id(base) {
            return Err(bad());
        }
        let (value_bytes, arity) = match rest {
            None => (None, None),
            Some(r) => {
                if !pins::valid_pin_key(r) {
                    return Err(bad());
                }
                let (vb, ar) = match r.split_once(',') {
                    Some((a, b)) => (a, Some(b)),
                    None => (r, None),
                };
                let vb: u32 = vb.parse().map_err(|_| bad())?;
                let ar = match ar {
                    Some(a) => Some(a[1..].parse::<u32>().map_err(|_| bad())?),
                    None => None,
                };
                (Some(vb), ar)
            }
        };
        Ok(VariantId {
            base: base.to_string(),
            value_bytes,
            arity,
        })
    }
}

// ---------------------------------------------------------------------------
// Small enums of the schema
// ---------------------------------------------------------------------------

/// The four constructions (D65; never `gen`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Construction {
    /// `Sigma_gen`.
    Generic,
    /// `Sigma_part`.
    Partite,
    /// `Sigma_hom`.
    Homomorphic,
    /// `Sigma_lane`.
    Linear,
}

impl Construction {
    /// The id used in recipes and arm keys.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Construction::Generic => "generic",
            Construction::Partite => "partite",
            Construction::Homomorphic => "homomorphic",
            Construction::Linear => "linear",
        }
    }
}

impl Construction {
    /// The construction in the framework's terms: the one table of the four ids.
    #[must_use]
    pub fn kind(self) -> keyword_pir_core::ConstructionKind {
        use keyword_pir_core::ConstructionKind as K;
        match self {
            Construction::Generic => K::Generic,
            Construction::Partite => K::Partite,
            Construction::Homomorphic => K::Homomorphic,
            Construction::Linear => K::Linear,
        }
    }

    /// The recipe's name of a framework construction (`None` for a kind that no recipe can name).
    #[must_use]
    pub fn from_kind(k: keyword_pir_core::ConstructionKind) -> Option<Construction> {
        use keyword_pir_core::ConstructionKind as K;
        match k {
            K::Generic => Some(Construction::Generic),
            K::Partite => Some(Construction::Partite),
            K::Homomorphic => Some(Construction::Homomorphic),
            K::Linear => Some(Construction::Linear),
            _ => None,
        }
    }
}

impl FromStr for Construction {
    type Err = ValueError;

    fn from_str(s: &str) -> std::result::Result<Self, ValueError> {
        match s {
            "generic" => Ok(Construction::Generic),
            "partite" => Ok(Construction::Partite),
            "homomorphic" => Ok(Construction::Homomorphic),
            "linear" => Ok(Construction::Linear),
            _ => Err(ValueError::Construction { found: s.into() }),
        }
    }
}

/// The index-PIR catalogue id of a recipe.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PirKind {
    /// `FrodoPIR` (tall matrix).
    Frodo,
    /// `SimplePIR` (square matrix).
    Simple,
    /// `MockPir` (insecure; only the `mock` recipes).
    Mock,
}

impl PirKind {
    /// The catalogue id.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            PirKind::Frodo => "frodo",
            PirKind::Simple => "simple",
            PirKind::Mock => "mock",
        }
    }

    /// What `auto` means for this PIR.
    #[must_use]
    pub fn flavor(self) -> Flavor {
        match self {
            PirKind::Frodo => Flavor::Frodo,
            PirKind::Simple | PirKind::Mock => Flavor::Simple,
        }
    }

    /// The scheme default LWE dimension that `n = "auto"` resolves to (none for mock).
    #[must_use]
    pub fn default_n(self) -> Option<u32> {
        match self {
            PirKind::Frodo => Some(1566),
            PirKind::Simple => Some(1275),
            PirKind::Mock => None,
        }
    }
}

/// The matrix shape policy of the PIR (`pir.shape`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShapePolicy {
    /// The flavor's default (frodo one per row, simple square).
    Auto,
    /// One record per matrix row.
    OnePerRow,
    /// A square matrix.
    Square,
    /// `lanes(L)`: exactly `L` lanes.
    Lanes(u32),
}

impl fmt::Display for ShapePolicy {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ShapePolicy::Auto => f.write_str("auto"),
            ShapePolicy::OnePerRow => f.write_str("one_per_row"),
            ShapePolicy::Square => f.write_str("square"),
            ShapePolicy::Lanes(l) => write!(f, "lanes({l})"),
        }
    }
}

impl FromStr for ShapePolicy {
    type Err = ValueError;

    fn from_str(s: &str) -> std::result::Result<Self, ValueError> {
        match s {
            "auto" => Ok(ShapePolicy::Auto),
            "one_per_row" => Ok(ShapePolicy::OnePerRow),
            "square" => Ok(ShapePolicy::Square),
            _ => s
                .strip_prefix("lanes(")
                .and_then(|r| r.strip_suffix(')'))
                .and_then(|n| n.parse::<u32>().ok())
                .filter(|n| *n > 0)
                .map(ShapePolicy::Lanes)
                .ok_or_else(|| ValueError::Shape { found: s.into() }),
        }
    }
}

/// Where the keys and values come from. Only the synthetic store exists: a recipe that names a key-value file
/// is rejected when it is parsed, so no row can carry a recipe hash that claims data it did not measure.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Workload {
    /// Deterministic synthetic store (`keyword_pir_zoo::SyntheticKv`, keyed by the recipe seed).
    Synthetic,
}

/// The execution profile.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Profile {
    /// Single-threaded, no explicit SIMD.
    Reference,
    /// Threads only (D43); reported separately.
    Fast,
}

/// The refusal of `profile = "fast"`: no path maps a recipe's profile onto the LWE kernel, so such a recipe would run
/// the reference kernel and be labelled `fast` (D123). The zoo and the catalogue both refuse with this text.
pub const FAST_PROFILE_REFUSAL: &str = "profile fast (no path from a recipe to the fast kernel)";

impl Profile {
    /// `reference` or `fast`.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Profile::Reference => "reference",
            Profile::Fast => "fast",
        }
    }
}

/// The correctness target (D69).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeltaTarget {
    /// No gate: the bound is reported only.
    None,
    /// `2^log2` as the largest accepted failure probability.
    Log2(i32),
}

/// A recipe hash: `sha256:<hex>` of the canonical resolved form (D83).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct RecipeHash(String);

impl RecipeHash {
    /// `sha256:<64 hex>`.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The first 12 hex digits (the `config` column of the CSV).
    #[must_use]
    pub fn short(&self) -> &str {
        let h = self.0.strip_prefix("sha256:").unwrap_or(&self.0);
        &h[..12.min(h.len())]
    }
}

impl fmt::Display for RecipeHash {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

fn sha256_hex(text: &str) -> String {
    let d = Sha256::digest(text.as_bytes());
    let mut s = String::with_capacity(64);
    for b in &d {
        s.push_str(&format!("{b:02x}"));
    }
    s
}

// ---------------------------------------------------------------------------
// Sweeps
// ---------------------------------------------------------------------------

/// The `[sweep]` table of a sweep recipe, one strict struct per driver.
#[derive(Clone, Debug, PartialEq)]
pub enum Sweep {
    /// `driver = "expand"`: placement-only expansion study (Fig. expansion).
    Expand(ExpandSweep),
    /// `driver = "setup"`: Setup phase times of other recipes.
    Setup(SetupSweep),
    /// `driver = "appb"`: the App. B count of row-major servable keys.
    Appb(AppbSweep),
    /// `driver = "plan"`: Table I columns from `plan` only.
    Plan(PlanSweep),
}

/// Fields of `driver = "expand"`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExpandSweep {
    /// Lane counts `L`.
    pub lanes: Vec<u32>,
    /// Placement policies (`anylane`, `hashlane`, `single`).
    pub policies: Vec<String>,
    /// The any-lane window eta.
    pub eta: u32,
    /// Lane counts at which `single` runs (D70: only `[1]`).
    pub single_lanes: Vec<u32>,
    /// Seeds, one placement per seed.
    pub seeds: Vec<u64>,
    /// Name of the derived figure file.
    pub output: String,
    /// Columns of the derived figure file.
    pub columns: Vec<String>,
    /// Gate band of D70: a new `e_mean` passes inside `[old e_min - band, old e_max + band]`.
    pub gate_band: f64,
    /// Parallel processes.
    pub jobs: u32,
}

/// Fields of `driver = "setup"`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SetupSweep {
    /// Base ids of the recipes whose Setup is timed.
    pub recipes: Vec<String>,
    /// Value sizes (variants `<recipe>@<value_bytes>`).
    pub value_bytes: Vec<u32>,
    /// Wall-clock trials per variant.
    pub trials: u32,
    /// `reference`, `parallel` or `none`.
    pub setup_mode: String,
    /// Recorded phase names.
    pub phases: Vec<String>,
    /// Derived columns (`encode_s`, `total_s`, `PLACE-SHARE`).
    pub derived: Vec<String>,
    /// Whether the db and hint digests must agree across trials (DET).
    pub check_digests_equal: bool,
}

/// Fields of `driver = "appb"`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AppbSweep {
    /// Lane counts (the paper uses `[69]`).
    pub lanes: Vec<u32>,
    /// Seeds.
    pub seeds: Vec<u64>,
    /// Layout of the BFF array (`row-major`).
    pub layout: String,
    /// What is counted (`probes_share_a_lane`).
    pub count: String,
}

/// Fields of `driver = "plan"`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlanSweep {
    /// Value sizes.
    pub value_bytes: Vec<u32>,
    /// Base ids of the rows.
    pub rows: Vec<String>,
    /// Plan columns reported.
    pub columns: Vec<String>,
}

impl Sweep {
    /// The driver name.
    #[must_use]
    pub fn driver(&self) -> &'static str {
        match self {
            Sweep::Expand(_) => "expand",
            Sweep::Setup(_) => "setup",
            Sweep::Appb(_) => "appb",
            Sweep::Plan(_) => "plan",
        }
    }

    fn from_table(base: &str, t: &toml::Table) -> Result<Self> {
        let mut t = t.clone();
        let Some(toml::Value::String(driver)) = t.remove("driver") else {
            return Err(schema_err(
                base,
                "[sweep] needs driver = \"expand|setup|appb|plan\"",
            ));
        };
        let v = toml::Value::Table(t);
        let e = |e: toml::de::Error| schema_err(base, format!("[sweep] ({driver}): {e}"));
        let positive = |what: &str, x: u32| {
            if x == 0 {
                Err(schema_err(
                    base,
                    format!("[sweep] ({driver}): {what} must be positive"),
                ))
            } else {
                Ok(())
            }
        };
        let sweep = match driver.as_str() {
            "expand" => {
                let s: ExpandSweep = v.try_into().map_err(e)?;
                positive("jobs", s.jobs)?;
                Sweep::Expand(s)
            }
            "setup" => {
                let s: SetupSweep = v.try_into().map_err(e)?;
                positive("trials", s.trials)?;
                if s.value_bytes.contains(&0) {
                    return Err(schema_err(
                        base,
                        format!("[sweep] ({driver}): value_bytes must be positive"),
                    ));
                }
                Sweep::Setup(s)
            }
            "appb" => Sweep::Appb(v.try_into().map_err(e)?),
            "plan" => {
                let s: PlanSweep = v.try_into().map_err(e)?;
                if s.value_bytes.contains(&0) {
                    return Err(schema_err(
                        base,
                        format!("[sweep] ({driver}): value_bytes must be positive"),
                    ));
                }
                Sweep::Plan(s)
            }
            other => {
                return Err(schema_err(
                    base,
                    format!("[sweep] driver must be expand, setup, appb or plan, not `{other}`"),
                ));
            }
        };
        sweep
            .body()
            .map_err(|e| schema_err(base, format!("[sweep] ({driver}): cannot serialize: {e}")))?;
        Ok(sweep)
    }

    fn body(&self) -> std::result::Result<String, toml::ser::Error> {
        match self {
            Sweep::Expand(s) => toml::to_string(s),
            Sweep::Setup(s) => toml::to_string(s),
            Sweep::Appb(s) => toml::to_string(s),
            Sweep::Plan(s) => toml::to_string(s),
        }
    }

    fn canonical(&self) -> String {
        // `from_table` serialized the body once, so the error arm is unreachable for a parsed sweep; a distinct
        // text (not an empty body) keeps a failure from hashing like a different sweep.
        let body = self
            .body()
            .unwrap_or_else(|e| format!("unserializable = {e:?}\n"));
        format!("sweep.driver = \"{}\"\n{}", self.driver(), body)
    }
}

// ---------------------------------------------------------------------------
// Raw (serde) layer
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawFile {
    schema: String,
    recipe: RawMeta,
    pir: Option<RawPir>,
    adapter: Option<RawAdapter>,
    store: RawStore,
    sweep: Option<toml::Table>,
    seeds: RawSeeds,
    profile: Option<RawProfile>,
    checks: RawChecks,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawMeta {
    id: String,
    title: String,
    construction: Option<String>,
    kind: Option<String>,
    tables: Vec<String>,
    paper: String,
    tags: Vec<String>,
    expect_failure: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawPir {
    id: String,
    kappa: u32,
    /// A number or `"auto"`; read by hand so a wrong type names the field.
    n: Option<toml::Value>,
    shape: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawAdapter {
    expr: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawStore {
    m: u64,
    /// `"synthetic"`, or the refused `{ file = ".." }` table; read by hand so unknown keys are rejected.
    workload: toml::Value,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawSeeds {
    master: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawProfile {
    name: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawChecks {
    present: Option<u32>,
    absent: Option<u32>,
    /// A negative integer or `"none"`; read by hand so a wrong type names the field.
    delta_target: toml::Value,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawVariants {
    value_bytes: Vec<u32>,
    arity: Option<Vec<u32>>,
    #[serde(default)]
    exclude: Vec<toml::Table>,
    #[serde(default, rename = "override")]
    overrides: Vec<RawOverride>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawOverride {
    when: toml::Table,
    set: toml::Table,
}

// ---------------------------------------------------------------------------
// Recipe (all variants) and ResolvedRecipe (one variant)
// ---------------------------------------------------------------------------

/// A parsed recipe file: its base table, its variant axes and its pins.
#[derive(Clone, Debug)]
pub struct Recipe {
    base_id: String,
    base: toml::Table,
    axes: Option<Axes>,
    overrides: Vec<Override>,
    pins: BTreeMap<String, PinTable>,
    variants: Vec<VariantId>,
}

#[derive(Clone, Debug)]
struct Axes {
    value_bytes: Vec<u32>,
    arity: Option<Vec<u32>>,
}

#[derive(Clone, Debug)]
struct Override {
    when: BTreeMap<String, i64>,
    set: toml::Table,
}

fn int_map(base: &str, what: &str, t: &toml::Table, axes: &Axes) -> Result<BTreeMap<String, i64>> {
    let mut m = BTreeMap::new();
    if t.is_empty() {
        return Err(schema_err(
            base,
            format!("{what}: an empty table would match every variant; name an axis"),
        ));
    }
    for (k, v) in t {
        let toml::Value::Integer(i) = v else {
            return Err(schema_err(
                base,
                format!("{what}: `{k}` must be an integer"),
            ));
        };
        let ok = match k.as_str() {
            "value_bytes" => axes.value_bytes.iter().any(|x| i64::from(*x) == *i),
            "arity" => match &axes.arity {
                Some(a) => a.iter().any(|x| i64::from(*x) == *i),
                None => {
                    return Err(schema_err(
                        base,
                        format!(
                            "{what}: `arity` is not an axis of this recipe (no [variants] arity)"
                        ),
                    ));
                }
            },
            _ => {
                return Err(schema_err(
                    base,
                    format!("{what}: `{k}` is not a declared axis (value_bytes, arity)"),
                ));
            }
        };
        if !ok {
            return Err(schema_err(
                base,
                format!("{what}: {k} = {i} is not a value of that axis"),
            ));
        }
        m.insert(k.clone(), *i);
    }
    Ok(m)
}

fn matches_variant(cond: &BTreeMap<String, i64>, v: &VariantId) -> bool {
    cond.iter().all(|(k, val)| match k.as_str() {
        "value_bytes" => v.value_bytes.map(i64::from) == Some(*val),
        "arity" => v.arity.map(i64::from) == Some(*val),
        _ => false,
    })
}

fn sorted_unique(base: &str, what: &str, v: &[u32]) -> Result<()> {
    if v.is_empty() {
        return Err(schema_err(
            base,
            format!("[variants] {what} must not be empty"),
        ));
    }
    if v.contains(&0) {
        return Err(schema_err(
            base,
            format!("[variants] {what} must be positive"),
        ));
    }
    let mut s = v.to_vec();
    s.sort_unstable();
    s.dedup();
    if s.len() != v.len() {
        return Err(schema_err(
            base,
            format!("[variants] {what} has a duplicate value"),
        ));
    }
    Ok(())
}

impl Recipe {
    /// Parse a recipe file and check its schema, axes, overrides and pin keys.
    /// Every variant is also resolved once, so a recipe that parses resolves.
    ///
    /// # Errors
    /// [`RecipeError`] naming the recipe and the field.
    pub fn parse(text: &str) -> Result<Self> {
        let mut table: toml::Table =
            toml::from_str(text).map_err(|e| RecipeError::Toml(e.to_string()))?;
        let variants_t = table.remove("variants");
        let expect_t = table.remove("expect");
        let base_id = table
            .get("recipe")
            .and_then(|r| r.get("id"))
            .and_then(toml::Value::as_str)
            .ok_or_else(|| RecipeError::Schema("missing recipe.id".into()))?
            .to_string();
        if !valid_base_id(&base_id) {
            return Err(schema_err(&base_id, "recipe.id must be kebab-case"));
        }
        // The base table must itself fit the schema (strict, unknown fields rejected).
        let sweep_kind = table
            .get("recipe")
            .and_then(|r| r.get("kind"))
            .and_then(toml::Value::as_str)
            == Some("sweep");
        let raw: RawFile = toml::Value::Table(table.clone())
            .try_into()
            .map_err(|e: toml::de::Error| schema_err(&base_id, e))?;
        if raw.schema != SCHEMA {
            return Err(schema_err(&base_id, format!("schema must be \"{SCHEMA}\"")));
        }
        let axes = match (variants_t, sweep_kind) {
            (None, true) => None,
            (Some(_), true) => {
                return Err(schema_err(&base_id, "a sweep has no [variants] table"));
            }
            (None, false) => return Err(schema_err(&base_id, "a keyword recipe needs [variants]")),
            (Some(v), false) => Some(v),
        };
        let mut exclude = Vec::new();
        let mut overrides = Vec::new();
        let mut axes_out = None;
        let mut variants = Vec::new();
        if let Some(v) = axes {
            let rv: RawVariants = v
                .try_into()
                .map_err(|e: toml::de::Error| schema_err(&base_id, format!("[variants]: {e}")))?;
            sorted_unique(&base_id, "value_bytes", &rv.value_bytes)?;
            if let Some(a) = &rv.arity {
                sorted_unique(&base_id, "arity", a)?;
            }
            let ax = Axes {
                value_bytes: rv.value_bytes,
                arity: rv.arity,
            };
            let expr_text = table
                .get("adapter")
                .and_then(|a| a.get("expr"))
                .and_then(toml::Value::as_str)
                .unwrap_or("");
            if ax.arity.is_some() != expr_text.contains("${arity}") {
                return Err(schema_err(
                    &base_id,
                    "[variants] arity is declared exactly when adapter.expr uses ${arity}",
                ));
            }
            for (i, e) in rv.exclude.iter().enumerate() {
                exclude.push(int_map(
                    &base_id,
                    &format!("variants.exclude[{i}]"),
                    e,
                    &ax,
                )?);
            }
            for (i, o) in rv.overrides.iter().enumerate() {
                overrides.push(Override {
                    when: int_map(
                        &base_id,
                        &format!("variants.override[{i}].when"),
                        &o.when,
                        &ax,
                    )?,
                    set: o.set.clone(),
                });
            }
            for vb in &ax.value_bytes {
                let arities: Vec<Option<u32>> = match &ax.arity {
                    Some(a) => a.iter().copied().map(Some).collect(),
                    None => vec![None],
                };
                for a in arities {
                    let id = VariantId {
                        base: base_id.clone(),
                        value_bytes: Some(*vb),
                        arity: a,
                    };
                    if !exclude.iter().any(|c| matches_variant(c, &id)) {
                        variants.push(id);
                    }
                }
            }
            if variants.is_empty() {
                return Err(schema_err(&base_id, "every variant is excluded"));
            }
            axes_out = Some(ax);
        } else {
            variants.push(VariantId {
                base: base_id.clone(),
                value_bytes: None,
                arity: None,
            });
        }
        let pins = match expect_t {
            None => BTreeMap::new(),
            Some(toml::Value::Table(t)) => pins::read_expect_table(&t)?,
            Some(_) => return Err(schema_err(&base_id, "`expect` must be a table of tables")),
        };
        for k in pins.keys() {
            if !variants.iter().any(|v| v.pin_key().as_deref() == Some(k)) {
                return Err(schema_err(
                    &base_id,
                    format!("[expect.\"{k}\"] names no variant of this recipe"),
                ));
            }
        }
        let r = Recipe {
            base_id,
            base: table,
            axes: axes_out,
            overrides,
            pins,
            variants,
        };
        for v in &r.variants {
            r.resolve(v)?;
        }
        Ok(r)
    }

    /// Like [`parse`](Self::parse), also checking that `recipe.id` equals the file stem.
    ///
    /// # Errors
    /// As [`parse`](Self::parse), plus a mismatch of the id and `stem`.
    pub fn parse_named(stem: &str, text: &str) -> Result<Self> {
        let r = Self::parse(text)?;
        if r.base_id != stem {
            return Err(schema_err(
                &r.base_id,
                format!("recipe.id must equal the file name `{stem}.toml`"),
            ));
        }
        Ok(r)
    }

    /// The base id.
    #[must_use]
    pub fn base_id(&self) -> &str {
        &self.base_id
    }

    /// All variant ids in order: `value_bytes` outermost, `arity` inner, minus `exclude`.
    /// The first one is the default variant.
    #[must_use]
    pub fn variants(&self) -> &[VariantId] {
        &self.variants
    }

    /// The default variant (a bare base id means this one).
    #[must_use]
    pub fn default_variant(&self) -> &VariantId {
        &self.variants[0]
    }

    /// The pins of a variant, if its `[expect."<key>"]` table exists.
    #[must_use]
    pub fn pins(&self, v: &VariantId) -> Option<&PinTable> {
        v.pin_key().and_then(|k| self.pins.get(&k))
    }

    /// Look a variant up by its text (`lanepir-s@256`, or the bare base id for the default).
    ///
    /// # Errors
    /// [`RecipeError::Variant`] when the text is malformed or names no variant.
    pub fn find_variant(&self, text: &str) -> Result<&VariantId> {
        let id: VariantId = text.parse()?;
        if id.base != self.base_id {
            return Err(RecipeError::Variant(format!(
                "`{text}` is not a variant of `{}`",
                self.base_id
            )));
        }
        if id.value_bytes.is_none() && self.axes.is_some() {
            return Ok(self.default_variant());
        }
        self.variants.iter().find(|v| **v == id).ok_or_else(|| {
            RecipeError::Variant(format!("`{text}` is not a variant of `{}`", self.base_id))
        })
    }

    /// Resolve the default variant.
    ///
    /// # Errors
    /// As [`resolve`](Self::resolve).
    pub fn resolve_default(&self) -> Result<ResolvedRecipe> {
        self.resolve(self.default_variant())
    }

    /// Resolve one variant: apply the matching overrides in file order, substitute
    /// `${value_bytes}` and `${arity}`, check every field, resolve `auto` and
    /// normalise the adapter expression, then hash the result.
    ///
    /// # Errors
    /// [`RecipeError`] naming the recipe and the field.
    pub fn resolve(&self, v: &VariantId) -> Result<ResolvedRecipe> {
        if !self.variants.contains(v) {
            return Err(RecipeError::Variant(format!(
                "`{v}` is not a variant of `{}` (unknown or excluded)",
                self.base_id
            )));
        }
        let base = &self.base_id;
        let mut t = self.base.clone();
        for o in &self.overrides {
            if matches_variant(&o.when, v) {
                for (path, val) in &o.set {
                    set_path(base, &mut t, path, val.clone())?;
                }
            }
        }
        let mut vars: BTreeMap<&str, String> = BTreeMap::new();
        if let Some(vb) = v.value_bytes {
            vars.insert("value_bytes", vb.to_string());
        }
        if let Some(a) = v.arity {
            vars.insert("arity", a.to_string());
        }
        let mut tv = toml::Value::Table(t);
        substitute(base, &mut tv, &vars)?;
        let raw: RawFile = tv
            .try_into()
            .map_err(|e: toml::de::Error| schema_err(base, e))?;
        build(base, v, raw)
    }
}

fn set_path(base: &str, t: &mut toml::Table, path: &str, val: toml::Value) -> Result<()> {
    let parts: Vec<&str> = path.split('.').collect();
    let Some((last, parents)) = parts.split_last() else {
        return Err(schema_err(base, "empty override path"));
    };
    let mut cur = t;
    for p in parents {
        match cur.get_mut(*p) {
            Some(toml::Value::Table(next)) => cur = next,
            _ => {
                return Err(schema_err(
                    base,
                    format!("override path `{path}`: `{p}` is not a table of the recipe"),
                ));
            }
        }
    }
    cur.insert((*last).to_string(), val);
    Ok(())
}

fn substitute(base: &str, v: &mut toml::Value, vars: &BTreeMap<&str, String>) -> Result<()> {
    match v {
        toml::Value::String(s) if s.contains("${") => {
            let mut out = String::new();
            let mut rest = s.as_str();
            while let Some(i) = rest.find("${") {
                out.push_str(&rest[..i]);
                let after = &rest[i + 2..];
                let Some(j) = after.find('}') else {
                    return Err(schema_err(base, format!("unterminated ${{ in `{s}`")));
                };
                let name = &after[..j];
                match vars.get(name) {
                    Some(val) => out.push_str(val),
                    None => {
                        return Err(schema_err(
                            base,
                            format!("`${{{name}}}` in `{s}` names no axis of this variant"),
                        ));
                    }
                }
                rest = &after[j + 1..];
            }
            out.push_str(rest);
            *s = out;
        }
        toml::Value::Array(a) => {
            for x in a {
                substitute(base, x, vars)?;
            }
        }
        toml::Value::Table(t) => {
            for (_, x) in t.iter_mut() {
                substitute(base, x, vars)?;
            }
        }
        _ => {}
    }
    Ok(())
}

/// A resolved store: the scale of one variant.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResolvedStore {
    /// Number of key-value pairs.
    pub m: u64,
    /// Value size in bytes (`None` for sweeps).
    pub value_bytes: Option<u32>,
    /// Source of the pairs.
    pub workload: Workload,
}

/// A resolved PIR section.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResolvedPir {
    /// Catalogue id.
    pub kind: PirKind,
    /// `kappa` (1..=16, explicit, D50).
    pub kappa: u32,
    /// LWE dimension: the number, or the scheme default for `"auto"` (`None` for mock).
    pub n: Option<u32>,
    /// Shape policy (`auto` stays `auto`: the PIR picks its flavor default).
    pub shape: ShapePolicy,
}

/// The correctness checks of a recipe.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ResolvedChecks {
    /// Present keys decoded before timing (0 for sweeps).
    pub present: u32,
    /// Absent keys that must give bottom (0 for sweeps).
    pub absent: u32,
    /// The correctness target.
    pub delta_target: DeltaTarget,
}

/// One variant of a recipe, fully resolved.
#[derive(Clone, Debug)]
pub struct ResolvedRecipe {
    /// The variant id.
    pub variant: VariantId,
    /// Title.
    pub title: String,
    /// The construction (`None` for sweeps).
    pub construction: Option<Construction>,
    /// Paper tables the recipe feeds (`II`, `III`, `fig-expansion`, `setup`).
    pub tables: Vec<String>,
    /// Free-text citation.
    pub paper: String,
    /// Tags (`paper` obliges a typed arm).
    pub tags: Vec<String>,
    /// An error code the build must fail with (`E-ALIGN`), if the recipe is a why-not.
    pub expect_failure: Option<String>,
    /// The PIR (`None` for sweeps).
    pub pir: Option<ResolvedPir>,
    /// The adapter expression in canonical resolved form.
    pub adapter: Option<AdapterExpr>,
    /// The store scale.
    pub store: ResolvedStore,
    /// The master seed text (`label:..` or `0x..`).
    pub seed_source: String,
    /// The master seed.
    pub seed: Seed,
    /// The execution profile.
    pub profile: Profile,
    /// The checks.
    pub checks: ResolvedChecks,
    /// The sweep table (sweeps only).
    pub sweep: Option<Sweep>,
}

impl ResolvedRecipe {
    /// The base id.
    #[must_use]
    pub fn base_id(&self) -> &str {
        &self.variant.base
    }

    /// The canonical adapter expression text, if any.
    pub fn canonical_expr(&self) -> Option<String> {
        self.adapter.as_ref().map(ToString::to_string)
    }

    /// `(id, parameter)` pairs still written as `?` in the adapter expression.
    pub fn holes(&self) -> Vec<(String, String)> {
        self.adapter
            .as_ref()
            .map(AdapterExpr::holes)
            .unwrap_or_default()
    }

    /// The dev/tiny scale override: the same recipe at `m` pairs. Nothing else
    /// changes; [`hash`](Self::hash) follows because it covers `store.m`.
    ///
    /// # Errors
    /// [`RecipeError::Schema`] when `m` is zero.
    pub fn with_store_m(&self, m: u64) -> Result<ResolvedRecipe> {
        if m == 0 {
            return Err(schema_err(self.base_id(), "store.m must be positive"));
        }
        let mut r = self.clone();
        r.store.m = m;
        Ok(r)
    }

    /// True if the store is at the paper scale (pins apply only there).
    #[must_use]
    pub fn is_paper_scale(&self) -> bool {
        self.store.m == PAPER_SCALE_M
    }

    /// The canonical text that is hashed: fixed field order, resolved values, no
    /// title, citation, tags, tables or pins (they do not change what is built).
    #[must_use]
    pub fn canonical_text(&self) -> String {
        use fmt::Write as _;
        let mut s = String::new();
        let _ = writeln!(s, "schema = {SCHEMA}");
        let _ = writeln!(s, "variant = {}", self.variant);
        if let Some(c) = self.construction {
            let _ = writeln!(s, "construction = {}", c.as_str());
        }
        if let Some(code) = &self.expect_failure {
            let _ = writeln!(s, "expect_failure = {code}");
        }
        if let Some(p) = &self.pir {
            let _ = writeln!(s, "pir.id = {}", p.kind.as_str());
            let _ = writeln!(s, "pir.kappa = {}", p.kappa);
            match p.n {
                Some(n) => {
                    let _ = writeln!(s, "pir.n = {n}");
                }
                None => {
                    let _ = writeln!(s, "pir.n = none");
                }
            }
            let _ = writeln!(s, "pir.shape = {}", p.shape);
        }
        if let Some(a) = &self.adapter {
            let _ = writeln!(s, "adapter.expr = {a}");
        }
        let _ = writeln!(s, "store.m = {}", self.store.m);
        if let Some(vb) = self.store.value_bytes {
            let _ = writeln!(s, "store.value_bytes = {vb}");
        }
        match &self.store.workload {
            Workload::Synthetic => {
                let _ = writeln!(s, "store.workload = synthetic");
            }
        }
        let _ = writeln!(s, "seeds.master = {}", self.seed_source);
        let _ = writeln!(s, "profile = {}", self.profile.as_str());
        let _ = writeln!(s, "checks.present = {}", self.checks.present);
        let _ = writeln!(s, "checks.absent = {}", self.checks.absent);
        match self.checks.delta_target {
            DeltaTarget::None => {
                let _ = writeln!(s, "checks.delta_target = none");
            }
            DeltaTarget::Log2(d) => {
                let _ = writeln!(s, "checks.delta_target = {d}");
            }
        }
        if let Some(sw) = &self.sweep {
            s.push_str(&sw.canonical());
        }
        s
    }

    /// `sha256:<hex>` of [`canonical_text`](Self::canonical_text). It is computed from the fields on every call,
    /// so it can never disagree with them, however a caller changed a public field (D83).
    #[must_use]
    pub fn hash(&self) -> RecipeHash {
        RecipeHash(format!("sha256:{}", sha256_hex(&self.canonical_text())))
    }
}

/// The fixed root that `label:<text>` seeds derive from: `sha256` of a domain string.
fn label_root() -> Seed {
    let d = Sha256::digest(b"keyword-pir/recipe/master-seed-root/v1");
    let mut b = [0u8; 32];
    b.copy_from_slice(&d);
    Seed::from_bytes(b)
}

/// Parse a master seed: `label:<text>` (derived from a fixed root) or `0x` + 64 hex digits.
///
/// # Errors
/// [`ValueError::SeedLabelEmpty`], [`ValueError::SeedHex`] or [`ValueError::SeedForm`].
pub fn parse_master_seed(s: &str) -> std::result::Result<Seed, ValueError> {
    if let Some(label) = s.strip_prefix("label:") {
        if label.is_empty() {
            return Err(ValueError::SeedLabelEmpty);
        }
        return Ok(label_root().derive(label));
    }
    if let Some(hex) = s.strip_prefix("0x") {
        if hex.len() != 64 || !hex.bytes().all(|c| c.is_ascii_hexdigit()) {
            return Err(ValueError::SeedHex);
        }
        let mut b = [0u8; 32];
        for (i, out) in b.iter_mut().enumerate() {
            *out =
                u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).map_err(|_| ValueError::SeedHex)?;
        }
        return Ok(Seed::from_bytes(b));
    }
    Err(ValueError::SeedForm)
}

fn build(base: &str, variant: &VariantId, raw: RawFile) -> Result<ResolvedRecipe> {
    let e = |m: String| schema_err(base, m);
    if raw.schema != SCHEMA {
        return Err(e(format!("schema must be \"{SCHEMA}\"")));
    }
    let meta = raw.recipe;
    if meta.id != *base {
        return Err(e("recipe.id changed by an override".into()));
    }
    let sweep_kind = match meta.kind.as_deref() {
        None => false,
        Some("sweep") => true,
        Some(k) => {
            return Err(e(format!(
                "recipe.kind must be \"sweep\" or absent, not `{k}`"
            )));
        }
    };
    for t in &meta.tables {
        if !["II", "III", "fig-expansion", "setup"].contains(&t.as_str()) {
            return Err(e(format!(
                "recipe.tables: `{t}` is not II, III, fig-expansion or setup"
            )));
        }
    }
    let construction = match &meta.construction {
        Some(c) => Some(c.parse::<Construction>().map_err(|x| e(x.to_string()))?),
        None => None,
    };
    let pir = match raw.pir {
        None => None,
        Some(p) => {
            let kind = match p.id.as_str() {
                "frodo" => PirKind::Frodo,
                "simple" => PirKind::Simple,
                "mock" => PirKind::Mock,
                o => {
                    return Err(e(format!(
                        "pir.id must be frodo or simple (or mock), not `{o}`"
                    )));
                }
            };
            let (k_lo, k_hi) = PIR_KAPPA_RANGE;
            if !(k_lo..=k_hi).contains(&p.kappa) {
                return Err(e(format!("pir.kappa must be in {k_lo}..={k_hi}")));
            }
            let n = match p.n {
                None => kind.default_n(),
                Some(toml::Value::Integer(0)) => return Err(e("pir.n must be positive".into())),
                Some(toml::Value::Integer(n)) => match u32::try_from(n) {
                    Ok(n) if n <= PIR_N_MAX => Some(n),
                    _ => return Err(e(format!("pir.n must be in 1..={PIR_N_MAX}, not {n}"))),
                },
                Some(toml::Value::String(s)) if s == "auto" => kind.default_n(),
                Some(toml::Value::String(s)) => {
                    return Err(e(format!("pir.n must be a number or \"auto\", not `{s}`")));
                }
                Some(other) => {
                    return Err(e(format!(
                        "pir.n must be an integer or \"auto\", not a {}",
                        other.type_str()
                    )));
                }
            };
            let shape = match &p.shape {
                None => ShapePolicy::Auto,
                Some(s) => s.parse::<ShapePolicy>().map_err(|x| e(x.to_string()))?,
            };
            Some(ResolvedPir {
                kind,
                kappa: p.kappa,
                n,
                shape,
            })
        }
    };
    let flavor = pir.as_ref().map_or(Flavor::Simple, |p| p.kind.flavor());
    let adapter = match raw.adapter {
        None => None,
        Some(a) => {
            let parsed = AdapterExpr::parse(&a.expr).map_err(|error| RecipeError::Expr {
                context: format!("{variant}"),
                error,
            })?;
            Some(parsed.resolve(flavor).map_err(|error| RecipeError::Expr {
                context: format!("{variant}"),
                error,
            })?)
        }
    };
    if raw.store.m == 0 {
        return Err(e("store.m must be positive".into()));
    }
    let workload = match raw.store.workload {
        toml::Value::String(s) if s == "synthetic" => Workload::Synthetic,
        toml::Value::String(s) => {
            return Err(e(format!(
                "store.workload must be \"synthetic\", not `{s}`"
            )));
        }
        toml::Value::Table(t) => {
            if let Some(k) = t.keys().find(|k| k.as_str() != "file") {
                return Err(e(format!(
                    "store.workload: unknown key `{k}` (the table form has only `file`)"
                )));
            }
            match t.get("file") {
                Some(toml::Value::String(file)) => {
                    return Err(e(format!(
                        "store.workload = {{ file = {file:?} }} is not supported in v1: only \"synthetic\" (no bench or CLI reads a key-value file)"
                    )));
                }
                Some(other) => {
                    return Err(e(format!(
                        "store.workload.file must be a string, not a {}",
                        other.type_str()
                    )));
                }
                None => return Err(e("store.workload: the table form needs `file`".into())),
            }
        }
        other => {
            return Err(e(format!(
                "store.workload must be \"synthetic\", not a {}",
                other.type_str()
            )));
        }
    };
    let seed = parse_master_seed(&raw.seeds.master).map_err(|x| e(x.to_string()))?;
    let profile = match raw.profile.as_ref().map(|p| p.name.as_str()) {
        Some("reference") => Profile::Reference,
        Some("fast") => Profile::Fast,
        None if sweep_kind => Profile::Reference,
        None => return Err(e("a keyword recipe needs [profile]".into())),
        Some(o) => {
            return Err(e(format!(
                "profile.name must be reference or fast, not `{o}`"
            )));
        }
    };
    let delta_target = match raw.checks.delta_target {
        toml::Value::Integer(d) if d >= 0 => {
            return Err(e(format!(
                "checks.delta_target = {d} is not a log2 of a probability below 1: use a negative integer or \"none\""
            )));
        }
        toml::Value::Integer(d) => match i32::try_from(d) {
            Ok(d) => DeltaTarget::Log2(d),
            Err(_) => {
                return Err(e(format!("checks.delta_target = {d} is out of range")));
            }
        },
        toml::Value::String(s) if s == "none" => DeltaTarget::None,
        toml::Value::String(s) => {
            return Err(e(format!(
                "checks.delta_target must be \"none\" or an integer, not `{s}`"
            )));
        }
        other => {
            return Err(e(format!(
                "checks.delta_target must be \"none\" or a negative integer, not a {}",
                other.type_str()
            )));
        }
    };
    let (present, absent) = if sweep_kind {
        (
            raw.checks.present.unwrap_or(0),
            raw.checks.absent.unwrap_or(0),
        )
    } else {
        match (raw.checks.present, raw.checks.absent) {
            (Some(p), Some(a)) => (p, a),
            _ => {
                return Err(e(
                    "a keyword recipe needs checks.present and checks.absent".into()
                ));
            }
        }
    };
    let sweep = match raw.sweep {
        Some(t) => Some(Sweep::from_table(base, &t)?),
        None => None,
    };
    if sweep_kind {
        if sweep.is_none() {
            return Err(e("a sweep needs a [sweep] table".into()));
        }
        if pir.is_some() || construction.is_some() {
            return Err(e("a sweep has no [pir] and no recipe.construction".into()));
        }
    } else {
        if sweep.is_some() {
            return Err(e("[sweep] needs recipe.kind = \"sweep\"".into()));
        }
        if pir.is_none() || adapter.is_none() || construction.is_none() {
            return Err(e(
                "a keyword recipe needs recipe.construction, [pir] and [adapter]".into(),
            ));
        }
    }
    let expect_failure = meta.expect_failure.filter(|s| !s.is_empty());
    Ok(ResolvedRecipe {
        variant: variant.clone(),
        title: meta.title,
        construction,
        tables: meta.tables,
        paper: meta.paper,
        tags: meta.tags,
        expect_failure,
        pir,
        adapter,
        store: ResolvedStore {
            m: raw.store.m,
            value_bytes: variant.value_bytes,
            workload,
        },
        // Hex digits are case-insensitive for the seed, so they must be for the hash too.
        seed_source: if raw.seeds.master.starts_with("0x") {
            raw.seeds.master.to_ascii_lowercase()
        } else {
            raw.seeds.master
        },
        seed,
        profile,
        checks: ResolvedChecks {
            present,
            absent,
            delta_target,
        },
        sweep,
    })
}

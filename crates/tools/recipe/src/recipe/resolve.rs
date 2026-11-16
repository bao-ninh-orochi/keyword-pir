//! One resolved variant: [`ResolvedRecipe`], its build from the raw layer, and the master seed.

use super::ids::*;
use super::schema::*;
use super::sweep::*;
use super::*;
use crate::error::{RecipeError, Result, ValueError};
use crate::expr::{AdapterExpr, Flavor};
use keyword_pir_core::Seed;
use sha2::{Digest, Sha256};
use std::fmt;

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

pub(super) fn build(base: &str, variant: &VariantId, raw: RawFile) -> Result<ResolvedRecipe> {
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

//! Recipe files: parsing, variant expansion, overrides and `${..}` substitution.

use super::ids::*;
use super::resolve::*;
use super::*;
use crate::error::{RecipeError, Result};
use crate::pins::{self, PinTable};
use std::collections::BTreeMap;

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

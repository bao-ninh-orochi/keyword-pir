//! Naming a composition: a recipe variant, or a construction, a PIR and an adapter expression.
use crate::{Ctx, Failure};
use keyword_pir_catalogue::matrix::{construction_of, flavor_of};
use keyword_pir_catalogue::{construction_kind, to_registry_expr};
use keyword_pir_core::{ConstructionKind, StoreShape};
use keyword_pir_recipe::recipe::{PIR_KAPPA_RANGE, PIR_N_MAX};
use keyword_pir_recipe::{
    AdapterExpr as RecipeExpr, Flavor, PirKind, Recipe, ResolvedRecipe, ShapePolicy, VariantId,
};
use keyword_pir_registry::{ExprNode, ParamMap};
use std::str::FromStr;

/// The default scale of a triple that names no recipe (the paper's scale and value size).
pub const DEFAULT_M: u64 = 1_000_000;
/// The default value size of a triple that names no recipe.
pub const DEFAULT_VALUE_BYTES: u32 = 256;

/// A composition and the store it is planned for.
#[derive(Debug)]
pub struct Target {
    /// What to show: the variant id, or `construction x pir x expression`.
    pub label: String,
    /// The construction.
    pub kind: ConstructionKind,
    /// The catalogue id of the PIR.
    pub pir: String,
    /// The PIR's parameters (`kappa`, `n`, `shape`).
    pub pir_params: ParamMap,
    /// The expression in registry form.
    pub expr: ExprNode,
    /// The expression in recipe form, resolved for the PIR flavor.
    pub recipe_expr: RecipeExpr,
    /// The store.
    pub store: StoreShape,
    /// The recipe, when the target names one.
    pub recipe: Option<ResolvedRecipe>,
}

/// The recipe with this base id.
///
/// # Errors
/// [`Failure`] (usage) naming the recipe when no embedded recipe has this base id.
pub fn find_recipe<'a>(ctx: &'a Ctx, base: &str) -> Result<&'a Recipe, Failure> {
    ctx.recipes
        .iter()
        .find(|r| r.base_id() == base)
        .ok_or_else(|| {
            Failure::usage(format!(
                "no recipe `{base}` (see `keyword-pir zoo` for the recipes)"
            ))
        })
}

/// Resolve a variant such as `lanepir-s@256`; a bare base id means the default variant.
///
/// # Errors
/// [`Failure`] (usage) for an unknown recipe or variant.
pub fn resolve_variant(ctx: &Ctx, text: &str) -> Result<ResolvedRecipe, Failure> {
    let id = VariantId::from_str(text).map_err(|e| Failure::usage(e.to_string()))?;
    let recipe = find_recipe(ctx, &id.base)?;
    let v = recipe
        .find_variant(text)
        .map_err(|e| Failure::usage(e.to_string()))?;
    recipe.resolve(v).map_err(|e| Failure::usage(e.to_string()))
}

/// A `--set` number: a positive count that fits `u32`, and for `kappa` and `n` the range the recipe and the
/// registry state (`PIR_KAPPA_RANGE`, `PIR_N_MAX`).
fn set_number(key: &str, value: &str) -> Result<u64, Failure> {
    let x =
        crate::args::parse_count(value).map_err(|e| Failure::usage(format!("--set {key}: {e}")))?;
    let (lo, hi) = match key {
        "kappa" => {
            let (lo, hi) = PIR_KAPPA_RANGE;
            (u64::from(lo), u64::from(hi))
        }
        "n" => (1, u64::from(PIR_N_MAX)),
        "value_bytes" => (1, u64::from(u32::MAX)),
        _ => (1, u64::MAX),
    };
    if !(lo..=hi).contains(&x) {
        return Err(Failure::usage(format!(
            "--set {key}: {x} is outside {lo}..={hi}"
        )));
    }
    Ok(x)
}

fn set_value(r: &mut ResolvedRecipe, key: &str, value: &str) -> Result<(), Failure> {
    let small = |key: &str, v: &str| {
        u32::try_from(set_number(key, v)?)
            .map_err(|_| Failure::usage(format!("--set {key}: too large")))
    };
    match key {
        "m" => r.store.m = set_number(key, value)?,
        "value_bytes" => r.store.value_bytes = Some(small(key, value)?),
        "kappa" | "n" | "shape" => {
            let p = r
                .pir
                .as_mut()
                .ok_or_else(|| Failure::usage(format!("--set {key}: a sweep has no PIR")))?;
            match key {
                "kappa" => p.kappa = small(key, value)?,
                "n" => p.n = Some(small(key, value)?),
                _ => {
                    p.shape = ShapePolicy::from_str(value)
                        .map_err(|e| Failure::usage(format!("--set shape: {e}")))?;
                }
            }
        }
        _ => {
            return Err(Failure::usage(format!(
                "--set {key}: only m, value_bytes, kappa, n and shape can be set"
            )));
        }
    }
    Ok(())
}

/// Apply `--set key=value` overrides to a resolved recipe.
///
/// # Errors
/// [`Failure`] (usage) for a malformed or unknown override.
pub fn apply_sets(r: &mut ResolvedRecipe, sets: &[String]) -> Result<(), Failure> {
    for s in sets {
        let (k, v) = s
            .split_once('=')
            .ok_or_else(|| Failure::usage(format!("--set `{s}`: expected KEY=VALUE")))?;
        set_value(r, k.trim(), v.trim())?;
    }
    Ok(())
}

/// The PIR parameters of a recipe's `[pir]` table.
///
/// # Errors
/// [`Failure`] when the recipe has no PIR or a parameter is out of range (`profile = "fast"` is refused).
pub fn pir_params_of(r: &ResolvedRecipe) -> Result<ParamMap, Failure> {
    Ok(keyword_pir_catalogue::pir_params(r)?)
}

/// Parse an expression for a PIR, keeping holes.
///
/// # Errors
/// [`Failure`] (usage) with the parser's message and its caret.
pub fn parse_expr(text: &str, flavor: Flavor) -> Result<RecipeExpr, Failure> {
    let e = RecipeExpr::parse(text).map_err(|e| Failure::usage(e.render(text)))?;
    e.resolve(flavor)
        .map_err(|e| Failure::usage(e.render(text)))
}

/// The flavor of a PIR id; the plan-only models count as `simple`.
#[must_use]
pub fn flavor(pir: &str) -> Flavor {
    flavor_of(pir).unwrap_or(Flavor::Simple)
}

/// Resolve a target: one word is a variant, three words are `CONSTRUCTION PIR EXPR`.
///
/// # Errors
/// [`Failure`] (usage) for a wrong number of words, an unknown recipe, construction or PIR, or a bad expression.
pub fn resolve_target(ctx: &Ctx, words: &[String], sets: &[String]) -> Result<Target, Failure> {
    match words {
        [variant] => {
            let mut r = resolve_variant(ctx, variant)?;
            apply_sets(&mut r, sets)?;
            let (Some(c), Some(p), Some(a)) = (r.construction, r.pir.as_ref(), r.adapter.as_ref())
            else {
                return Err(Failure::usage(format!(
                    "`{}` is a sweep, not a composition",
                    r.variant
                )));
            };
            let pir = p.kind.as_str().to_string();
            let expr = to_registry_expr(a).map_err(|e| Failure::usage(e.to_string()))?;
            Ok(Target {
                // An override makes it another composition than the one the variant names.
                label: if sets.is_empty() {
                    r.variant.to_string()
                } else {
                    format!("{} with {}", r.variant, sets.join(", "))
                },
                kind: construction_kind(c),
                pir_params: pir_params_of(&r)?,
                pir,
                expr,
                recipe_expr: a.clone(),
                store: StoreShape {
                    m: r.store.m,
                    value_bytes: r.store.value_bytes.unwrap_or(DEFAULT_VALUE_BYTES),
                },
                recipe: Some(r),
            })
        }
        [c, pir, expr] => {
            let kind = construction_of(c).ok_or_else(|| {
                Failure::usage(format!(
                    "unknown construction `{c}` (generic, partite, homomorphic or linear)"
                ))
            })?;
            if ctx.reg.pir(pir).is_none() {
                return Err(Failure::usage(format!("unknown PIR `{pir}`")));
            }
            let recipe_expr = parse_expr(expr, flavor(pir))?;
            // The triple has no recipe: the sets name the store and the PIR directly.
            let mut m = DEFAULT_M;
            let mut vb = DEFAULT_VALUE_BYTES;
            let mut params = ParamMap::new();
            for s in sets {
                let (k, v) = s
                    .split_once('=')
                    .ok_or_else(|| Failure::usage(format!("--set `{s}`: expected KEY=VALUE")))?;
                let k = k.trim();
                match k {
                    "m" => m = set_number(k, v)?,
                    "value_bytes" => {
                        vb = u32::try_from(set_number(k, v)?)
                            .map_err(|_| Failure::usage("--set value_bytes: too large"))?;
                    }
                    "kappa" | "n" => {
                        let x = i64::try_from(set_number(k, v)?)
                            .map_err(|_| Failure::usage(format!("--set {k}: too large")))?;
                        params = params.with(k, x);
                    }
                    "shape" => {
                        ShapePolicy::from_str(v.trim())
                            .map_err(|e| Failure::usage(format!("--set shape: {e}")))?;
                        params = params.with("shape", v.trim());
                    }
                    other => {
                        return Err(Failure::usage(format!(
                            "--set {other}: only m, value_bytes, kappa, n and shape can be set"
                        )));
                    }
                }
            }
            let reg_expr = if recipe_expr.holes().is_empty() {
                to_registry_expr(&recipe_expr).map_err(|e| Failure::usage(e.to_string()))?
            } else {
                // Holes are listed by the caller; the registry form needs a value everywhere.
                ExprNode::leaf(recipe_expr.id(), ParamMap::new())
            };
            Ok(Target {
                label: format!("{c} x {pir} x {recipe_expr}"),
                kind,
                pir: pir.clone(),
                pir_params: params,
                expr: reg_expr,
                recipe_expr,
                store: StoreShape { m, value_bytes: vb },
                recipe: None,
            })
        }
        _ => Err(Failure::usage(
            "name a composition by a recipe variant, or by CONSTRUCTION PIR EXPR",
        )),
    }
}

/// True if the recipe's PIR is the insecure `MockPir`.
#[must_use]
pub fn is_insecure(r: &ResolvedRecipe) -> bool {
    r.pir.as_ref().is_some_and(|p| p.kind == PirKind::Mock)
}

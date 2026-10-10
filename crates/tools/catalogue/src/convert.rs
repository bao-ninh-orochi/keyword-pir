//! Conversions between the recipe layer's expression syntax tree and the registry's parameter maps, and the
//! parsers of the string-valued parameters (`rho`, `sizing`).
//!
//! The registry keeps every parameter as `Int | Float | Bool | Str`. A function value of the grammar
//! (`fit_square(0.99)`, `pow2_load(0.96)`) is kept as the string of its canonical spelling, and is parsed again
//! where the entry is built.
use keyword_pir_core::lane::RhoPolicy;
use keyword_pir_core::{Error, Result};
use keyword_pir_recipe::expr::parse;
use keyword_pir_recipe::{
    AdapterExpr as RecipeExpr, Flavor, RhoPolicy as ExprRho, SegmentRule as ExprSegment, Value,
};
use keyword_pir_registry::{AdapterExpr, ParamMap, ParamValue};

/// One expression value as a registry parameter value.
///
/// # Errors
/// [`Error::InvalidParams`] for a hole (`?`) or an unresolved `auto`.
pub fn param_value(v: &Value) -> Result<ParamValue> {
    Ok(match v {
        Value::Int(i) => ParamValue::Int(*i),
        Value::Float(x) => ParamValue::Float(*x),
        Value::Bool(b) => ParamValue::Bool(*b),
        Value::Str(s) | Value::Ident(s) => ParamValue::Str(s.clone()),
        Value::Call(..) => ParamValue::Str(v.to_string()),
        Value::Hole => return Err(Error::invalid("a hole (`?`) cannot be built or evaluated")),
        Value::Auto => {
            return Err(Error::invalid(
                "`auto` must be resolved for a PIR flavor first",
            ));
        }
    })
}

/// The registry form of a recipe-layer expression.
///
/// # Errors
/// [`Error::InvalidParams`] for a hole or an unresolved `auto`.
pub fn to_registry_expr(e: &RecipeExpr) -> Result<AdapterExpr> {
    let mut params = ParamMap::new();
    for p in e.params() {
        params = params.with(&p.name, param_value(&p.value)?);
    }
    let node = match e.inner() {
        None => AdapterExpr::leaf(e.id(), params),
        Some(inner) => to_registry_expr(inner)?.wrap(e.id(), params),
    };
    Ok(node)
}

/// Parse `src`, validate it, resolve `auto` and the defaults for a PIR flavor, and convert it.
///
/// # Errors
/// [`Error::InvalidParams`] with the parser's message (and the byte span) for a bad expression.
pub fn parse_resolved(src: &str, flavor: Flavor) -> Result<(RecipeExpr, AdapterExpr)> {
    let e = parse(src).map_err(|e| Error::invalid(e.render(src)))?;
    let r = e
        .resolve(flavor)
        .map_err(|e| Error::invalid(e.render(src)))?;
    let reg = to_registry_expr(&r)?;
    Ok((r, reg))
}

/// Read a function value that was stored as a string.
fn value_of(s: &str) -> Result<Value> {
    let src = format!("x{{v={s}}}");
    let e = parse(&src).map_err(|e| Error::invalid(format!("`{s}`: {}", e.message)))?;
    e.param("v")
        .cloned()
        .ok_or_else(|| Error::invalid(format!("`{s}` is not a value")))
}

/// The core rho policy of a `rho` string such as `fit_square(0.99)`.
///
/// # Errors
/// [`Error::InvalidParams`] for any other text.
pub fn rho_policy(s: &str) -> Result<RhoPolicy> {
    Ok(
        match ExprRho::from_value(&value_of(s)?).map_err(Error::invalid)? {
            ExprRho::Explicit(r) => RhoPolicy::Explicit(r),
            ExprRho::FitSquare { fill } => RhoPolicy::FitSquare { fill },
            ExprRho::TargetLoadNoBump {
                load,
                step,
                max_retries,
            } => RhoPolicy::TargetLoadNoBump {
                load,
                step,
                max_retries,
            },
        },
    )
}

/// The SCF segment rule of a `sizing` string such as `pow2_load(0.96)`.
///
/// # Errors
/// [`Error::InvalidParams`] for any other text.
pub fn segment_rule(s: &str) -> Result<keyword_pir_scf::SegmentRule> {
    Ok(
        match ExprSegment::from_value(&value_of(s)?).map_err(Error::invalid)? {
            ExprSegment::Pow2AtMostLoad { load } => {
                keyword_pir_scf::SegmentRule::Pow2AtMostLoad(load)
            }
            ExprSegment::FromNumItems => keyword_pir_scf::SegmentRule::FromNumItems,
        },
    )
}

/// A non-negative integer parameter as `u32`.
///
/// # Errors
/// [`Error::InvalidParams`] when missing, negative or too large.
pub fn uint(p: &ParamMap, name: &str) -> Result<u32> {
    p.int(name)
        .and_then(|v| u32::try_from(v).ok())
        .ok_or_else(|| Error::invalid(format!("parameter `{name}` must be a non-negative integer")))
}

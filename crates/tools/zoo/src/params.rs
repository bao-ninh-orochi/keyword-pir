//! Runtime parameters: the values of a resolved recipe mapped onto plugin constructors (D65: parameters are
//! runtime values, never part of an arm key).

use keyword_pir_core::lane::RhoPolicy as CoreRho;
use keyword_pir_core::{Error, PlainSpace, Result};
use keyword_pir_lwe::{LwePir, LweScheme, ShapePolicy as LweShape};
use keyword_pir_recipe::{
    AdapterExpr, Profile, ResolvedRecipe, RhoPolicy as ExprRho, SegmentRule as ExprSegment,
    ShapePolicy, Value,
};

/// The Ribbon band width of the typed lane arms (`RibbonLanes<u128>`, D80); other widths have no typed arm.
pub const TYPED_BETA: u32 = 128;

/// The row policy of the hash-lane arms: `hashlane{lanes=L}` carries no `rho` parameter, so the fit starts at
/// 95 percent load and grows by half a percent, up to 16 times, until no key is left unplaced.
pub const HASHLANE_RHO: CoreRho = CoreRho::TargetLoadNoBump {
    load: 0.95,
    step: 0.005,
    max_retries: 16,
};

/// The refusal of `profile = "fast"`: nothing maps a recipe's profile onto the LWE kernel, so such a recipe
/// would run the reference kernel and be labelled `fast`.
pub const FAST_PROFILE: &str = "profile fast (no path from a recipe to the fast kernel)";

/// The profile gate of every arm.
///
/// # Errors
/// [`Error::Unsupported`] for `profile = "fast"`.
pub fn require_reference(r: &ResolvedRecipe) -> Result<()> {
    if r.profile == Profile::Fast {
        return Err(Error::unsupported(FAST_PROFILE));
    }
    Ok(())
}

/// The node of `expr` with this catalogue id.
///
/// # Errors
/// [`Error::InvalidParams`] when the expression has no such node.
pub fn node<'a>(expr: &'a AdapterExpr, id: &str) -> Result<&'a AdapterExpr> {
    expr.nodes()
        .into_iter()
        .find(|n| n.id() == id)
        .ok_or_else(|| Error::invalid(format!("the adapter expression has no `{id}` node")))
}

fn missing(id: &str, name: &str) -> Error {
    Error::invalid(format!("`{id}` needs the parameter `{name}`"))
}

/// The raw value of parameter `name` of the node `id`.
///
/// # Errors
/// [`Error::InvalidParams`] when the node or the parameter is missing.
pub fn value<'a>(expr: &'a AdapterExpr, id: &str, name: &str) -> Result<&'a Value> {
    node(expr, id)?.param(name).ok_or_else(|| missing(id, name))
}

/// An integer parameter of the node `id`, as `u32`.
///
/// # Errors
/// [`Error::InvalidParams`] when missing or not a non-negative integer.
pub fn uint(expr: &AdapterExpr, id: &str, name: &str) -> Result<u32> {
    value(expr, id, name)?
        .as_int()
        .and_then(|i| u32::try_from(i).ok())
        .ok_or_else(|| Error::invalid(format!("`{id}.{name}` must be a non-negative integer")))
}

/// A numeric parameter of the node `id`, as `f64`.
///
/// # Errors
/// [`Error::InvalidParams`] when missing or not a number.
pub fn float(expr: &AdapterExpr, id: &str, name: &str) -> Result<f64> {
    value(expr, id, name)?
        .as_f64()
        .ok_or_else(|| Error::invalid(format!("`{id}.{name}` must be a number")))
}

/// An identifier parameter of the node `id`.
///
/// # Errors
/// [`Error::InvalidParams`] when missing or not an identifier.
pub fn ident<'a>(expr: &'a AdapterExpr, id: &str, name: &str) -> Result<&'a str> {
    value(expr, id, name)?
        .as_ident()
        .ok_or_else(|| Error::invalid(format!("`{id}.{name}` must be an identifier")))
}

/// The adapter expression of a keyword recipe.
///
/// # Errors
/// [`Error::InvalidParams`] for a sweep.
pub fn adapter(r: &ResolvedRecipe) -> Result<&AdapterExpr> {
    r.adapter
        .as_ref()
        .ok_or_else(|| Error::invalid("a sweep has no adapter expression"))
}

/// Map the expression-level rho policy (D66) onto the core policy.
///
/// # Errors
/// [`Error::InvalidParams`] for a value that is not a rho policy.
pub fn rho_policy(v: &Value) -> Result<CoreRho> {
    Ok(
        match ExprRho::from_value(v).map_err(|e| Error::invalid(e.to_string()))? {
            ExprRho::Explicit(r) => CoreRho::Explicit(r),
            ExprRho::FitSquare { fill } => CoreRho::FitSquare { fill },
            ExprRho::TargetLoadNoBump {
                load,
                step,
                max_retries,
            } => CoreRho::TargetLoadNoBump {
                load,
                step,
                max_retries,
            },
        },
    )
}

/// Map the expression-level SCF sizing rule onto the SCF crate's rule.
///
/// # Errors
/// [`Error::InvalidParams`] for a value that is not a sizing rule.
pub fn segment_rule(v: &Value) -> Result<keyword_pir_scf::SegmentRule> {
    Ok(
        match ExprSegment::from_value(v).map_err(|e| Error::invalid(e.to_string()))? {
            ExprSegment::Pow2AtMostLoad { load } => {
                keyword_pir_scf::SegmentRule::Pow2AtMostLoad(load)
            }
            ExprSegment::FromNumItems => keyword_pir_scf::SegmentRule::FromNumItems,
        },
    )
}

/// The LWE PIR of a recipe: `kappa`, the dimension `n` and the matrix shape policy.
///
/// # Errors
/// [`Error::InvalidParams`] for a sweep or an invalid `kappa`.
pub fn lwe<S: LweScheme>(r: &ResolvedRecipe) -> Result<LwePir<S>> {
    let p = r
        .pir
        .as_ref()
        .ok_or_else(|| Error::invalid("a sweep has no PIR"))?;
    let mut pir = LwePir::<S>::new(PlainSpace::pow2(p.kappa)?)?;
    if let Some(n) = p.n {
        pir = pir.with_lwe_dim(n);
    }
    match p.shape {
        ShapePolicy::Auto => {}
        ShapePolicy::OnePerRow => pir = pir.with_shape(LweShape::OnePerRow),
        ShapePolicy::Square => pir = pir.with_shape(LweShape::Square),
        ShapePolicy::Lanes(l) => pir = pir.with_shape(LweShape::Lanes(l)),
    }
    Ok(pir)
}

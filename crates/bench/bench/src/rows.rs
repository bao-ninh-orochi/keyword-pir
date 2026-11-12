//! Columns shared by the CSV rows of `answer`, `setup` and `params`: the configuration of a resolved recipe, the
//! cost columns of a cost report and its bounds (09 section 5).

use keyword_pir_core::{BoundLabel, Bounds, CostReport};
use keyword_pir_recipe::{AdapterExpr, DeltaTarget, ResolvedRecipe};
use keyword_pir_zoo::ArmInfo;

use crate::csv::RowBuilder;
use crate::error::BenchError;

/// The first integer parameter named `name` anywhere in the adapter expression.
fn int_param(expr: &AdapterExpr, name: &str) -> Option<i64> {
    expr.nodes()
        .into_iter()
        .find_map(|n| n.param(name).and_then(keyword_pir_recipe::Value::as_int))
}

/// What a row records about how the run came about.
#[derive(Debug, Clone)]
pub struct RunFlags<'a> {
    /// True for a rescaled (dev or tiny) run.
    pub dev: bool,
    /// The `contract` column.
    pub contract: bool,
    /// The reasons when `contract` is false.
    pub non_contract: &'a [&'static str],
}

/// Fill the 22 configuration columns.
///
/// # Errors
/// [`BenchError::Schema`] / [`BenchError::CsvField`] from the row.
pub fn fill_config(
    row: &mut RowBuilder,
    r: &ResolvedRecipe,
    arm: &ArmInfo,
    built: &CostReport,
    flags: &RunFlags<'_>,
) -> Result<(), BenchError> {
    let pir = r.pir.as_ref().ok_or_else(|| BenchError::InvalidArgs {
        what: "a sweep has no configuration row".into(),
    })?;
    let expr = r.adapter.as_ref().ok_or_else(|| BenchError::InvalidArgs {
        what: "a sweep has no adapter".into(),
    })?;
    let omega = match (built.lanes, built.w) {
        (Some(l), w) => Some(u64::from(l) * u64::from(w)),
        _ => None,
    };
    row.set("construction", arm.construction.as_str())?;
    row.set("pir", arm.pir.as_str())?;
    row.set_expr("adapter", &expr.to_string())?;
    row.set("shape", pir.shape)?;
    row.set_opt("value_bytes", r.store.value_bytes)?;
    row.set("m", r.store.m)?;
    row.set_opt("d", int_param(expr, "arity"))?;
    row.set_opt("f", int_param(expr, "f"))?;
    row.set("kappa", pir.kappa)?;
    row.set("w", built.w)?;
    row.set_opt("n", pir.n)?;
    row.set_opt("rho", built.rho)?;
    row.set_opt("omega", omega)?;
    row.set_opt("lanes", built.lanes)?;
    row.set_opt("beta", int_param(expr, "beta"))?;
    row.set_opt("eta", int_param(expr, "eta"))?;
    row.set_opt("l0", int_param(expr, "l0"))?;
    row.set("cells_total", built.n_cells)?;
    row.set("dev", u8::from(flags.dev))?;
    row.set("contract", u8::from(flags.contract))?;
    row.set("non_contract", flags.non_contract.join(";"))?;
    row.set("seed", &r.seed_source)?;
    Ok(())
}

/// The bound terms of a built instance as the CSV names them (D69): the PIR term in the paper form, the
/// adapter terms, and the target.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BoundColumns {
    /// `log2_delta_pi`: the PIR term of Theorems 1 to 4 (paper form).
    pub log2_delta_pi: f64,
    /// `delta_form`.
    pub delta_form: &'static str,
    /// `log2_delta_r`.
    pub log2_delta_r: f64,
    /// `log2_xi_r`.
    pub log2_xi_r: f64,
    /// The second labelled form of the PIR term, when the PIR has one (reported in the sidecar).
    pub log2_delta_pi_alt: Option<f64>,
}

/// Read the bound columns out of a [`Bounds`] value.
#[must_use]
pub fn bound_columns(b: &Bounds) -> BoundColumns {
    let term = |terms: &[keyword_pir_core::BoundTerm], name: &str| {
        terms
            .iter()
            .find(|t| t.name == name)
            .map(|t| t.value.log2())
    };
    let pir_term = b.delta.terms.iter().find(|t| t.name != "delta_R");
    BoundColumns {
        log2_delta_pi: pir_term.map_or(f64::NEG_INFINITY, |t| t.value.log2()),
        delta_form: "paper",
        log2_delta_r: term(&b.delta.terms, "delta_R").unwrap_or(f64::NEG_INFINITY),
        log2_xi_r: term(&b.xi.terms, "xi_R").unwrap_or(f64::NEG_INFINITY),
        log2_delta_pi_alt: pir_term.and_then(|t| {
            t.alt
                .filter(|(l, _)| *l == BoundLabel::SubGaussian)
                .map(|(_, v)| v.log2())
        }),
    }
}

/// Check the recipe's correctness target (D69) against the built bound.
///
/// # Errors
/// [`BenchError::InvalidArgs`] when the construction's total failure bound is above the target.
pub fn check_delta_target(r: &ResolvedRecipe, b: &Bounds) -> Result<(), BenchError> {
    match r.checks.delta_target {
        DeltaTarget::Log2(t) => check_log2_target(&r.variant.to_string(), b.delta.total.log2(), t),
        DeltaTarget::None => Ok(()),
    }
}

/// `got <= 2^t` as a check that a NaN cannot pass: `got > t` is false for NaN, so NaN is rejected on its own
/// (F-BENA-13; a `Log2Prob` cannot hold NaN today, this keeps the gate sound if that ever changes).
fn check_log2_target(variant: &str, got: f64, t: i32) -> Result<(), BenchError> {
    if got.is_nan() {
        return Err(BenchError::Invariant {
            what: format!(
                "{variant}: the failure bound is NaN, not a number to check against 2^{t}"
            ),
        });
    }
    if got > f64::from(t) {
        return Err(BenchError::InvalidArgs {
            what: format!(
                "{variant}: failure bound 2^{got:.1} misses the recipe's target 2^{t} (delta_target)"
            ),
        });
    }
    Ok(())
}

/// Fill the 18 cost columns from a cost report and its bounds. `public_bytes` is the payload length of `pp`.
///
/// # Errors
/// As [`fill_config`].
pub fn fill_cost(
    row: &mut RowBuilder,
    r: &ResolvedRecipe,
    c: &CostReport,
    b: &Bounds,
    public_bytes: u64,
    basis: &str,
) -> Result<(), BenchError> {
    let bc = bound_columns(b);
    let runs = u64::from(c.queries.max(1));
    row.set("num_queries", c.queries)?;
    row.set("num_answers", c.answers)?;
    row.set("query_bytes", c.query_bytes)?;
    row.set("answer_bytes", c.answer_bytes)?;
    row.set("hint_bytes", c.hint_bytes)?;
    row.set("public_bytes", public_bytes)?;
    row.set("map_bytes", c.client_map_bytes)?;
    row.set("answer_runs", runs)?;
    row.set("cells_per_run", c.answer_cells / runs)?;
    row.set("cells_touched", c.answer_cells)?;
    row.set("work_factor", c.work_multiple)?;
    row.set("expansion", c.expansion)?;
    row.set("log2_delta_pi", fin(bc.log2_delta_pi)?)?;
    row.set("delta_form", bc.delta_form)?;
    row.set("log2_delta_r", fin(bc.log2_delta_r)?)?;
    row.set("log2_xi_r", fin(bc.log2_xi_r)?)?;
    match r.checks.delta_target {
        DeltaTarget::None => row.blank("delta_target")?,
        DeltaTarget::Log2(t) => row.set("delta_target", t)?,
    };
    row.set("basis", basis)?;
    Ok(())
}

/// A finite stand-in for `-inf` (an impossible event) so the column stays a number: -1074 is the smallest
/// double exponent, far below any bound this crate reports. NaN and `+inf` are not bounds: they would print as
/// the strongest possible one, so they are errors.
///
/// # Errors
/// [`BenchError::Invariant`] for NaN or `+inf`.
pub fn fin(x: f64) -> Result<f64, BenchError> {
    if x == f64::NEG_INFINITY {
        Ok(-1074.0)
    } else if x.is_finite() {
        Ok(x)
    } else {
        Err(BenchError::Invariant {
            what: format!("a failure bound of log2 {x} is not a bound (NaN or +inf)"),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_delta_target_gate_rejects_a_bound_above_it_and_a_nan() {
        assert!(check_log2_target("v", -45.0, -40).is_ok());
        assert!(check_log2_target("v", -40.0, -40).is_ok());
        assert!(matches!(
            check_log2_target("v", -39.9, -40),
            Err(BenchError::InvalidArgs { .. })
        ));
        assert!(matches!(
            check_log2_target("v", f64::NAN, -40),
            Err(BenchError::Invariant { .. })
        ));
        assert!(check_log2_target("v", f64::NEG_INFINITY, -40).is_ok());
    }

    #[test]
    fn minus_infinity_becomes_a_finite_floor_and_nan_and_plus_infinity_are_errors() {
        assert!((fin(f64::NEG_INFINITY).unwrap() + 1074.0).abs() < f64::EPSILON);
        assert!((fin(-3.5).unwrap() + 3.5).abs() < f64::EPSILON);
        assert!(matches!(fin(f64::NAN), Err(BenchError::Invariant { .. })));
        assert!(matches!(
            fin(f64::INFINITY),
            Err(BenchError::Invariant { .. })
        ));
    }
}

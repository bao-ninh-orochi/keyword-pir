// PORTED-FROM: LanePIR crates/lanepir-ribbon/src/fit.rs @ 13b6a5a4cc3f17970893baf998638be9bd0509ad (Apache-2.0)
// Changed: `beta` is renamed `min_rows`; the module docs are shortened; `From<FitError<E>> for Error` is added; the `f64` to `u64` conversions go through one documented saturating helper; `square_target_lanes` is `L*` factored out of `fit_square` (same arithmetic, so compose can name the fit's lane budget); the algorithms, the oracle contract and the unit tests are unchanged; `FitError` is `#[non_exhaustive]`.

//! rho fitting: the square fit (LanePIR-S) and the no-bump fit (LanePIR-F), generic over a
//! lanes-used oracle, so this module knows nothing about keys, hashing or key-value stores.
//!
//! Choosing rho is a search over the predicate `P(rho) := lanes_used(rho) <= target`, where
//! `lanes_used` places every key at a candidate rho and reports how many lanes that took. The
//! caller supplies the oracle (hash every item at that rho, run a `Placer`, return
//! `lane_count()`; a capped policy returns `lanes + 1` when a key is unplaced).
//!
//! - **`fit_square` never evaluates its analytic lower bound `lo`.** `lo = ceil(m / L*) - 1` is
//!   infeasible by a pigeonhole argument (`L*` lanes of `lo` rows cannot hold `m` keys), so it is
//!   trusted, not probed. Only `hi` (grown until feasible) and the bisection midpoints reach the
//!   oracle.
//! - **Every oracle call is recorded**, in evaluation order, in [`FitResult::candidates`].
//! - **Bounded termination regardless of monotonicity.** The growth loop runs at most 16 times (`FIT_MAX_GROWTHS`),
//!   the bisection at most `ceil(log2(hi - lo))` times, and `target_load_no_bump` at most
//!   `max_retries` times; a non-monotone oracle can only make the returned rho fail to be a true
//!   boundary.
//! - **No silent truncation.** Every `u64` to `u32` narrowing saturates.
use crate::error::Error;
use std::fmt;

/// One evaluated rho and the lanes it needed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FitCandidate {
    /// Rows tried.
    pub rho: u32,
    /// Lanes the oracle reported.
    pub lanes_used: u32,
}

/// The chosen rho and every candidate evaluated on the way.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FitResult {
    /// The smallest feasible rho found.
    pub chosen: FitCandidate,
    /// All oracle calls in order.
    pub candidates: Vec<FitCandidate>,
    /// The lane budget the fit aimed at (`L*` for [`fit_square`], `l0` for [`target_load_no_bump`]).
    pub target_lanes: u32,
}

/// Why a fit failed.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum FitError<E> {
    /// The oracle failed.
    Oracle(E),
    /// No rho within range met the lane budget.
    NoFeasibleRho {
        /// The lane budget.
        target_lanes: u32,
        /// The last rho tried.
        last_rho: u32,
        /// How many rho candidates the oracle was asked about.
        tried: u32,
    },
    /// An input was out of range.
    InvalidInput {
        /// Which input.
        what: &'static str,
    },
}

impl<E: fmt::Display> fmt::Display for FitError<E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            FitError::Oracle(e) => write!(f, "lanes-used oracle failed: {e}"),
            FitError::NoFeasibleRho {
                target_lanes,
                last_rho,
                tried,
            } => write!(
                f,
                "no feasible rho found for target_lanes = {target_lanes} (last rho tried: {last_rho}, {tried} candidates)"
            ),
            FitError::InvalidInput { what } => write!(f, "invalid fit input: {what}"),
        }
    }
}

impl<E: fmt::Debug + fmt::Display> std::error::Error for FitError<E> {}

impl<E: Into<Error>> From<FitError<E>> for Error {
    fn from(e: FitError<E>) -> Error {
        match e {
            FitError::Oracle(e) => e.into(),
            // `Error::Build` has no room for the target and the last rho (D54); `Display` of the
            // `FitError` itself keeps them. `attempts` counts the rho candidates tried.
            FitError::NoFeasibleRho { tried, .. } => Error::Build {
                what: "rho fit (no feasible rho)",
                attempts: tried,
            },
            FitError::InvalidInput { what } => Error::invalid(what),
        }
    }
}

type FitOutcome<E> = core::result::Result<FitResult, FitError<E>>;

/// Narrows `x` to `u32` by saturation, never by truncation.
fn u64_to_u32_saturating(x: u64) -> u32 {
    u32::try_from(x).unwrap_or(u32::MAX)
}

/// `u64` to `f64` for sizes far below 2^53; the fit is a heuristic search.
#[allow(clippy::cast_precision_loss)]
fn to_f64(x: u64) -> f64 {
    x as f64
}

/// `x` as a `u64`, saturating: Rust's float to integer cast is total (NaN gives 0, negative gives
/// 0, large gives `u64::MAX`).
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn f64_to_u64_saturating(x: f64) -> u64 {
    x as u64
}

/// `ceil(x * factor)` as a saturating `u32`, always at least `x + 1` so a growth step makes visible
/// progress even when `factor` rounds down to a no-op at a small `x`.
fn grow_by_factor(x: u32, factor: f64) -> u32 {
    let grown = (f64::from(x) * factor).ceil();
    u64_to_u32_saturating(f64_to_u64_saturating(grown)).max(x.saturating_add(1))
}

/// `hi` of [`fit_square`] starts at `ceil(m / (FIT_HI_INFLATION * L*))`: LanePIR's deliberate inflation of the lane
/// budget, so that the first probe is very likely feasible (the value is the reference implementation's).
const FIT_HI_INFLATION: f64 = 0.97;
/// The factor by which [`fit_square`] grows `hi` while the first probe is infeasible (LanePIR's, as above).
const FIT_GROWTH: f64 = 1.01;
/// The most growths of `hi` in [`fit_square`]; together with [`FIT_GROWTH`] this bounds the loop.
const FIT_MAX_GROWTHS: u32 = 16;

/// `L* = max(1, round(sqrt(m / (fill * record_cells))))`, the lane budget [`fit_square`] aims at (it narrows it to
/// `u32` by saturation). Total: a non-positive or non-finite `fill` gives 1 (the fit itself rejects such a `fill`).
#[must_use]
pub fn square_target_lanes(m: u64, record_cells: u32, fill: f64) -> u64 {
    let w = f64::from(record_cells);
    let l_star = (to_f64(m) / (fill * w)).sqrt().round();
    f64_to_u64_saturating(l_star).max(1)
}

/// The square fit (`RhoPolicy::FitSquare`, LanePIR-S): the smallest rho found by bisection such
/// that placing all `m` keys uses at most `L* = max(1, round(sqrt(m / (fill * record_cells))))`
/// lanes.
///
/// `lanes_used(rho)` must place all `m` keys at row count `rho` and return the number of lanes
/// that took. It is called only at `hi` (as found by growth) and at bisection midpoints, never at
/// the analytic lower bound `lo`. The oracle is assumed monotone non-increasing in rho.
///
/// # Errors
/// - [`FitError::InvalidInput`] if `m`, `record_cells` or `min_rows` is zero, or `fill` is not in
///   `(0, 1]`.
/// - [`FitError::Oracle`] if `lanes_used` returns `Err`.
/// - [`FitError::NoFeasibleRho`] if growing `hi` by 1% sixteen times never reaches a feasible
///   candidate.
///
/// # Complexity
/// Up to 17 oracle calls to establish a feasible `hi`, then `ceil(log2(hi - lo))` more.
pub fn fit_square<E>(
    m: u64,
    record_cells: u32,
    fill: f64,
    min_rows: u32,
    mut lanes_used: impl FnMut(u32) -> core::result::Result<u32, E>,
) -> FitOutcome<E> {
    if m == 0 {
        return Err(FitError::InvalidInput {
            what: "m must be at least 1",
        });
    }
    if record_cells == 0 {
        return Err(FitError::InvalidInput {
            what: "record_cells must be at least 1",
        });
    }
    if min_rows == 0 {
        return Err(FitError::InvalidInput {
            what: "min_rows must be positive",
        });
    }
    if !(fill > 0.0 && fill <= 1.0) {
        return Err(FitError::InvalidInput {
            what: "fill must be in (0, 1]",
        });
    }

    // L* = max(1, round(sqrt(m / (fill * w)))): the target lane count for a near-square matrix.
    let l_star_u64 = square_target_lanes(m, record_cells, fill);
    let target_lanes = u64_to_u32_saturating(l_star_u64);

    let mut candidates: Vec<FitCandidate> = Vec::new();
    let mut probe =
        |rho: u32, candidates: &mut Vec<FitCandidate>| -> core::result::Result<u32, FitError<E>> {
            let lanes = lanes_used(rho).map_err(FitError::Oracle)?;
            candidates.push(FitCandidate {
                rho,
                lanes_used: lanes,
            });
            Ok(lanes)
        };

    // lo = max(ceil(m / L*) - 1, min_rows - 1): P(lo) is false without running it.
    let lo_u64 = m
        .div_ceil(l_star_u64)
        .saturating_sub(1)
        .max(u64::from(min_rows - 1));
    let mut lo = u64_to_u32_saturating(lo_u64);

    // hi = max(ceil(m / (FIT_HI_INFLATION * L*)), min_rows): deliberately inflated so it is very likely
    // feasible on the first try. Derived from `target_lanes`, so there is exactly one L* in play.
    let hi_f = (to_f64(m) / (FIT_HI_INFLATION * f64::from(target_lanes))).ceil();
    let mut hi = u64_to_u32_saturating(f64_to_u64_saturating(hi_f)).max(min_rows);

    // Keep the search well formed: never let `hi - lo` underflow.
    if hi <= lo {
        hi = lo.saturating_add(1);
    }

    let mut hi_lanes = probe(hi, &mut candidates)?;
    let mut grown = 0u32;
    while hi_lanes > target_lanes && grown < FIT_MAX_GROWTHS {
        hi = grow_by_factor(hi, FIT_GROWTH);
        hi_lanes = probe(hi, &mut candidates)?;
        grown += 1;
    }
    if hi_lanes > target_lanes {
        return Err(FitError::NoFeasibleRho {
            target_lanes,
            last_rho: hi,
            tried: u32::try_from(candidates.len()).unwrap_or(u32::MAX),
        });
    }

    while hi - lo > 1 {
        let mid = lo + (hi - lo) / 2;
        let mid_lanes = probe(mid, &mut candidates)?;
        if mid_lanes <= target_lanes {
            hi = mid;
            hi_lanes = mid_lanes;
        } else {
            lo = mid;
        }
    }

    Ok(FitResult {
        chosen: FitCandidate {
            rho: hi,
            lanes_used: hi_lanes,
        },
        candidates,
        target_lanes,
    })
}

/// The no-bump fit (`RhoPolicy::TargetLoadNoBump`, LanePIR-F): starting from
/// `rho = max(ceil(m / (l0 * load)), min_rows)`, raises rho by `step` (as `ceil(rho * (1 + step))`)
/// while placement still opens more than `l0` lanes, up to `max_retries` times.
///
/// # Errors
/// - [`FitError::InvalidInput`] if `m`, `l0` or `min_rows` is zero, `load` is not in `(0, 1]`, or
///   `step` is not a positive finite number.
/// - [`FitError::Oracle`] if `lanes_used` returns `Err`.
/// - [`FitError::NoFeasibleRho`] if `max_retries` growth rounds never bring the lane count down
///   to `l0`.
///
/// # Complexity
/// Up to `max_retries + 1` oracle calls.
pub fn target_load_no_bump<E>(
    m: u64,
    l0: u32,
    load: f64,
    step: f64,
    max_retries: u32,
    min_rows: u32,
    mut lanes_used: impl FnMut(u32) -> core::result::Result<u32, E>,
) -> FitOutcome<E> {
    if m == 0 {
        return Err(FitError::InvalidInput {
            what: "m must be at least 1",
        });
    }
    if l0 == 0 {
        return Err(FitError::InvalidInput {
            what: "l0 must be at least 1",
        });
    }
    if min_rows == 0 {
        return Err(FitError::InvalidInput {
            what: "min_rows must be positive",
        });
    }
    if !(load > 0.0 && load <= 1.0) {
        return Err(FitError::InvalidInput {
            what: "load must be in (0, 1]",
        });
    }
    if !(step > 0.0 && step.is_finite()) {
        return Err(FitError::InvalidInput {
            what: "step must be a positive finite number",
        });
    }

    let mut candidates: Vec<FitCandidate> = Vec::new();
    let mut probe =
        |rho: u32, candidates: &mut Vec<FitCandidate>| -> core::result::Result<u32, FitError<E>> {
            let lanes = lanes_used(rho).map_err(FitError::Oracle)?;
            candidates.push(FitCandidate {
                rho,
                lanes_used: lanes,
            });
            Ok(lanes)
        };

    let rho0_f = (to_f64(m) / (f64::from(l0) * load)).ceil();
    let mut rho = u64_to_u32_saturating(f64_to_u64_saturating(rho0_f)).max(min_rows);

    let mut lanes = probe(rho, &mut candidates)?;
    let mut retries = 0u32;
    while lanes > l0 && retries < max_retries {
        rho = grow_by_factor(rho, 1.0 + step);
        lanes = probe(rho, &mut candidates)?;
        retries += 1;
    }
    if lanes > l0 {
        return Err(FitError::NoFeasibleRho {
            target_lanes: l0,
            last_rho: rho,
            tried: u32::try_from(candidates.len()).unwrap_or(u32::MAX),
        });
    }

    Ok(FitResult {
        chosen: FitCandidate {
            rho,
            lanes_used: lanes,
        },
        candidates,
        target_lanes: l0,
    })
}

#[cfg(test)]
mod tests {
    //! Small, self-contained checks with synthetic oracles. The acceptance-level tests (a real
    //! `Placer` oracle, `lo_is_never_evaluated`, growth and bump paths) live in
    //! `tests/lane_fit.rs`.
    use super::*;

    /// A monotone-in-rho synthetic oracle: `lanes_used(rho) = ceil(m / rho)`.
    fn monotone_oracle(
        m: u64,
    ) -> impl FnMut(u32) -> core::result::Result<u32, std::convert::Infallible> {
        move |rho: u32| Ok(u64_to_u32_saturating(m.div_ceil(u64::from(rho))))
    }

    #[test]
    fn fit_square_rejects_zero_m() {
        let err = fit_square(0, 100, 0.99, 32, monotone_oracle(1)).unwrap_err();
        assert!(matches!(err, FitError::InvalidInput { .. }));
    }

    #[test]
    fn fit_square_rejects_non_positive_fill() {
        let err = fit_square(1000, 100, 0.0, 32, monotone_oracle(1000)).unwrap_err();
        assert!(matches!(err, FitError::InvalidInput { .. }));
        let err = fit_square(1000, 100, -1.0, 32, monotone_oracle(1000)).unwrap_err();
        assert!(matches!(err, FitError::InvalidInput { .. }));
    }

    #[test]
    fn fit_square_rejects_fill_above_one() {
        let err = fit_square(1000, 100, 1.5, 32, monotone_oracle(1000)).unwrap_err();
        assert!(matches!(err, FitError::InvalidInput { .. }));
        let err = fit_square(1000, 100, f64::INFINITY, 32, monotone_oracle(1000)).unwrap_err();
        assert!(matches!(err, FitError::InvalidInput { .. }));
        let err = fit_square(1000, 100, f64::NAN, 32, monotone_oracle(1000)).unwrap_err();
        assert!(matches!(err, FitError::InvalidInput { .. }));
        // The boundary itself is accepted.
        assert!(fit_square(1000, 100, 1.0, 32, monotone_oracle(1000)).is_ok());
    }

    #[test]
    fn fit_square_rejects_zero_record_cells() {
        let err = fit_square(1000, 0, 0.99, 32, monotone_oracle(1000)).unwrap_err();
        assert!(matches!(err, FitError::InvalidInput { .. }));
    }

    #[test]
    fn fit_square_rejects_zero_min_rows() {
        let err = fit_square(1000, 100, 0.99, 0, monotone_oracle(1000)).unwrap_err();
        assert!(matches!(err, FitError::InvalidInput { .. }));
    }

    #[test]
    fn fit_square_finds_a_boundary_on_a_monotone_oracle() {
        let m = 20_000u64;
        let result = fit_square(m, 100, 0.99, 128, monotone_oracle(m)).unwrap();
        assert!(result.chosen.lanes_used <= result.target_lanes);
        // The boundary: rho - 1 must be infeasible.
        let mut oracle = monotone_oracle(m);
        let just_below = oracle(result.chosen.rho - 1).unwrap();
        assert!(just_below > result.target_lanes);
        assert!(!result.candidates.is_empty());
    }

    #[test]
    fn fit_square_never_evaluates_a_rho_below_min_rows() {
        let m = 5_000u64;
        let min_rows = 128;
        let result = fit_square(m, 40, 0.99, min_rows, monotone_oracle(m)).unwrap();
        for c in &result.candidates {
            assert!(c.rho >= min_rows);
        }
    }

    #[test]
    fn fit_square_errors_propagate_from_the_oracle() {
        let oracle = |_rho: u32| -> core::result::Result<u32, &'static str> { Err("boom") };
        let err = fit_square(1000, 100, 0.99, 32, oracle).unwrap_err();
        assert!(matches!(err, FitError::Oracle("boom")));
    }

    #[test]
    fn fit_square_terminates_on_a_non_monotone_oracle() {
        // Deliberately not monotone: alternates 1 and 1_000_000 lanes.
        let mut toggle = false;
        let result = fit_square(1000, 100, 0.99, 32, move |_rho: u32| {
            toggle = !toggle;
            Ok::<u32, std::convert::Infallible>(if toggle { 1 } else { 1_000_000 })
        });
        match result {
            Ok(r) => assert!(!r.candidates.is_empty()),
            Err(FitError::NoFeasibleRho { .. }) => {}
            Err(e) => panic!("unexpected error: {e}"),
        }
    }

    #[test]
    fn target_load_no_bump_rejects_zero_l0() {
        let err =
            target_load_no_bump(1000, 0, 0.99, 0.0025, 8, 128, monotone_oracle(1000)).unwrap_err();
        assert!(matches!(err, FitError::InvalidInput { .. }));
    }

    #[test]
    fn target_load_no_bump_rejects_load_above_one() {
        let err =
            target_load_no_bump(1000, 4, 1.5, 0.0025, 8, 128, monotone_oracle(1000)).unwrap_err();
        assert!(matches!(err, FitError::InvalidInput { .. }));
        let err = target_load_no_bump(
            1000,
            4,
            f64::INFINITY,
            0.0025,
            8,
            128,
            monotone_oracle(1000),
        )
        .unwrap_err();
        assert!(matches!(err, FitError::InvalidInput { .. }));
        // The boundary itself is accepted.
        assert!(target_load_no_bump(1000, 4, 1.0, 0.0025, 8, 128, monotone_oracle(1000)).is_ok());
    }

    #[test]
    fn target_load_no_bump_rejects_zero_min_rows() {
        let err =
            target_load_no_bump(1000, 4, 0.99, 0.0025, 8, 0, monotone_oracle(1000)).unwrap_err();
        assert!(matches!(err, FitError::InvalidInput { .. }));
    }

    #[test]
    fn target_load_no_bump_succeeds_without_a_bump_when_the_first_rho_fits() {
        let m = 4 * 100u64; // l0 = 4, load 1.0 exactly fits at rho = 100
        let result = target_load_no_bump(m, 4, 1.0, 0.0025, 8, 32, monotone_oracle(m)).unwrap();
        assert_eq!(result.candidates.len(), 1); // no retry needed
        assert!(result.chosen.lanes_used <= 4);
    }

    #[test]
    fn target_load_no_bump_reports_no_feasible_rho_when_retries_are_exhausted() {
        let always_many = |_rho: u32| Ok::<u32, std::convert::Infallible>(1_000);
        let err = target_load_no_bump(1000, 4, 0.99, 0.01, 3, 32, always_many).unwrap_err();
        assert!(matches!(
            err,
            FitError::NoFeasibleRho {
                target_lanes: 4,
                ..
            }
        ));
    }

    #[test]
    fn fit_errors_flatten_into_core_errors() {
        let e: Error = FitError::<Error>::NoFeasibleRho {
            target_lanes: 1,
            last_rho: 2,
            tried: 5,
        }
        .into();
        assert_eq!(e.kind(), crate::ErrorKind::Build);
        assert_eq!(
            e.to_string(),
            "could not build rho fit (no feasible rho) after 5 attempts"
        );
        let e: Error = FitError::<Error>::InvalidInput { what: "x" }.into();
        assert_eq!(e.kind(), crate::ErrorKind::InvalidParams);
        let e: Error = FitError::Oracle(Error::unsupported("o")).into();
        assert_eq!(e.kind(), crate::ErrorKind::Unsupported);
    }
}

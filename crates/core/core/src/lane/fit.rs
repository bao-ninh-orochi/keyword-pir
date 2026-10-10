use crate::error::Error;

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
    /// The lane budget the fit aimed at.
    pub target_lanes: u32,
}

/// Why a fit failed.
#[derive(Debug)]
pub enum FitError<E> {
    /// The oracle failed.
    Oracle(E),
    /// No rho within range met the lane budget.
    NoFeasibleRho {
        /// The lane budget.
        target_lanes: u32,
        /// The last rho tried.
        last_rho: u32,
    },
    /// An input was out of range.
    InvalidInput {
        /// Which input.
        what: &'static str,
    },
}

impl<E: Into<Error>> From<FitError<E>> for Error {
    fn from(e: FitError<E>) -> Error {
        match e {
            FitError::Oracle(e) => e.into(),
            FitError::NoFeasibleRho { .. } => Error::Build {
                what: "no feasible rho",
                attempts: 0,
            },
            FitError::InvalidInput { what } => Error::invalid(what),
        }
    }
}

type FitOutcome<E> = core::result::Result<FitResult, FitError<E>>;

// u64 -> f64 for sizes far below 2^53; the fit is a heuristic search.
#[allow(clippy::cast_precision_loss)]
fn f(x: u64) -> f64 {
    x as f64
}

fn ceil_u32(x: f64) -> Option<u32> {
    if x.is_finite() && x >= 0.0 && x <= f64::from(u32::MAX) {
        // The range check above makes the cast exact; `ceil` first.
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        Some(x.ceil() as u32)
    } else {
        None
    }
}

/// Smallest rho (bisection) placing all `m` keys in at most `L* = max(1, round(sqrt(m / (fill * record_cells))))`
/// lanes. The caller supplies the oracle `lanes_used(rho)` (hash every item at that rho, run a `Placer`, return
/// `lane_count()`; capped policies return `lanes + 1` when a key is unplaced). The oracle is assumed monotone
/// non-increasing in rho.
pub fn fit_square<E>(
    m: u64,
    record_cells: u32,
    fill: f64,
    min_rows: u32,
    mut lanes_used: impl FnMut(u32) -> core::result::Result<u32, E>,
) -> FitOutcome<E> {
    if m == 0 || record_cells == 0 || min_rows == 0 {
        return Err(FitError::InvalidInput {
            what: "m, record_cells and min_rows must be positive",
        });
    }
    if !(fill > 0.0 && fill <= 1.0) {
        return Err(FitError::InvalidInput {
            what: "fill must be in (0, 1]",
        });
    }
    let target = ceil_u32(
        (f(m) / (fill * f64::from(record_cells)))
            .sqrt()
            .round()
            .max(1.0),
    )
    .ok_or(FitError::InvalidInput {
        what: "target lane count out of range",
    })?;
    let mut candidates = Vec::new();
    let mut eval =
        |rho: u32, candidates: &mut Vec<FitCandidate>| -> core::result::Result<u32, FitError<E>> {
            let l = lanes_used(rho).map_err(FitError::Oracle)?;
            candidates.push(FitCandidate { rho, lanes_used: l });
            Ok(l)
        };
    // Exponential search for a feasible rho, then bisect (lo infeasible, hi feasible).
    let mut lo = 0u32;
    let mut hi = min_rows;
    while eval(hi, &mut candidates)? > target {
        lo = hi;
        hi = match hi.checked_mul(2) {
            Some(h) => h,
            None => {
                return Err(FitError::NoFeasibleRho {
                    target_lanes: target,
                    last_rho: hi,
                });
            }
        };
    }
    while hi - lo > 1 && hi > min_rows {
        let mid = lo + (hi - lo) / 2;
        if mid < min_rows {
            break;
        }
        if eval(mid, &mut candidates)? <= target {
            hi = mid;
        } else {
            lo = mid;
        }
    }
    let lanes_used = candidates
        .iter()
        .rev()
        .find(|c| c.rho == hi)
        .map_or(target, |c| c.lanes_used);
    Ok(FitResult {
        chosen: FitCandidate {
            rho: hi,
            lanes_used,
        },
        candidates,
        target_lanes: target,
    })
}

/// `rho_0 = ceil(m / (l0 * load))` (at least `min_rows`), grown by `x (1 + step)` up to `max_retries` times until
/// `lanes_used <= l0`.
pub fn target_load_no_bump<E>(
    m: u64,
    l0: u32,
    load: f64,
    step: f64,
    max_retries: u32,
    min_rows: u32,
    mut lanes_used: impl FnMut(u32) -> core::result::Result<u32, E>,
) -> FitOutcome<E> {
    if m == 0 || l0 == 0 || min_rows == 0 {
        return Err(FitError::InvalidInput {
            what: "m, l0 and min_rows must be positive",
        });
    }
    if !(load > 0.0 && load <= 1.0 && step > 0.0 && step.is_finite()) {
        return Err(FitError::InvalidInput {
            what: "load must be in (0, 1] and step positive",
        });
    }
    let mut rho = ceil_u32(f(m) / (f64::from(l0) * load))
        .ok_or(FitError::InvalidInput {
            what: "initial rho out of range",
        })?
        .max(min_rows);
    let mut candidates = Vec::new();
    for _ in 0..=max_retries {
        let l = lanes_used(rho).map_err(FitError::Oracle)?;
        let c = FitCandidate { rho, lanes_used: l };
        candidates.push(c);
        if l <= l0 {
            return Ok(FitResult {
                chosen: c,
                candidates,
                target_lanes: l0,
            });
        }
        let grown = ceil_u32(f64::from(rho) * (1.0 + step)).ok_or(FitError::NoFeasibleRho {
            target_lanes: l0,
            last_rho: rho,
        })?;
        rho = grown.max(rho.saturating_add(1));
    }
    Err(FitError::NoFeasibleRho {
        target_lanes: l0,
        last_rho: rho,
    })
}

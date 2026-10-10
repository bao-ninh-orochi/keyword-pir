// PORTED-FROM: LanePIR crates/lanepir-ribbon/tests/fit.rs @ 13b6a5a4cc3f17970893baf998638be9bd0509ad (Apache-2.0)
// Changed: the real-`Placer` oracle runs the in-core toy band structure (32-bit band) through `core::lane::Placer`; `beta` is `min_rows`; oracle errors are checked with `ErrorKind` where the error type is `core::Error`.

//! Acceptance tests of the rho fitting core: `fit_square` (LanePIR-S) and `target_load_no_bump`
//! (LanePIR-F). Small synthetic-oracle checks live in `src/lane/fit.rs`; this file adds the
//! real-`Placer`-backed boundary check and the reachability, termination and error-propagation
//! properties.
mod common;

use common::{BETA, TBand, Toy};
use keyword_pir_core::lane::{FitError, PlacementPolicy, Placer, fit_square, target_load_no_bump};
use keyword_pir_core::{Error, ErrorKind, Result};
use rand_core::Rng;
use std::convert::Infallible;

/// `ceil(m / rho)` as a synthetic monotone-in-rho oracle.
fn ceil_div_lanes(m: u64, rho: u32) -> u32 {
    u32::try_from(m.div_ceil(u64::from(rho))).unwrap_or(u32::MAX)
}

/// `m` synthetic keys: a 64-bit start seed (reduced modulo `rho - beta + 1` at each candidate
/// rho, like a band hash) and a coefficient word with bit 0 forced.
fn synthetic_keys(m: u64, seed: u64) -> Vec<(u64, u32)> {
    let mut r = common::rng(seed);
    (0..m).map(|_| (r.next_u64(), r.next_u32() | 1)).collect()
}

/// A real `Placer` as the `lanes_used` oracle: `AnyLane{eta = 4, l0 = 0}` (LanePIR-S's policy).
fn placer_oracle(keys: &[(u64, u32)]) -> impl FnMut(u32) -> Result<u32> + '_ {
    move |rho: u32| -> Result<u32> {
        let mut p = Placer::new(
            &Toy,
            PlacementPolicy::AnyLane { eta: 4, l0: 0 },
            rho,
            u32::try_from(keys.len()).unwrap() + 1,
        )?;
        let range = u64::from(rho - BETA) + 1;
        for (i, &(start_seed, bits)) in keys.iter().enumerate() {
            let band = TBand {
                start: u32::try_from(start_seed % range).unwrap(),
                bits,
            };
            p.offer(&Toy, &band, u32::try_from(i).unwrap(), 0)?;
        }
        Ok(p.lane_count())
    }
}

#[test]
fn fit_square_returns_a_boundary() {
    let (m, record_cells, fill) = (20_000u64, 100u32, 0.99);
    let result = fit_square(m, record_cells, fill, BETA, |rho| {
        Ok::<u32, Infallible>(ceil_div_lanes(m, rho))
    })
    .unwrap();
    assert!(result.chosen.lanes_used <= result.target_lanes);
    assert!(ceil_div_lanes(m, result.chosen.rho - 1) > result.target_lanes);

    // A real Placer oracle at m = 20 000.
    let keys = synthetic_keys(m, 1);
    let result = fit_square(m, record_cells, fill, BETA, placer_oracle(&keys)).unwrap();
    assert!(result.chosen.lanes_used <= result.target_lanes);
    assert!(!result.candidates.is_empty());
    let just_below = placer_oracle(&keys)(result.chosen.rho - 1).unwrap();
    assert!(
        just_below > result.target_lanes,
        "rho - 1 must be infeasible under the real Placer oracle too"
    );
}

#[test]
fn lo_is_never_evaluated() {
    let (m, record_cells, fill, min_rows) = (20_000u64, 100u32, 0.99, 128u32);
    // fit_square's lo: L* = max(1, round(sqrt(m / (fill w)))); lo = max(ceil(m / L*) - 1, min_rows - 1).
    let w = f64::from(record_cells);
    let l_star = (((m as f64) / (fill * w)).sqrt().round() as u64).max(1);
    let lo = u32::try_from(
        m.div_ceil(l_star)
            .saturating_sub(1)
            .max(u64::from(min_rows - 1)),
    )
    .unwrap();
    let oracle = move |rho: u32| -> core::result::Result<u32, String> {
        if rho <= lo {
            return Err(format!("evaluated at rho = {rho} <= lo = {lo}"));
        }
        Ok(ceil_div_lanes(m, rho))
    };
    let result = fit_square(m, record_cells, fill, min_rows, oracle).unwrap();
    assert!(result.chosen.rho > lo);
    assert!(result.candidates.iter().all(|c| c.rho > lo));
}

#[test]
fn no_bump_raises_rho_until_l0() {
    let (m, l0) = (1_000u64, 4u32);
    // l0 + 1 lanes (a forced bump) below rho = 300, l0 lanes at or above it.
    let oracle = |rho: u32| -> core::result::Result<u32, Infallible> {
        Ok(if rho < 300 { l0 + 1 } else { l0 })
    };
    let result = target_load_no_bump(m, l0, 0.99, 0.05, 20, BETA, oracle).unwrap();
    assert!(result.candidates.len() > 1, "at least one retry was forced");
    assert!(result.chosen.lanes_used <= l0 && result.chosen.rho >= 300);
    assert!(result.candidates[0].rho < 300);
}

#[test]
fn no_bump_succeeds_immediately_when_the_first_rho_already_fits() {
    let l0 = 4u32;
    let m = (f64::from(l0) * 0.99 * 100.0) as u64;
    let result = target_load_no_bump(m, l0, 0.99, 0.0025, 8, BETA, |rho| {
        Ok::<u32, Infallible>(ceil_div_lanes(m, rho))
    })
    .unwrap();
    assert_eq!(result.candidates.len(), 1);
}

#[test]
fn no_bump_with_a_placer_oracle_reaches_l0() {
    // The paper-F shape in miniature: l0 = 4 lanes, load 0.97, growth until the placer opens no
    // fifth lane.
    let (m, l0) = (3_000u64, 4u32);
    let keys = synthetic_keys(m, 9);
    let result = target_load_no_bump(m, l0, 0.97, 0.0025, 40, BETA, |rho| {
        let mut p = Placer::new(
            &Toy,
            PlacementPolicy::AnyLane { eta: 4, l0 },
            rho,
            u32::try_from(m).unwrap() + l0,
        )?;
        let range = u64::from(rho - BETA) + 1;
        for (i, &(s, bits)) in keys.iter().enumerate() {
            let band = TBand {
                start: u32::try_from(s % range).unwrap(),
                bits,
            };
            p.offer(&Toy, &band, u32::try_from(i).unwrap(), 0)?;
        }
        Ok::<u32, Error>(p.lane_count())
    })
    .unwrap();
    assert!(result.chosen.lanes_used <= l0);
    assert_eq!(result.target_lanes, l0);
}

#[test]
fn terminates_on_a_non_monotone_oracle() {
    let (mut calls, mut toggle) = (0u32, false);
    let oracle = |_rho: u32| -> core::result::Result<u32, Infallible> {
        calls += 1;
        toggle = !toggle;
        Ok(if toggle { 1 } else { 1_000_000 })
    };
    let result = fit_square(10_000, 100, 0.99, BETA, oracle);
    assert!(calls <= 17 + 40, "unbounded oracle calls: {calls}");
    match result {
        Ok(r) => assert!(!r.candidates.is_empty()),
        Err(FitError::NoFeasibleRho { .. }) => {}
        Err(e) => panic!("unexpected error variant: {e}"),
    }
}

#[test]
fn oracle_errors_propagate() {
    let oracle = |_rho: u32| -> core::result::Result<u32, &'static str> { Err("exploded") };
    let err = fit_square(1_000, 100, 0.99, BETA, oracle).unwrap_err();
    assert!(matches!(err, FitError::Oracle("exploded")));
    let err = target_load_no_bump(1_000, 4, 0.99, 0.0025, 8, BETA, oracle).unwrap_err();
    assert!(matches!(err, FitError::Oracle("exploded")));
    // A core error flattens through `From`.
    let e = fit_square(1_000, 100, 0.99, BETA, |_| {
        Err::<u32, _>(Error::unsupported("oracle"))
    })
    .unwrap_err();
    assert_eq!(Error::from(e).kind(), ErrorKind::Unsupported);
}

#[test]
fn invalid_input_is_rejected_without_calling_the_oracle() {
    let never = |_rho: u32| -> core::result::Result<u32, Infallible> {
        panic!("the oracle must not be called for an invalid input");
    };
    assert!(matches!(
        fit_square(0, 100, 0.99, BETA, never).unwrap_err(),
        FitError::InvalidInput { .. }
    ));
    assert!(matches!(
        target_load_no_bump(1_000, 0, 0.99, 0.0025, 8, BETA, never).unwrap_err(),
        FitError::InvalidInput { .. }
    ));
}

#[test]
fn paper_f_shape_first_probe_is_ceil_m_over_l0_load() {
    // m = 10^6, l0 = 4, load = 0.99: rho0 = ceil(10^6 / 3.96) = 252 526.
    let mut first = None;
    let _ = target_load_no_bump(1_000_000, 4, 0.99, 0.0025, 8, 128, |rho| {
        first.get_or_insert(rho);
        Ok::<u32, Infallible>(4)
    })
    .unwrap();
    assert_eq!(first, Some(252_526));
}

#[test]
fn paper_s_target_lanes_at_the_pinned_points() {
    // L* = round(sqrt(m / (fill w))): 66 for w = 235, 33 for w = 918 at m = 10^6, fill 0.99.
    for (w, lstar) in [(235u32, 66u32), (918, 33)] {
        let r = fit_square(1_000_000, w, 0.99, 128, |rho| {
            Ok::<u32, Infallible>(ceil_div_lanes(1_000_000, rho))
        })
        .unwrap();
        assert_eq!(r.target_lanes, lstar, "w = {w}");
    }
}

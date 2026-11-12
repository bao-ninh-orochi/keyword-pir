//! `app:anylane` (the any-lane appendix): two measured statements.
//!
//! 1. **Closed lanes are nearly full.** Under AnyLane (`eta = 4`) on `RibbonLanes<u128>`, the lanes
//!    that are no longer the newest hold almost `rho` bands. LanePIR measures a closed-lane fill of
//!    98.7 to 99.3 percent at `beta = 128` (about 99.2 percent at paper scale), so the claim test
//!    asserts a mean of at least 98.5 percent at test scale (D80 (8)); the paper's "above 99 percent"
//!    needs the qualifier "at paper scale" (reported to the author).
//! 2. **A Ribbon's expansion does not grow as the array shrinks** (App. C, third reason for a Ribbon
//!    per lane): the single-lane Ribbon at `beta = 128` needs a mean `e` that does not fall as `m`
//!    falls from `2^14` to `2^10` (it rises with `m`, `ribbon_expansion_does_not_grow_as_the_array_shrinks`).
//! 3. **BFF expansion grows as the array shrinks.** This half lives in the bff crate
//!    (`keyword-pir-bff/tests/expansion_trend.rs`): plugin crates do not depend on each other (D86 keeps
//!    the claim page here, the test where the type is).
use keyword_pir_core::lane::{LaneStructure, Offer, PlacementPolicy, Placer};
use keyword_pir_core::*;
use keyword_pir_ribbon::RibbonLanes;

/// Per-lane fill of the closed lanes (all but the newest) of an AnyLane run.
fn closed_lane_fills(rho: u32, m: u32, seed: u64) -> (Vec<f64>, u32) {
    let s = RibbonLanes::<u128>::new();
    let pp = s.derive_public(&Seed::from_u64(seed));
    let mut p = Placer::new(&s, PlacementPolicy::AnyLane { eta: 4, l0: 0 }, rho, m + 1).unwrap();
    for i in 0..m {
        let band = s.band(&pp, rho, &u64::from(i).to_le_bytes());
        assert!(matches!(
            p.offer(&s, &band, i, 0).unwrap(),
            Offer::Placed { .. }
        ));
    }
    let lanes = p.lane_count();
    let placement = p.finish();
    let fills = placement.lanes[..placement.lanes.len() - 1]
        .iter()
        .map(|ids| ids.len() as f64 / f64::from(rho))
        .collect();
    (fills, lanes)
}

#[test]
fn closed_lanes_fill_to_at_least_98_5_percent_at_test_scale() {
    let mut all = Vec::new();
    for (rho, m, seed) in [
        (2048u32, 1u32 << 16, 1u64),
        (2048, 1 << 16, 2),
        (4096, 1 << 17, 3),
    ] {
        let (fills, lanes) = closed_lane_fills(rho, m, seed);
        assert!(fills.len() >= 16, "{} closed lanes", fills.len());
        let mean = fills.iter().sum::<f64>() / fills.len() as f64;
        let min = fills.iter().cloned().fold(1.0, f64::min);
        assert!(
            mean >= 0.985,
            "rho {rho} m {m}: mean closed-lane fill {mean}"
        );
        assert!(min >= 0.95, "rho {rho} m {m}: least closed-lane fill {min}");
        // Expansion rho L / m is the inverse fill plus the one partly filled newest lane.
        let e = f64::from(rho) * f64::from(lanes) / f64::from(m);
        assert!(e <= 1.0 / 0.985 + 1.0 / fills.len() as f64, "expansion {e}");
        all.extend(fills);
    }
    let mean = all.iter().sum::<f64>() / all.len() as f64;
    assert!(mean >= 0.985, "overall mean {mean}");
}

/// The least `rho` (to within `rho / 400`) at which the `Single` placer places `m` keys on
/// `RibbonLanes<u128>`, by bisection between `m` and `1.25 m`; a feasible `hi` is kept throughout.
fn least_rho(m: u32, seed: u64) -> u32 {
    let s = RibbonLanes::<u128>::new();
    let pp = s.derive_public(&Seed::from_u64(seed));
    let fits = |rho: u32| -> bool {
        let mut p = Placer::new(&s, PlacementPolicy::Single, rho, 1).unwrap();
        (0..m).all(|i| {
            let band = s.band(&pp, rho, &u64::from(i).to_le_bytes());
            matches!(p.offer(&s, &band, i, 0).unwrap(), Offer::Placed { .. })
        })
    };
    let (mut lo, mut hi) = (m, m + m / 4);
    assert!(fits(hi), "m {m} seed {seed}: no fit at 1.25 m");
    while hi - lo > (hi / 400).max(1) {
        let mid = lo + (hi - lo) / 2;
        if fits(mid) {
            hi = mid;
        } else {
            lo = mid;
        }
    }
    hi
}

/// App. C: "the expansion of a Ribbon does not grow as the array shrinks". The mean least expansion
/// `e = rho / m` of the single-lane Ribbon (`beta = 128`) over eight seeds does not fall as `m` rises
/// from `2^10` through `2^12` to `2^14`; it rises slightly, so a smaller array never needs more.
#[test]
fn ribbon_expansion_does_not_grow_as_the_array_shrinks() {
    const SEEDS: u64 = 8;
    const TOL: f64 = 0.01;
    let mean_e = |m: u32| -> f64 {
        (0..SEEDS)
            .map(|seed| f64::from(least_rho(m, 100 * u64::from(m) + seed)) / f64::from(m))
            .sum::<f64>()
            / SEEDS as f64
    };
    let es: Vec<f64> = [1u32 << 10, 1 << 12, 1 << 14]
        .into_iter()
        .map(mean_e)
        .collect();
    eprintln!("mean least expansion at m = 2^10, 2^12, 2^14: {es:?}");
    for w in es.windows(2) {
        assert!(
            w[0] <= w[1] + TOL,
            "the expansion grew as the array shrank: {es:?}"
        );
    }
    // Sanity: a single Ribbon at beta = 128 needs a few percent, not tens (paper: about 1.037 default).
    assert!(es.iter().all(|&e| (1.0..1.06).contains(&e)), "{es:?}");
}

//! `fig:expansion` (expansion of the placements), part 1, the design's ordering check (D94 (3)): at `m = 2^14` and `L` lanes, the any-lane placement
//! needs no more rows than the hash-lane placement, `e_any <= e_hash` with `e = rho L / m`, for
//! `L >= 4` on five seeds; at `L = 1` there is no choice and the two coincide.
//!
//! Both are `LanePlacement<RibbonLanes<u128>>` with `rho` fitted by `TargetLoadNoBump` for `L` lanes:
//! AnyLane starts with `l0 = L` lanes and a window of `eta = L` (a window shorter than `l0` never reaches the
//! oldest pre-opened lanes, which then stay empty and force extra lanes) and must not open another; HashLane has `L` lanes
//! and one attempt per key, so its `rho` must also absorb the imbalance of the public hash.
use keyword_pir_compose::LanePlacement;
use keyword_pir_core::lane::{LaneStructure, Offer, PlacementPolicy, Placer, RhoPolicy};
use keyword_pir_core::*;
use keyword_pir_ribbon::RibbonLanes;
use keyword_pir_testkit::*;

fn rho_policy() -> RhoPolicy {
    RhoPolicy::TargetLoadNoBump {
        load: 0.95,
        step: 0.01,
        max_retries: 30,
    }
}

/// `e = rho L / m` of a built placement.
fn expansion<A: LinearAdapter>(a: &A, kv: &SyntheticKv, m: usize, seed: u64) -> f64 {
    let codec = PayloadCodec::new(8, 1, PlainSpace::pow2(8).unwrap()).unwrap();
    let e = a
        .encode(kv, &codec, &mut BuildCtx::new(Seed::from_u64(seed)))
        .unwrap();
    let g = a.geometry(&e.public);
    f64::from(g.rows) * f64::from(g.lanes) / m as f64
}

fn any(lanes: u32) -> LanePlacement<RibbonLanes<u128>> {
    LanePlacement::any_lane(RibbonLanes::<u128>::new(), lanes, lanes, rho_policy())
        .unwrap()
        .with_fingerprint_bits(8)
        .unwrap()
}

fn hash(lanes: u32) -> LanePlacement<RibbonLanes<u128>> {
    LanePlacement::hash_lane(RibbonLanes::<u128>::new(), lanes, rho_policy())
        .unwrap()
        .with_fingerprint_bits(8)
        .unwrap()
        .with_max_attempts(21)
        .unwrap()
}

fn any_never_above_hash(m: usize, lane_counts: &[u32]) {
    for &lanes in lane_counts {
        for seed in 0..5u64 {
            let kv = SyntheticKv::new(m, 1, &format!("fig-expansion-{m}-{lanes}-{seed}"));
            let e_any = expansion(&any(lanes), &kv, m, seed);
            let e_hash = expansion(&hash(lanes), &kv, m, seed);
            assert!(
                e_any <= e_hash,
                "m = {m} L = {lanes} seed {seed}: any-lane e = {e_any} > hash-lane e = {e_hash}"
            );
            assert!(e_any >= 1.0 && e_hash >= 1.0);
        }
    }
}

fn coincide_at_one_lane(m: usize) {
    for seed in 0..5u64 {
        let kv = SyntheticKv::new(m, 1, &format!("fig-expansion-{m}-1-{seed}"));
        assert_eq!(
            expansion(&any(1), &kv, m, seed),
            expansion(&hash(1), &kv, m, seed),
            "seed {seed}"
        );
    }
}

#[test]
fn any_lane_needs_no_more_rows_than_hash_lane_for_four_or_more_lanes_small() {
    any_never_above_hash(1 << 12, &[4, 16]);
}

#[test]
fn the_two_coincide_at_one_lane_small() {
    coincide_at_one_lane(1 << 12);
}

/// The design's `m = 2^14` point (D94 (3); about 85 s: the any-lane fit costs seconds per build). Run with `--ignored`.
#[test]
#[ignore = "heavy: about 85 s"]
fn any_lane_needs_no_more_rows_than_hash_lane_for_four_or_more_lanes() {
    any_never_above_hash(1 << 14, &[4, 16]);
}

#[test]
#[ignore = "heavy: about 15 s"]
fn the_two_coincide_at_one_lane() {
    coincide_at_one_lane(1 << 14);
}

// ---------------------------------------------------------------------------------------------
// Part 2: the paper's configuration (#66). The figure fits `m` keys with `beta = 128` and `eta = 4`
// by the study's search: `AnyLane { eta = 4, l0 = 0 }` that may open at most `L` lanes, against
// `HashLane { L }`, at the least `rho` that fits, `e = lanes_used * rho / m`. The paper's values
// (about 1.009 to 1.013 any-lane, 1.03 to 1.05 hashed, from four lanes on) are at `m = 10^6`.

#[derive(Clone, Copy, PartialEq)]
enum Variant {
    Any,
    Hash,
}

/// `e = lanes_used * rho / m` at the least `rho` (to within `rho / 400`) at which `m` keys fit in
/// `lanes` lanes under the paper's placement, by bisection between the per-lane load and `1.25` times it.
fn least_expansion(variant: Variant, m: u32, lanes: u32, seed: u64) -> f64 {
    let s = RibbonLanes::<u128>::new();
    let pp = s.derive_public(&Seed::from_u64(seed));
    let policy = match variant {
        Variant::Any => PlacementPolicy::AnyLane { eta: 4, l0: 0 },
        Variant::Hash => PlacementPolicy::HashLane { lanes },
    };
    // `lanes_used` at `rho`, or `None` if the placement is infeasible.
    let place = |rho: u32| -> Option<u32> {
        let mut p = Placer::new(&s, policy, rho, m + 1).unwrap();
        for i in 0..m {
            let key = u64::from(i).to_le_bytes();
            let item = s.item(&pp, rho, &key);
            let lane = if variant == Variant::Hash {
                s.lane_hash(&pp, &key, lanes)
            } else {
                0
            };
            match p.offer(&s, &item, i, lane).unwrap() {
                Offer::Unplaced { .. } => return None,
                Offer::Placed { .. } if p.lane_count() > lanes => return None,
                Offer::Placed { .. } => {}
            }
        }
        Some(p.lane_count())
    };
    let per_lane = m.div_ceil(lanes).max(128);
    let (mut lo, mut hi) = (per_lane - 1, per_lane + per_lane / 5);
    assert!(place(hi).is_some(), "no fit at 1.2 x the per-lane load");
    while hi - lo > (hi / 400).max(1) {
        let mid = lo + (hi - lo) / 2;
        if place(mid).is_some() {
            hi = mid;
        } else {
            lo = mid;
        }
    }
    let used = place(hi).unwrap();
    f64::from(used) * f64::from(hi) / f64::from(m)
}

fn paper_config(m: u32, lane_counts: &[u32], seeds: u64) -> Vec<(u32, f64, f64)> {
    lane_counts
        .iter()
        .map(|&lanes| {
            let mean = |v: Variant| {
                (0..seeds)
                    .map(|seed| least_expansion(v, m, lanes, 1000 * u64::from(lanes) + seed))
                    .sum::<f64>()
                    / seeds as f64
            };
            (lanes, mean(Variant::Any), mean(Variant::Hash))
        })
        .collect()
}

/// The paper's claim at test scale (`m = 2^14`, `L` in 4 and 16, three seeds; about 7 s): the chosen
/// lane keeps `e` at most 1.02 (measured 1.008 and 1.011, the paper has 1.009 to 1.013 at
/// `m = 10^6`) and the hashed lane needs at least 0.01 more (measured 1.024 and 1.059 here against 1.03 to
/// 1.05 in the paper). The thresholds are the claim's, not fitted to the measurement.
#[test]
fn paper_configuration_chosen_lane_is_near_one_and_hashed_lane_is_worse_small() {
    for (lanes, e_any, e_hash) in paper_config(1 << 14, &[4, 16], 3) {
        assert!(e_any <= 1.02, "L = {lanes}: any-lane e = {e_any}");
        assert!(
            e_hash - e_any >= 0.01,
            "L = {lanes}: any-lane e = {e_any}, hash-lane e = {e_hash}"
        );
    }
}

/// The paper-scale variant: `m = 2^20` (about the figure's `10^6`), `L` in 4, 16 and 66, five seeds. Heavy
/// (minutes in a release build); run with `--ignored`.
#[test]
#[ignore = "heavy: paper scale, minutes"]
fn paper_configuration_chosen_lane_is_near_one_and_hashed_lane_is_worse() {
    for (lanes, e_any, e_hash) in paper_config(1 << 20, &[4, 16, 66], 5) {
        // the means, for `docs/data/fig_expansion.keyword-pir.csv` (`-- --nocapture` shows them)
        println!("ROW any-lane,{lanes},5,{},{e_any:.6}", 1u32 << 20);
        println!("ROW hash-lane,{lanes},5,{},{e_hash:.6}", 1u32 << 20);
        assert!(e_any <= 1.02, "L = {lanes}: any-lane e = {e_any}");
        assert!(
            e_hash - e_any >= 0.01,
            "L = {lanes}: any-lane e = {e_any}, hash-lane e = {e_hash}"
        );
    }
}

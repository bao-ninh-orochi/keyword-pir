//! `fig:expansion` (expansion of the placements): at `m = 2^14` and `L` lanes, the any-lane placement
//! needs no more rows than the hash-lane placement, `e_any <= e_hash` with `e = rho L / m`, for
//! `L >= 4` on five seeds; at `L = 1` there is no choice and the two coincide.
//!
//! Both are `LanePlacement<RibbonLanes<u128>>` with `rho` fitted by `TargetLoadNoBump` for `L` lanes:
//! AnyLane starts with `l0 = L` lanes and a window of `eta = L` (a window shorter than `l0` never reaches the
//! oldest pre-opened lanes, which then stay empty and force extra lanes) and must not open another; HashLane has `L` lanes
//! and one attempt per key, so its `rho` must also absorb the imbalance of the public hash.
use keyword_pir_compose::LanePlacement;
use keyword_pir_core::lane::RhoPolicy;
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
        .with_max_reseeds(20)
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

/// The paper point `m = 2^14` (about 85 s: the any-lane fit costs seconds per build). Run with `--ignored`.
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

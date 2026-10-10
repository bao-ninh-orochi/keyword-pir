// PORTED-FROM: LanePIR crates/lanepir-ribbon/tests/placement.rs @ 13b6a5a4cc3f17970893baf998638be9bd0509ad (Apache-2.0)
// Changed: the placement-policy tests of `placement.rs` (unit) and `tests/placement.rs` run against the in-core toy band structure (32-bit band, `common/mod.rs`) through `Placer<Toy>`; `RibbonError` assertions become `ErrorKind` assertions; `offer_rejects_shape_mismatch_against_placer_rho` is dropped with the dropped shape check; the width-generic `setup_never_fails_*` proptests live in the ribbon crate (they need the real band algebra).

//! Placer policy semantics: at most `eta` tests per key, the full-lane skip, the window of the
//! `eta` newest lane positions (D80 (1)), the cross-check invariants between the windowed and
//! first-fit engines, and the paper-table `tests_total` statistic.
mod common;

use common::{BETA, Toy, filler, oracle_insert, random_band, rng};
use keyword_pir_core::lane::{Offer, PlacementPolicy, Placer};
use keyword_pir_core::{ErrorKind, Result};
use std::collections::{HashMap, HashSet};

fn kind<T>(r: Result<T>) -> ErrorKind {
    match r {
        Ok(_) => panic!("expected an error"),
        Err(e) => e.kind(),
    }
}

const ANY4: PlacementPolicy = PlacementPolicy::AnyLane { eta: 4, l0: 0 };

#[test]
fn single_behaves_like_first_fit_with_cap_one() {
    let rho = 64u32;
    let mut a = Placer::new(&Toy, PlacementPolicy::Single, rho, 1).unwrap();
    let mut b = Placer::new(&Toy, PlacementPolicy::FirstFit { cap: Some(1) }, rho, 1).unwrap();
    let mut r = rng(1);
    for id in 0..200u32 {
        let band = random_band(&mut r, rho);
        assert_eq!(
            a.offer(&Toy, &band, id, 0).unwrap(),
            b.offer(&Toy, &band, id, 0).unwrap()
        );
    }
    assert_eq!(a.lanes(), b.lanes());
    assert_eq!(a.finish(), b.finish());
}

#[test]
fn new_rejects_zero_eta_zero_rho_and_rho_below_min_rows() {
    let any0 = PlacementPolicy::AnyLane { eta: 0, l0: 0 };
    assert_eq!(
        kind(Placer::new(&Toy, any0, 64, 100)),
        ErrorKind::InvalidParams
    );
    assert_eq!(
        kind(Placer::new(&Toy, PlacementPolicy::Single, 0, 10)),
        ErrorKind::InvalidParams
    );
    assert_eq!(
        kind(Placer::new(&Toy, PlacementPolicy::Single, BETA - 1, 10)),
        ErrorKind::InvalidParams
    );
    assert!(Placer::new(&Toy, PlacementPolicy::Single, BETA, 10).is_ok());
    assert_eq!(
        kind(Placer::new(
            &Toy,
            PlacementPolicy::HashLane { lanes: 0 },
            64,
            10
        )),
        ErrorKind::InvalidParams
    );
    assert_eq!(
        kind(Placer::new(
            &Toy,
            PlacementPolicy::FirstFit { cap: Some(0) },
            64,
            10
        )),
        ErrorKind::InvalidParams
    );
}

#[test]
fn new_opens_the_right_number_of_lanes_up_front() {
    let any = PlacementPolicy::AnyLane { eta: 4, l0: 3 };
    assert_eq!(Placer::new(&Toy, any, 64, 100).unwrap().lane_count(), 3);
    let p = Placer::new(&Toy, PlacementPolicy::FirstFit { cap: Some(5) }, 64, 100).unwrap();
    assert_eq!(p.lane_count(), 5);
    let p = Placer::new(&Toy, PlacementPolicy::FirstFit { cap: None }, 64, 100).unwrap();
    assert_eq!(p.lane_count(), 0);
    let p = Placer::new(&Toy, PlacementPolicy::HashLane { lanes: 7 }, 64, 100).unwrap();
    assert_eq!(p.lane_count(), 7);
    let p = Placer::new(&Toy, PlacementPolicy::Single, 64, 1).unwrap();
    assert_eq!(p.lane_count(), 1);
    assert_eq!(p.rho(), 64);
    assert_eq!(p.policy(), PlacementPolicy::Single);
}

#[test]
fn new_rejects_opened_over_max_lanes() {
    assert_eq!(
        kind(Placer::new(
            &Toy,
            PlacementPolicy::FirstFit { cap: Some(5) },
            64,
            3
        )),
        ErrorKind::TooLarge
    );
    assert_eq!(
        kind(Placer::new(&Toy, PlacementPolicy::Single, 64, 0)),
        ErrorKind::TooLarge
    );
}

#[test]
fn any_lane_opens_lane_zero_for_the_first_key() {
    let mut p = Placer::new(&Toy, ANY4, 64, 100).unwrap();
    let band = common::TBand { start: 0, bits: 1 };
    let offer = p.offer(&Toy, &band, 0, 0).unwrap();
    assert_eq!(
        offer,
        Offer::Placed {
            lane: 0,
            walks: 0,
            skips: 0,
            opened: true
        }
    );
    assert_eq!(p.lane_count(), 1);
    assert_eq!(p.stats().lanes_opened, 1);
    assert_eq!(p.stats().tests_total, 1); // walks (0) + opened (1)
}

#[test]
fn first_fit_capped_reports_unplaced_without_opening() {
    let mut p = Placer::new(&Toy, PlacementPolicy::FirstFit { cap: Some(1) }, BETA, 10).unwrap();
    let mut r = rng(1);
    let mut id = 0u32;
    // Fill lane 0 completely, then one more key must be unplaced.
    loop {
        let band = random_band(&mut r, BETA);
        let offer = p.offer(&Toy, &band, id, 0).unwrap();
        id += 1;
        if keyword_pir_core::lane::LaneStructure::is_full(&Toy, &p.lanes()[0]) {
            break;
        }
        assert!(matches!(
            offer,
            Offer::Placed { lane: 0, .. } | Offer::Unplaced { .. }
        ));
    }
    let band = random_band(&mut r, BETA);
    assert!(matches!(
        p.offer(&Toy, &band, id, 0).unwrap(),
        Offer::Unplaced { .. }
    ));
    assert_eq!(p.lane_count(), 1); // never opens a second lane
}

#[test]
fn hash_lane_rejects_out_of_range_public_lane() {
    let mut p = Placer::new(&Toy, PlacementPolicy::HashLane { lanes: 4 }, 64, 10).unwrap();
    let band = common::TBand { start: 0, bits: 1 };
    assert_eq!(kind(p.offer(&Toy, &band, 0, 4)), ErrorKind::IndexOutOfRange);
    // The failed offer is not counted.
    assert_eq!(p.stats().keys, 0);
}

#[test]
fn hash_lane_makes_exactly_one_attempt() {
    let mut p = Placer::new(&Toy, PlacementPolicy::HashLane { lanes: 2 }, 64, 10).unwrap();
    let b1 = common::TBand {
        start: 0,
        bits: 0b0011,
    };
    assert!(matches!(
        p.offer(&Toy, &b1, 0, 0).unwrap(),
        Offer::Placed {
            lane: 0,
            walks: 1,
            ..
        }
    ));
    // The identical band at the same lane reduces to zero against its own pivot: unplaced after
    // exactly one attempt, never retried at the other lane.
    assert_eq!(
        p.offer(&Toy, &b1, 1, 0).unwrap(),
        Offer::Unplaced { walks: 1, skips: 0 }
    );
    assert_eq!(p.lane_count(), 2);
}

#[test]
fn placement_beyond_max_lanes_hits_the_lane_limit() {
    // eta = 1, max_lanes = 1: the moment lane 0 rejects (or is full), opening lane 1 is the only
    // option, and that must hit the cap.
    let mut p = Placer::new(&Toy, PlacementPolicy::AnyLane { eta: 1, l0: 0 }, BETA, 1).unwrap();
    let mut r = rng(2);
    for id in 0..10_000u32 {
        let band = random_band(&mut r, BETA);
        if let Err(e) = p.offer(&Toy, &band, id, 0) {
            assert_eq!(e.kind(), ErrorKind::TooLarge);
            return;
        }
    }
    panic!("expected a lane-limit error well before 10 000 keys");
}

#[test]
fn finish_drops_the_lanes_but_keeps_ids_and_stats() {
    let mut p = Placer::new(&Toy, PlacementPolicy::AnyLane { eta: 4, l0: 1 }, 64, 10).unwrap();
    let b1 = common::TBand { start: 0, bits: 1 };
    let b2 = common::TBand { start: 1, bits: 1 };
    p.offer(&Toy, &b1, 10, 0).unwrap();
    p.offer(&Toy, &b2, 11, 0).unwrap();
    let stats_before = p.stats().clone();
    let placement = p.finish();
    assert_eq!(placement.rho, 64);
    assert_eq!(placement.lanes, vec![vec![10, 11]]);
    assert_eq!(placement.stats, stats_before);
}

#[test]
fn window_is_the_eta_newest_positions_and_a_full_lane_keeps_its_slot() {
    // D80 (1): full lanes inside the window are skipped; they still occupy a window slot.
    let any = |eta| PlacementPolicy::AnyLane { eta, l0: 3 };
    for (eta, expect) in [
        (
            2u32,
            Offer::Placed {
                lane: 1,
                walks: 1,
                skips: 1,
                opened: false,
            },
        ),
        (
            1,
            Offer::Placed {
                lane: 3,
                walks: 0,
                skips: 1,
                opened: true,
            },
        ),
    ] {
        let mut p = Placer::new(&Toy, any(eta), BETA, 100).unwrap();
        // The newest lane (2) takes the first BETA fillers and becomes full.
        for i in 0..BETA {
            let o = p.offer(&Toy, &filler(i), i, 0).unwrap();
            assert!(
                matches!(o, Offer::Placed { lane: 2, .. }),
                "filler {i}: {o:?}"
            );
        }
        assert_eq!(
            p.offer(&Toy, &filler(0), 99, 0).unwrap(),
            expect,
            "eta {eta}"
        );
    }
}

#[test]
fn at_most_eta_walks_per_key() {
    for eta in [1u32, 2, 4, 5] {
        let rho = 128u32;
        let mut p = Placer::new(&Toy, PlacementPolicy::AnyLane { eta, l0: 0 }, rho, 2_000).unwrap();
        let mut r = rng(42);
        for id in 0..1_500u32 {
            let band = random_band(&mut r, rho);
            let walks = match p.offer(&Toy, &band, id, 0).unwrap() {
                Offer::Placed { walks, .. } | Offer::Unplaced { walks, .. } => walks,
            };
            assert!(
                walks <= eta,
                "walks = {walks} exceeded eta = {eta} at key {id}"
            );
        }
        assert!(p.stats().max_walks_per_key <= eta);
    }
}

#[test]
fn full_lane_is_skipped_without_a_walk() {
    // rho == beta: every band spans the whole lane (start is forced to 0). `Single` retries the
    // one lane on every offer, unlike AnyLane with eta = 1.
    let mut p = Placer::new(&Toy, PlacementPolicy::Single, BETA, 1).unwrap();
    let mut r = rng(7);
    let mut id = 0u32;
    loop {
        let band = random_band(&mut r, BETA);
        p.offer(&Toy, &band, id, 0).unwrap();
        id += 1;
        if keyword_pir_core::lane::LaneStructure::is_full(&Toy, &p.lanes()[0]) {
            break;
        }
    }
    let walks_before = p.stats().walks;
    let skips_before = p.stats().full_skips;
    let band = random_band(&mut r, BETA);
    let offer = p.offer(&Toy, &band, id, 0).unwrap();
    assert_eq!(
        p.stats().walks,
        walks_before,
        "a full lane contributes no walk"
    );
    assert!(p.stats().full_skips > skips_before);
    assert_eq!(offer, Offer::Unplaced { walks: 0, skips: 1 });
}

#[test]
fn capped_unplaced_set_equals_open_ended_overflow() {
    let rho = 64u32;
    let l = 3u32;
    let mut capped = Placer::new(&Toy, PlacementPolicy::FirstFit { cap: Some(l) }, rho, l).unwrap();
    let mut open = Placer::new(&Toy, PlacementPolicy::FirstFit { cap: None }, rho, 10_000).unwrap();
    let mut r = rng(11);
    let (mut capped_unplaced, mut open_overflow) = (HashSet::new(), HashSet::new());
    for id in 0..2_000u32 {
        let band = random_band(&mut r, rho);
        match capped.offer(&Toy, &band, id, 0).unwrap() {
            Offer::Unplaced { .. } => {
                capped_unplaced.insert(id);
            }
            Offer::Placed { lane, .. } => assert!(lane < l),
        }
        if let Offer::Placed { lane, .. } = open.offer(&Toy, &band, id, 0).unwrap() {
            if lane >= l {
                open_overflow.insert(id);
            }
        }
        for j in 0..l as usize {
            match open.lanes().get(j) {
                Some(o) => assert_eq!(&capped.lanes()[j], o, "lane {j} diverged at key {id}"),
                None => assert_eq!(capped.lanes()[j].count, 0, "lane {j} not yet opened"),
            }
        }
        assert_eq!(capped_unplaced, open_overflow, "sets diverged at key {id}");
    }
    assert!(
        !capped_unplaced.is_empty(),
        "reachability: overflow must occur"
    );
}

#[test]
fn any_lane_window_l_equals_capped_first_fit_until_first_bump() {
    let rho = BETA; // small capacity forces a bump quickly
    let l0 = 4u32;
    let mut any = Placer::new(&Toy, PlacementPolicy::AnyLane { eta: l0, l0 }, rho, 10_000).unwrap();
    let mut capped =
        Placer::new(&Toy, PlacementPolicy::FirstFit { cap: Some(l0) }, rho, l0).unwrap();
    let mut r = rng(3);
    let (mut bump_any, mut bump_capped) = (None, None);
    for id in 0..3_000u32 {
        if bump_any.is_some() && bump_capped.is_some() {
            break;
        }
        let still_matching = bump_any.is_none() && bump_capped.is_none();
        let band = random_band(&mut r, rho);
        let any_offer = any.offer(&Toy, &band, id, 0).unwrap();
        let capped_offer = capped.offer(&Toy, &band, id, 0).unwrap();
        if matches!(any_offer, Offer::Placed { opened: true, .. }) && bump_any.is_none() {
            bump_any = Some(id);
        }
        if matches!(capped_offer, Offer::Unplaced { .. }) && bump_capped.is_none() {
            bump_capped = Some(id);
        }
        if still_matching && bump_any.is_none() && bump_capped.is_none() {
            // Relabelled (j to l0 - 1 - j) lane contents match exactly.
            for j in 0..l0 as usize {
                assert_eq!(
                    any.lanes()[j],
                    capped.lanes()[(l0 as usize) - 1 - j],
                    "lane {j} (relabelled) diverged at key {id}"
                );
            }
        }
    }
    assert!(
        bump_any.is_some() && bump_capped.is_some(),
        "both engines must bump"
    );
    assert_eq!(bump_any, bump_capped);
}

#[test]
fn hash_lane_single_attempt_at_the_public_lane() {
    let lanes = 3u32;
    let mut p = Placer::new(&Toy, PlacementPolicy::HashLane { lanes }, 64, lanes).unwrap();
    let b1 = common::TBand {
        start: 0,
        bits: 0b0011,
    };
    assert_eq!(
        p.offer(&Toy, &b1, 0, 1).unwrap(),
        Offer::Placed {
            lane: 1,
            walks: 1,
            skips: 0,
            opened: false
        }
    );
    assert_eq!(
        p.offer(&Toy, &b1, 1, 1).unwrap(),
        Offer::Unplaced { walks: 1, skips: 0 }
    );
    assert_eq!(p.lane_count(), lanes, "HashLane never opens a lane");
    assert_eq!(
        kind(p.offer(&Toy, &b1, 2, lanes)),
        ErrorKind::IndexOutOfRange
    );
}

#[test]
fn hash_lane_full_target_is_unplaced_without_a_walk() {
    let mut p = Placer::new(&Toy, PlacementPolicy::HashLane { lanes: 1 }, BETA, 1).unwrap();
    let mut r = rng(5);
    let mut id = 0u32;
    loop {
        let band = random_band(&mut r, BETA);
        p.offer(&Toy, &band, id, 0).unwrap();
        id += 1;
        if keyword_pir_core::lane::LaneStructure::is_full(&Toy, &p.lanes()[0]) {
            break;
        }
    }
    let band = random_band(&mut r, BETA);
    assert_eq!(
        p.offer(&Toy, &band, id, 0).unwrap(),
        Offer::Unplaced { walks: 0, skips: 1 }
    );
}

#[test]
fn placement_is_deterministic() {
    let rho = 64u32;
    let policy = PlacementPolicy::AnyLane { eta: 4, l0: 2 };
    let mut r = rng(99);
    let bands: Vec<_> = (0..500).map(|_| random_band(&mut r, rho)).collect();
    let run = |bands: &[common::TBand]| {
        let mut p = Placer::new(&Toy, policy, rho, 1_000).unwrap();
        for (id, b) in bands.iter().enumerate() {
            p.offer(&Toy, b, u32::try_from(id).unwrap(), 0).unwrap();
        }
        p.finish()
    };
    assert_eq!(run(&bands), run(&bands));
}

#[test]
fn rejected_inserts_leave_the_lanes_unchanged_through_the_placer() {
    // Under Single, every Unplaced offer was a rejection: the lane must equal its pre-offer clone.
    let rho = 32u32;
    let mut p = Placer::new(&Toy, PlacementPolicy::Single, rho, 1).unwrap();
    let mut r = rng(17);
    let mut rejections = 0;
    for id in 0..10_000u32 {
        let before = p.lanes()[0].clone();
        let band = random_band(&mut r, rho);
        if let Offer::Unplaced { walks, .. } = p.offer(&Toy, &band, id, 0).unwrap() {
            if walks > 0 {
                rejections += 1;
                assert_eq!(p.lanes()[0], before);
            }
        }
    }
    assert!(rejections > 0, "reachability: some offer must be rejected");
}

/// A literal port of the original simulation's `windowed_run` per-key `tries`.
fn python_windowed_tries(rho: u32, window: u32, offers: &[common::TBand]) -> Vec<u32> {
    let mut lanes: Vec<HashMap<u32, u32>> = Vec::new();
    let mut counts: Vec<u32> = Vec::new();
    let mut tries = Vec::with_capacity(offers.len());
    for b in offers {
        let (mut placed, mut t) = (false, 0u32);
        let l = u32::try_from(lanes.len()).unwrap();
        let lo = l.saturating_sub(window);
        for j in (lo..l).rev() {
            if counts[j as usize] >= rho {
                continue;
            }
            t += 1;
            if oracle_insert(&mut lanes[j as usize], b.start, b.bits) {
                counts[j as usize] += 1;
                placed = true;
                break;
            }
        }
        if !placed {
            let mut new_lane = HashMap::new();
            oracle_insert(&mut new_lane, b.start, b.bits);
            lanes.push(new_lane);
            counts.push(1);
            t += 1;
        }
        tries.push(t);
    }
    tries
}

#[test]
fn tests_statistic_matches_the_original_simulation_definition() {
    let rho = 48u32;
    let window = 4u32;
    let mut r = rng(21);
    let offers: Vec<_> = (0..800).map(|_| random_band(&mut r, rho)).collect();
    let expected = python_windowed_tries(rho, window, &offers);

    let mut p = Placer::new(
        &Toy,
        PlacementPolicy::AnyLane { eta: window, l0: 0 },
        rho,
        10_000,
    )
    .unwrap();
    let mut actual = Vec::new();
    for (id, b) in offers.iter().enumerate() {
        let (walks, opened) = match p.offer(&Toy, b, u32::try_from(id).unwrap(), 0).unwrap() {
            Offer::Placed { walks, opened, .. } => (walks, opened),
            Offer::Unplaced { walks, .. } => (walks, false),
        };
        actual.push(walks + u32::from(opened));
    }
    assert_eq!(
        actual, expected,
        "per-key tests must match the original simulation"
    );
    assert_eq!(
        p.stats().tests_total,
        expected.iter().map(|&t| u64::from(t)).sum::<u64>()
    );
    let mut hist: Vec<u64> = Vec::new();
    for &t in &expected {
        let idx = t as usize;
        if idx >= hist.len() {
            hist.resize(idx + 1, 0);
        }
        hist[idx] += 1;
    }
    assert_eq!(p.stats().tests_hist, hist);
}

#[test]
fn stats_account_for_every_offer() {
    let rho = 48u32;
    let mut p = Placer::new(&Toy, ANY4, rho, 10_000).unwrap();
    let mut r = rng(8);
    for id in 0..600u32 {
        let band = random_band(&mut r, rho);
        p.offer(&Toy, &band, id, 0).unwrap();
    }
    let st = p.stats().clone();
    assert_eq!((st.keys, st.placed, st.unplaced), (600, 600, 0));
    assert_eq!(st.tests_hist.iter().sum::<u64>(), st.keys);
    assert_eq!(st.tests_total, st.walks + st.lanes_opened);
    let placement = p.finish();
    assert_eq!(placement.lanes.iter().map(Vec::len).sum::<usize>(), 600);
    assert!(placement.lanes.iter().all(|l| l.len() <= rho as usize));
}

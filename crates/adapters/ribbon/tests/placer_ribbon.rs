// PORTED-FROM: LanePIR crates/lanepir-ribbon/tests/placement.rs @ 13b6a5a4cc3f17970893baf998638be9bd0509ad (Apache-2.0)
// Changed: only the width-generic `setup_never_fails_any_lane_*` proptests and the real-algebra fit check of `tests/fit.rs` are carried here, running `RibbonLanes<W>` through core's `Placer`; the policy-logic tests live in core (`tests/lane_placer.rs`, `tests/lane_fit.rs`).

//! The real band algebra under the generic placer: `AnyLane` never fails to place a key at any
//! width (the any-lane claim `setup_never_fails`, carried towards `prop:anylane`), and the rho fit
//! finds a boundary with a `Placer<RibbonLanes<u32>>` oracle.
use keyword_pir_core::lane::{LaneStructure, Offer, PlacementPolicy, Placer, fit_square};
use keyword_pir_core::rand_core::{Rng, SeedableRng};
use keyword_pir_core::{Error, Seed};
use keyword_pir_ribbon::band::Band;
use keyword_pir_ribbon::lanes::RibbonLanes;
use keyword_pir_ribbon::word::{BandWord, U256};
use proptest::prelude::*;

/// The proptest config of this crate's tests: a fixed ChaCha seed and no persistence file, so every run (and every
/// CI run) draws the same cases and a failure reproduces (`docs/testing.md`). Change the seed only on purpose.
fn fixed(cases: u32) -> ProptestConfig {
    ProptestConfig {
        cases,
        rng_algorithm: proptest::test_runner::RngAlgorithm::ChaCha,
        rng_seed: proptest::test_runner::RngSeed::Fixed(0x6b77_7069_7231),
        failure_persistence: None,
        ..ProptestConfig::default()
    }
}
use rand_chacha::ChaCha20Rng;

/// A fresh valid band for `rho` rows, drawn like the Python studies.
fn random_band<W: BandWord>(rng: &mut impl Rng, rho: u32) -> Band<W> {
    let beta = W::BITS;
    let range = u64::from(rho - beta) + 1;
    let start = u32::try_from(rng.next_u64() % range).unwrap();
    let mut bytes = vec![0u8; (beta / 8) as usize];
    rng.fill_bytes(&mut bytes);
    bytes[0] |= 1;
    Band::from_le_bytes(start, &bytes, rho).unwrap()
}

fn check_setup_never_fails_any_lane<W: BandWord>(rho: u32, m: u32, eta: u32, l0: u32, seed: u64) {
    let s = RibbonLanes::<W>::new();
    let policy = PlacementPolicy::AnyLane { eta, l0 };
    let mut placer = Placer::new(&s, policy, rho, l0 + m + 1).unwrap();
    let mut rng = ChaCha20Rng::seed_from_u64(seed);
    for key in 0..m {
        let band = random_band::<W>(&mut rng, rho);
        let offer = placer
            .offer(&s, &band, key, 0)
            .expect("AnyLane must never error");
        assert!(
            matches!(offer, Offer::Placed { .. }),
            "AnyLane never leaves a key unplaced"
        );
    }
    let st = placer.stats();
    assert_eq!(
        (st.keys, st.placed, st.unplaced),
        (u64::from(m), u64::from(m), 0)
    );
    assert!(st.max_walks_per_key <= eta);
}

/// `m` as a fraction of `rho` in thousandths, up to `m <= 3 rho`.
fn run_case<W: BandWord>(rho: u32, m_permille: u32, eta: u32, l0: u32, seed: u64) {
    let m = u32::try_from((u64::from(rho) * u64::from(m_permille)) / 1000)
        .unwrap()
        .max(1);
    check_setup_never_fails_any_lane::<W>(rho, m, eta, l0, seed);
}

// Each width gets its own block so `rho` ranges over that width's own `[beta, 4096]`: the
// tightest lanes (rho close to beta) are exactly where a placement bug is most likely to hide.
proptest! {
    #![proptest_config(fixed(32))]
    #[test]
    fn setup_never_fails_any_lane_u32(
        rho in 32u32..=4096, m_permille in 1u32..=3000, eta in 1u32..=5, l0 in 0u32..=4,
        seed in any::<u64>(),
    ) {
        run_case::<u32>(rho, m_permille, eta, l0, seed);
    }
}

proptest! {
    #![proptest_config(fixed(32))]
    #[test]
    fn setup_never_fails_any_lane_u64(
        rho in 64u32..=4096, m_permille in 1u32..=3000, eta in 1u32..=5, l0 in 0u32..=4,
        seed in any::<u64>(),
    ) {
        run_case::<u64>(rho, m_permille, eta, l0, seed);
    }
}

proptest! {
    #![proptest_config(fixed(32))]
    #[test]
    fn setup_never_fails_any_lane_u128(
        rho in 128u32..=4096, m_permille in 1u32..=3000, eta in 1u32..=5, l0 in 0u32..=4,
        seed in any::<u64>(),
    ) {
        run_case::<u128>(rho, m_permille, eta, l0, seed);
    }
}

proptest! {
    // Four-limb arithmetic per walk step: fewer cases keep the runtime comparable.
    #![proptest_config(fixed(8))]
    #[test]
    fn setup_never_fails_any_lane_u256(
        rho in 256u32..=4096, m_permille in 1u32..=3000, eta in 1u32..=5, l0 in 0u32..=4,
        seed in any::<u64>(),
    ) {
        run_case::<U256>(rho, m_permille, eta, l0, seed);
    }
}

#[test]
fn fit_square_returns_a_boundary_under_a_real_placer_oracle() {
    let m = 20_000u32;
    let beta = 32u32;
    let s = RibbonLanes::<u32>::new();
    let pp = s.derive_public(&Seed::from_u64(1));
    let keys: Vec<[u8; 4]> = (0..m).map(u32::to_le_bytes).collect();
    let oracle = |rho: u32| -> Result<u32, Error> {
        let mut p = Placer::new(&s, PlacementPolicy::AnyLane { eta: 4, l0: 0 }, rho, m + 1)?;
        for (i, k) in keys.iter().enumerate() {
            let band = s.band(&pp, rho, k);
            p.offer(&s, &band, u32::try_from(i).unwrap(), 0)?;
        }
        Ok(p.lane_count())
    };
    let result = fit_square(u64::from(m), 100, 0.99, beta, oracle).unwrap();
    assert!(result.chosen.lanes_used <= result.target_lanes);
    let just_below = oracle(result.chosen.rho - 1).unwrap();
    assert!(
        just_below > result.target_lanes,
        "rho - 1 must be infeasible"
    );
}

#[test]
fn placement_is_deterministic_in_the_bands() {
    // The placer sees items only, so the same bands place identically.
    let s = RibbonLanes::<u64>::new();
    let pp = s.derive_public(&Seed::from_u64(2));
    let rho = 512u32;
    let run = || {
        let mut p =
            Placer::new(&s, PlacementPolicy::AnyLane { eta: 4, l0: 2 }, rho, 10_000).unwrap();
        for i in 0u32..3_000 {
            let band = s.band(&pp, rho, &i.to_le_bytes());
            p.offer(&s, &band, i, 0).unwrap();
        }
        p.finish()
    };
    assert_eq!(run(), run());
}

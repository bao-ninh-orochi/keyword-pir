//! `prop:anylane` (Proposition 5, any-lane Ribbon): on the real Ribbon (`RibbonLanes<u128>`),
//!
//! 1. `Encode` never fails for `rho >= beta`: AnyLane opens a lane whenever the `eta` newest reject, and a
//!    fresh lane accepts every band (`c_0 = 1`). Checked here through `LanePlacement::encode` on many
//!    shapes (the placer-level version over four band widths is `placer_ribbon.rs`).
//! 2. `delta_R <= (L - 1) 2^-f` and `xi_R <= L 2^-f` for the `L` lanes actually opened, at `f = 8`
//!    (Clopper-Pearson, alpha = 1e-6 per side).
//! 3. Placement is independent of the fingerprint: another fingerprint width under the same seed gives the
//!    same lane map and the same query vectors (placement sees bands only).
use keyword_pir_compose::LanePlacement;
use keyword_pir_core::lane::RhoPolicy;
use keyword_pir_core::*;
use keyword_pir_ribbon::RibbonLanes;
use keyword_pir_testkit::data::naive_product;
use keyword_pir_testkit::stats::claim_not_refuted;
use keyword_pir_testkit::*;

type Lp = LanePlacement<RibbonLanes<u128>>;

fn any(eta: u32, l0: u32, rho: u32, f: u32) -> Lp {
    LanePlacement::any_lane(
        RibbonLanes::<u128>::new(),
        eta,
        l0,
        RhoPolicy::Explicit(rho),
    )
    .unwrap()
    .with_fingerprint_bits(f)
    .unwrap()
    .keep_lane_map(true)
}

fn codec(f: u32) -> PayloadCodec {
    PayloadCodec::new(f, 16, PlainSpace::pow2(8).unwrap()).unwrap()
}

#[test]
fn encode_never_fails_for_rho_at_least_beta() {
    let mut encoded = 0;
    for (rho, m, eta, l0) in [
        (128u32, 1usize, 1u32, 0u32),
        (128, 300, 1, 0),
        (128, 300, 4, 2),
        (129, 500, 2, 0),
        (200, 700, 4, 4),
        (256, 900, 3, 1),
        (512, 1500, 4, 0),
        (1024, 400, 4, 3),
    ] {
        let a = any(eta, l0, rho, 64);
        for seed in 0..3u64 {
            let kv = SyntheticKv::new(m, 16, &format!("prop-anylane-{rho}-{m}-{seed}"));
            let e = a
                .encode(&kv, &codec(64), &mut BuildCtx::new(Seed::from_u64(seed)))
                .unwrap_or_else(|e| panic!("rho {rho} m {m} eta {eta} l0 {l0}: {e}"));
            assert!(e.public.lanes >= l0.max(1));
            assert_eq!(e.public.rho, rho);
            encoded += 1;
        }
    }
    assert_eq!(encoded, 24);
}

#[test]
fn failure_and_false_positive_rates_respect_the_bounds() {
    // f = 8 so that 2^-f is measurable; delta_R <= (L-1) 2^-f and xi_R <= L 2^-f.
    let f = 8u32;
    let (rho, m) = (256u32, 1000usize);
    let a = any(4, 0, rho, f);
    let (mut fails, mut tried, mut claim_sum) = (0u64, 0u64, 0.0f64);
    for seed in 0..24u64 {
        let kv = SyntheticKv::new(m, 16, &format!("prop-anylane-delta-{seed}"));
        let e = a
            .encode(&kv, &codec(f), &mut BuildCtx::new(Seed::from_u64(seed)))
            .unwrap();
        let lanes = f64::from(e.public.lanes);
        assert!(e.public.lanes >= 3, "{} lanes", e.public.lanes);
        let delta = a.bounds(&e.public).log2_delta.log2().exp2();
        assert!((delta - (lanes - 1.0) * (-f64::from(f)).exp2()).abs() < 1e-12);
        for i in 0..m {
            let key = SyntheticKv::key(i);
            let y = naive_product(&a.locate(&e.public, &key), &e.db);
            tried += 1;
            claim_sum += delta;
            if a.decode(&e.public, &key, &y).as_deref() != Some(&kv.value(i)[..]) {
                fails += 1;
            }
        }
    }
    // The claim is the mean of the per-run bounds (every run has the same number of keys).
    claim_not_refuted("prop_anylane_delta", fails, tried, claim_sum / tried as f64).unwrap();

    // Absent keys on one store: 2^15 of them.
    let kv = SyntheticKv::new(m, 16, "prop-anylane-xi");
    let e = a
        .encode(&kv, &codec(f), &mut BuildCtx::new(Seed::from_u64(99)))
        .unwrap();
    let xi = a.bounds(&e.public).log2_xi.log2().exp2();
    assert!((xi - f64::from(e.public.lanes) * (-f64::from(f)).exp2()).abs() < 1e-12);
    let n = 1u64 << 15;
    let hits = (0..n)
        .filter(|&i| {
            let key = SyntheticKv::absent_key(i);
            let y = naive_product(&a.locate(&e.public, &key), &e.db);
            a.decode(&e.public, &key, &y).is_some()
        })
        .count() as u64;
    claim_not_refuted("prop_anylane_xi", hits, n, xi).unwrap();
}

#[test]
fn placement_is_independent_of_the_fingerprint() {
    // The same seed with another fingerprint width: every lane assignment and every query vector is identical,
    // because placement sees band items only (proof of Prop. 5, claim 1).
    let kv = SyntheticKv::new(900, 16, "prop-anylane-indep");
    let enc = |f: u32| {
        let a = any(4, 0, 256, f);
        let e = a
            .encode(&kv, &codec(f), &mut BuildCtx::new(Seed::from_u64(5)))
            .unwrap();
        (a, e)
    };
    let ((a8, e8), (a64, e64)) = (enc(8), enc(64));
    assert_eq!(e8.private, e64.private, "same lane map");
    assert_eq!(
        (e8.public.lanes, e8.public.rho),
        (e64.public.lanes, e64.public.rho)
    );
    for i in 0..900usize {
        let key = SyntheticKv::key(i);
        assert_eq!(a8.locate(&e8.public, &key), a64.locate(&e64.public, &key));
    }
    // The lane map is a function of the bands: a second encode with the same seed agrees.
    let (_, again) = enc(8);
    assert_eq!(again.private, e8.private);
}

//! `cor:lanepir` (Corollary: LanePIR is `Sigma_lane` on a linear-answer LWE PIR with the any-lane Ribbon
//! adapter). LanePIR-S (SimplePIR shape, `FitSquare`) and LanePIR-F (FrodoPIR shape, `l0` lanes with
//! `TargetLoadNoBump`) at tiny scale, end to end on `keyword-pir-lwe`: `LinearReduction<LwePir<_>,
//! LanePlacement<RibbonLanes<u128>>>`.
//!
//! Checked: every present key returns its value and every absent key returns `None` through the full
//! query, answer, recover path; one query and one answer; the reduction's bounds are Theorem 4's with
//! `delta_R = (L-1) 2^-f`; the keyword-PIR conformance laws (KW1 to KW8) hold on both. The parameters
//! are the paper's shapes scaled down (the paper's loads of 0.99 need `rho` in the tens of thousands
//! at `beta = 128`); `n = 64`, `kappa = 8` (`tiny()`), so the test runs in seconds.
use keyword_pir_compose::{LanePlacement, LinearReduction};
use keyword_pir_core::lane::RhoPolicy;
use keyword_pir_core::rand_core::SeedableRng;
use keyword_pir_core::*;
use keyword_pir_lwe::{FrodoPir, SimplePir};
use keyword_pir_ribbon::RibbonLanes;
use keyword_pir_testkit::wrappers::{Counters, Counting};
use keyword_pir_testkit::*;
use rand_chacha::ChaCha20Rng;

type Lp = LanePlacement<RibbonLanes<u128>>;

/// LanePIR-S: AnyLane, `eta = 4`, `l0 = 0`, `rho` by the square fit.
fn lane_s() -> Lp {
    LanePlacement::any_lane(
        RibbonLanes::<u128>::new(),
        4,
        0,
        RhoPolicy::FitSquare { fill: 0.9 },
    )
    .unwrap()
}

/// LanePIR-F: AnyLane, `eta = 4`, `l0 = 4`, `rho` raised until no fifth lane opens.
fn lane_f() -> Lp {
    LanePlacement::any_lane(
        RibbonLanes::<u128>::new(),
        4,
        4,
        RhoPolicy::TargetLoadNoBump {
            load: 0.9,
            step: 0.01,
            max_retries: 40,
        },
    )
    .unwrap()
}

/// Set up, then ask every 7th present key and 60 absent keys through the full path. Returns the lanes
/// opened and the bounds of the built instance.
fn e2e<P, A>(red: &LinearReduction<Counting<P>, A>, m: usize, seed: u64) -> (u32, Bounds)
where
    P: LinearAnswerPir,
    A: LinearAdapter,
{
    let kv = SyntheticKv::new(m, 16, "cor-lanepir");
    let mut s = red
        .setup(
            &kv,
            &mut BuildCtx::new(Seed::from_u64(seed)),
            &mut ChaCha20Rng::seed_from_u64(seed ^ 1),
        )
        .expect("setup");
    let c = red.pir().counters();
    let g = red.adapter().geometry(&s.public.adapter);
    let mut rng = ChaCha20Rng::seed_from_u64(seed ^ 2);
    let mut ask = |key: &[u8]| {
        c.reset();
        let (q, st) = red
            .query(&s.public, &mut s.client, key, &mut rng)
            .expect("query");
        let a = red.answer(&s.public, &s.server, &q).expect("answer");
        // One query, one answer, one run of Answer (Theorem 4).
        assert_eq!(
            (
                Counters::get(&c.queries),
                Counters::get(&c.answers_sent),
                Counters::get(&c.answer_runs)
            ),
            (1, 1, 1)
        );
        red.recover(&s.public, &mut s.client, st, &a)
            .expect("recover")
    };
    for i in (0..m).step_by(7) {
        let got = ask(&SyntheticKv::key(i));
        assert_eq!(got.as_deref(), Some(&kv.value(i)[..]), "present key {i}");
    }
    for i in 0..60u64 {
        assert_eq!(ask(&SyntheticKv::absent_key(i)), None, "absent key {i}");
    }
    let bounds = red.bounds(&s.public).expect("bounds");
    (g.lanes, bounds)
}

#[test]
fn lanepir_s_end_to_end_on_simplepir() {
    let red = LinearReduction::new(Counting::new(SimplePir::tiny()), lane_s()).unwrap();
    let (lanes, b) = e2e(&red, 1200, 1);
    assert!(lanes >= 2, "the any-lane placement opened {lanes} lanes");
    check_bounds(&b, lanes);
}

#[test]
fn lanepir_f_end_to_end_on_frodopir() {
    let red = LinearReduction::new(Counting::new(FrodoPir::tiny()), lane_f()).unwrap();
    let (lanes, b) = e2e(&red, 1200, 2);
    assert_eq!(lanes, 4, "LanePIR-F keeps exactly l0 lanes");
    check_bounds(&b, lanes);
}

/// Theorem 4 / Prop. 5: `delta_R <= (L - 1) 2^-f` and `xi_R <= L 2^-f` (plus the PIR's `delta_lin`), with
/// `f = 64` here, so both are at most `delta_lin` plus a negligible term.
fn check_bounds(b: &Bounds, lanes: u32) {
    assert_eq!(b.construction, ConstructionKind::Linear);
    assert_eq!((b.instances, b.d), (1, 1));
    let f_term = f64::from(lanes) * (-64f64).exp2();
    let delta_term = f64::from(lanes - 1) * (-64f64).exp2();
    assert!(
        b.delta.total.log2().exp2() >= delta_term * 0.999,
        "delta covers (L-1) 2^-f"
    );
    assert!(
        b.xi.total.log2().exp2() >= f_term * 0.999,
        "xi covers L 2^-f: {} vs {f_term}",
        b.xi.total.log2().exp2()
    );
    assert_eq!(b.delta.terms[0].basis, Basis::Proven("Prop. 5"));
}

/// The plan tolerance of the lane suites, per tier (#204). The model matches the built shape at the
/// tiny tier (`m` = 50 and 200: measured drift 0) and within 11 percent at `m` = 2000 and 20 000
/// (measured 0.1095 for the any-lane `rows * lanes`, from the small and heavy tiers); the margins
/// are 0.05 and 0.12. A planner that is off by half in `rho` fails the Small and Heavy tiers (checked with a
/// x1.5 mutant of the `FitSquare` model: `query_bytes` planned 1336, built 808, tolerance 0.12). At the Tiny tier
/// the structure's minimum row count fixes `rho` at `m` = 50 and 200, so no tolerance can see it there.
fn plan_tolerance() -> f64 {
    match Tier::from_env() {
        Tier::Tiny => 0.05,
        Tier::Small | Tier::Heavy => 0.12,
    }
}

/// Per column (#204): only `query_bytes` (which follows the modelled `rho`) may drift; the answer and the hint are
/// exact at every tier (measured drift 0 at m = 200, 2000 and 20 000, for both flavors), so a planner that is off
/// in the lane count or the width fails those columns at once.
fn exact_columns() -> [(&'static str, f64); 2] {
    [("answer_bytes", 0.0), ("hint_bytes", 0.0)]
}

keyword_pir_conformance!(
    lanepir_s_conformance,
    LinearReduction::new(Counting::new(SimplePir::tiny()), lane_s()).unwrap(),
    counters = |r| r.pir().counters(),
    plan_tolerance = plan_tolerance(),
    column_tolerance = exact_columns()
);
keyword_pir_conformance!(
    lanepir_f_conformance,
    LinearReduction::new(Counting::new(FrodoPir::tiny()), lane_f()).unwrap(),
    counters = |r| r.pir().counters(),
    plan_tolerance = plan_tolerance(),
    column_tolerance = exact_columns()
);

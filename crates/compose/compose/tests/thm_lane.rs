//! Theorem 4 (`thm:lane`, Sigma_lane) and the any-lane proposition (Prop. 5 of the final paper, labelled `Prop. 4` in the code and the claim page) on MockPir: one query, one answer, one run of `Answer` on
//! `rho * L` cells; `Locate(k)` is forwarded; the bounds are `delta_R + delta_lin` over all `omega` columns.
#![allow(clippy::err_expect)]
mod support;
use keyword_pir_compose::*;
use keyword_pir_core::lane::RhoPolicy;
use keyword_pir_core::*;
use keyword_pir_hash::fingerprint;
use keyword_pir_testkit::data::naive_product;
use keyword_pir_testkit::stats::{claim_not_refuted, rate_in};
use keyword_pir_testkit::toys::*;
use keyword_pir_testkit::wrappers::{Counters, Counting};
use keyword_pir_testkit::*;
use support::*;

fn counted<A: LinearAdapter>(adapter: A) {
    let pir = Counting::new(MockPir::new(8));
    let c = pir.counters();
    let red = LinearReduction::new(pir, adapter).unwrap();
    let (kv, mut s) = setup(&red, 100, 1);
    let g = red.adapter().geometry(&s.public.adapter);
    c.reset();
    let got = ask(&red, &mut s, &SyntheticKv::key(4), &mut rng(2)).unwrap();
    assert_eq!(got.as_deref(), Some(&kv.value(4)[..]), "{}", red.name());
    assert_eq!(Counters::get(&c.queries), 1);
    assert_eq!(Counters::get(&c.answers_sent), 1);
    assert_eq!(Counters::get(&c.answer_runs), 1);
    assert_eq!(
        c.cells_per_run(),
        vec![u64::from(g.rows) * u64::from(g.lanes)],
        "one run on rho * L cells"
    );
    let cost = red.cost(&s.public).unwrap();
    assert_eq!(
        (cost.queries, cost.answers, cost.rho, cost.lanes),
        (1, 1, Some(g.rows), Some(g.lanes))
    );
    assert!((cost.work_multiple - 1.0).abs() < 1e-12);
}

fn anylane(eta: u32, l0: u32) -> LanePlacement<ToyRibbonLane> {
    LanePlacement::any_lane(ToyRibbonLane::new(), eta, l0, RhoPolicy::Explicit(48)).unwrap()
}

#[test]
fn counted_costs_over_the_linear_adapters() {
    counted(OneLane::new(ToyBff::default()));
    counted(OneLane::new(Interleave::new(ToyBff::default())));
    counted(OneLane::new(ToyRibbon::default()));
    for (shape, slack) in [
        (RowShape::Kpir, 1),
        (RowShape::Kpir, 0),
        (RowShape::Tight, 0),
        (
            RowShape::Explicit {
                rows: 30,
                stride: 16,
            },
            2,
        ),
    ] {
        counted(WholeRows::new(ToyRibbon::default(), shape, slack).unwrap());
    }
    counted(WholeRows::new(ToyUnitPick::default(), RowShape::Kpir, 1).unwrap());
    for (eta, l0) in [(1, 0), (2, 0), (1, 1), (2, 1)] {
        counted(anylane(eta, l0));
    }
    counted(
        LanePlacement::hash_lane(
            ToyRibbonLane::new(),
            3,
            RhoPolicy::TargetLoadNoBump {
                load: 0.6,
                step: 0.1,
                max_retries: 20,
            },
        )
        .unwrap(),
    );
    counted(LanePlacement::first_fit(ToyRibbonLane::new(), None, RhoPolicy::Explicit(48)).unwrap());
    counted(LanePlacement::single(ToyRibbonLane::new(), RhoPolicy::Explicit(400)).unwrap());
    counted(LanePlacement::any_lane(ToyLaneStruct::new(), 2, 1, RhoPolicy::Explicit(40)).unwrap());
}

#[test]
fn the_query_is_locate_forwarded_to_query_vector() {
    let red = LinearReduction::new(
        MockPir::new(8),
        OneLane::new(Interleave::new(ToyRibbon::default())),
    )
    .unwrap();
    let (_, mut s) = setup(&red, 80, 3);
    let pir = MockPir::new(8);
    for i in [0usize, 7, 50] {
        let key = SyntheticKv::key(i);
        let (q, _) = red
            .query(&s.public, &mut s.client, &key, &mut rng(9))
            .unwrap();
        let x = red.adapter().locate(&s.public.adapter, &key);
        let mut cp = pir.client_init(&s.public.pir).unwrap();
        let (want, _) = pir
            .query_vector(&s.public.pir, &mut cp, &x, &mut rng(9))
            .unwrap();
        assert_eq!(q.to_bytes(), want.to_bytes(), "byte for byte");
    }
}

#[test]
fn bounds_use_all_omega_columns_and_the_lanes_actually_opened() {
    let delta_row = 1e-5;
    let pir = MockPir::new(8).with_failure(FailureModel::PerRow(delta_row));
    let red = LinearReduction::new(pir, anylane(2, 0).with_fingerprint_bits(20).unwrap()).unwrap();
    let (_, s) = setup(&red, 120, 4);
    let g = red.adapter().geometry(&s.public.adapter);
    assert!(
        g.lanes >= 3,
        "AnyLane opens at least 3 lanes at 120 keys on 48 rows, got {}",
        g.lanes
    );
    let b = red.bounds(&s.public).unwrap();
    let delta_lin = (f64::from(g.lanes) * f64::from(g.rows) * delta_row).min(1.0);
    let l = f64::from(g.lanes);
    assert!(
        same(
            b.delta.total.log2(),
            lg((l - 1.0) * (-20f64).exp2() + delta_lin)
        ),
        "(L-1) 2^-f + delta_lin"
    );
    assert!(
        same(b.xi.total.log2(), lg(l * (-20f64).exp2() + delta_lin)),
        "L 2^-f + delta_lin"
    );
    assert_eq!((b.eps.instances, b.instances, b.d), (1, 1, 1));
    assert_eq!(b.construction, ConstructionKind::Linear);
    for q in [0u64, 1, 10] {
        assert_eq!(b.q_pi_required(q), q, "Q <= Q_Pi");
    }
    assert_eq!(b.delta.terms[0].basis, Basis::Proven("Prop. 4"));
}

#[test]
fn hash_lane_has_exactly_the_configured_lanes() {
    for lanes in [1u32, 3, 5] {
        let a = LanePlacement::hash_lane(
            ToyRibbonLane::new(),
            lanes,
            RhoPolicy::TargetLoadNoBump {
                load: 0.5,
                step: 0.1,
                max_retries: 30,
            },
        )
        .unwrap();
        let red = LinearReduction::new(MockPir::new(8), a).unwrap();
        let (_, s) = setup(&red, 100, 5);
        assert_eq!(red.adapter().geometry(&s.public.adapter).lanes, lanes);
        let b = red.adapter().bounds(&s.public.adapter);
        assert_eq!(
            b.log2_delta,
            Log2Prob::ZERO,
            "the lane is public: delta_R = 0"
        );
        assert_eq!(b.basis, Basis::Derived);
    }
}

#[test]
fn any_lane_failure_and_false_positive_rates_respect_prop_4() {
    // f = 8 so that 2^-f is measurable; delta_R = (L-1) 2^-f, xi_R = L 2^-f.
    let a = LanePlacement::any_lane(ToyRibbonLane::new(), 2, 0, RhoPolicy::Explicit(60))
        .unwrap()
        .with_fingerprint_bits(8)
        .unwrap();
    let codec = PayloadCodec::new(8, 16, PlainSpace::pow2(8).unwrap()).unwrap();
    // Each run claims delta_R = (L_s - 1) 2^-f for the lane count L_s of its own `Public`; the pooled failures
    // are compared with the key-weighted mean of those claims.
    let (mut fails, mut keys_tried, mut claimed) = (0u64, 0u64, 0.0f64);
    for seed in 0..64u64 {
        let kv = store(240, &format!("prop4-{seed}"));
        let e = a
            .encode(&kv, &codec, &mut BuildCtx::new(Seed::from_u64(seed)))
            .unwrap();
        let lanes = f64::from(e.public.lanes);
        let delta = a.bounds(&e.public).log2_delta.log2().exp2();
        assert!(
            same(lg(delta), lg((lanes - 1.0) / 256.0)),
            "seed {seed}: the bound is (L - 1) 2^-f for the {lanes} lanes this run opened"
        );
        claimed += 240.0 * delta;
        for i in 0..240usize {
            let key = SyntheticKv::key(i);
            let y = naive_product(&a.locate(&e.public, &key), &e.db);
            keys_tried += 1;
            if a.decode(&e.public, &key, &y).as_deref() != Some(&kv.value(i)[..]) {
                fails += 1;
            }
        }
    }
    claim_not_refuted(
        "prop_anylane_delta",
        fails,
        keys_tried,
        claimed / keys_tried as f64,
    )
    .unwrap();
    // Absent keys: a single store, 2^15 absent keys.
    let kv = store(240, "prop4-absent");
    let e = a
        .encode(&kv, &codec, &mut BuildCtx::new(Seed::from_u64(99)))
        .unwrap();
    let xi = a.bounds(&e.public).log2_xi.log2().exp2();
    let n = 1u64 << 15;
    let hits = (0..n)
        .filter(|&i| {
            let key = SyntheticKv::absent_key(i);
            a.decode(
                &e.public,
                &key,
                &naive_product(&a.locate(&e.public, &key), &e.db),
            )
            .is_some()
        })
        .count() as u64;
    claim_not_refuted("prop_anylane_xi", hits, n, xi).unwrap();
}

/// L3: the lane that holds the key shows `fp(k)`; every other lane shows it at rate `2^-f`.
// rho is explicit: the production `fit_square` searches rho around m / (0.97 L*), i.e. it needs a load of about
// 0.97 per lane, but the 8-bit toy band reaches only about 0.75 (measured: 1200 keys give 12, 10, 8, 7 lanes at
// rho = 138, 162, 200, 260), so the square fit reports `no feasible rho` for this structure. L3 does not depend
// on how rho is chosen.
#[test]
fn lane_that_holds_the_key_shows_its_fingerprint_others_at_2_pow_minus_f() {
    let f = 8u32;
    let a = LanePlacement::any_lane(ToyRibbonLane::new(), 2, 0, RhoPolicy::Explicit(200))
        .unwrap()
        .with_fingerprint_bits(f)
        .unwrap()
        .keep_lane_map(true);
    let codec = PayloadCodec::new(f, 16, PlainSpace::pow2(8).unwrap()).unwrap();
    let kv = store(1200, "l3");
    let e = a
        .encode(&kv, &codec, &mut BuildCtx::new(Seed::from_u64(11)))
        .unwrap();
    let pp = &e.public;
    let w = codec.width() as usize;
    let (mut other_hits, mut other_trials) = (0u64, 0u64);
    for i in 0..1200usize {
        let key = SyntheticKv::key(i);
        let y = naive_product(&a.locate(pp, &key), &e.db);
        let fp = fingerprint(pp.fp_seed.as_bytes(), &key, f).unwrap();
        let own = e.private[i] as usize;
        for mu in 0..pp.lanes as usize {
            let shows = codec.fingerprint(&y[mu * w..(mu + 1) * w]) == fp;
            if mu == own {
                assert!(shows, "the lane holding key {i} must show fp(k)");
            } else {
                other_trials += 1;
                other_hits += u64::from(shows);
            }
        }
    }
    let claim = (-f64::from(f)).exp2();
    rate_in(
        "l3_other_lanes",
        other_hits,
        other_trials,
        claim / 4.0,
        claim,
    )
    .unwrap();
}

#[test]
fn placement_never_sees_the_fingerprint() {
    // Re-encoding with another fingerprint width but the same seed leaves every x and lane identical: the
    // placement is a function of the band items alone (proof of Prop. 4).
    let mk = |f: u32| {
        LanePlacement::any_lane(ToyRibbonLane::new(), 2, 0, RhoPolicy::Explicit(60))
            .unwrap()
            .with_fingerprint_bits(f)
            .unwrap()
            .keep_lane_map(true)
    };
    let kv = store(200, "indep");
    let enc = |f: u32| {
        let a = mk(f);
        let codec = PayloadCodec::new(f, 16, PlainSpace::pow2(8).unwrap()).unwrap();
        let e = a
            .encode(&kv, &codec, &mut BuildCtx::new(Seed::from_u64(5)))
            .unwrap();
        (a, e)
    };
    let ((a8, e8), (a32, e32)) = (enc(8), enc(32));
    assert_eq!(e8.private, e32.private, "same lane map");
    assert_eq!(
        (e8.public.lanes, e8.public.rho),
        (e32.public.lanes, e32.public.rho)
    );
    for i in 0..200usize {
        let key = SyntheticKv::key(i);
        assert_eq!(a8.locate(&e8.public, &key), a32.locate(&e32.public, &key));
    }
}

#[test]
fn a_wrong_policy_tag_in_pp_gives_none() {
    let any = anylane(2, 0);
    let hash = LanePlacement::hash_lane(
        ToyRibbonLane::new(),
        3,
        RhoPolicy::TargetLoadNoBump {
            load: 0.6,
            step: 0.1,
            max_retries: 20,
        },
    )
    .unwrap();
    let codec = PayloadCodec::new(64, 16, PlainSpace::pow2(8).unwrap()).unwrap();
    let kv = store(100, "tag");
    let e = any
        .encode(&kv, &codec, &mut BuildCtx::new(Seed::from_u64(1)))
        .unwrap();
    let key = SyntheticKv::key(3);
    let y = naive_product(&any.locate(&e.public, &key), &e.db);
    assert!(any.decode(&e.public, &key, &y).is_some());
    assert_eq!(
        hash.decode(&e.public, &key, &y),
        None,
        "a client with the wrong rule gets None, not a wrong value"
    );
}

#[test]
fn hash_lane_failure_is_a_build_error_after_the_retries() {
    // Two lanes of 8 rows cannot hold 200 keys.
    let a = LanePlacement::hash_lane(ToyRibbonLane::new(), 2, RhoPolicy::Explicit(8))
        .unwrap()
        .with_max_attempts(3)
        .unwrap();
    let codec = PayloadCodec::new(64, 16, PlainSpace::pow2(8).unwrap()).unwrap();
    let e = a
        .encode(
            &store(200, "fail"),
            &codec,
            &mut BuildCtx::new(Seed::from_u64(1)),
        )
        .err()
        .expect("must fail");
    assert!(
        matches!(
            e,
            Error::Build {
                what: "hashlane placement",
                attempts: 3
            }
        ),
        "{e:?}"
    );
}

#[test]
fn fit_and_threads_do_not_change_the_output() {
    let a = LanePlacement::any_lane(
        ToyRibbonLane::new(),
        2,
        0,
        RhoPolicy::FitSquare { fill: 0.95 },
    )
    .unwrap();
    let codec = PayloadCodec::new(64, 16, PlainSpace::pow2(8).unwrap()).unwrap();
    let kv = store(300, "threads");
    let e1 = a
        .encode(&kv, &codec, &mut BuildCtx::new(Seed::from_u64(2)))
        .unwrap();
    let e4 = a
        .encode(
            &kv,
            &codec,
            &mut BuildCtx::new(Seed::from_u64(2)).with_threads(4),
        )
        .unwrap();
    assert_eq!(e1.db, e4.db);
    assert_eq!(e1.public, e4.public);
    let mut ctx = BuildCtx::new(Seed::from_u64(2));
    a.encode(&kv, &codec, &mut ctx).unwrap();
    let names: Vec<&str> = ctx.phases().iter().map(|p| p.name).collect();
    assert_eq!(names, ["fit", "place", "solve"]);
}

/// Flip stream bit `bit` of the packed record `cells` (cell `bit / kappa`, bit `bit % kappa`).
fn flip_stream_bit(cells: &mut [u16], bit: u32, kappa: u32) {
    cells[(bit / kappa) as usize] ^= 1 << (bit % kappa);
}

/// T2: at the production width f = 64 the lane decode compares every fingerprint bit, not just the low 32.
#[test]
fn lane_decode_compares_all_64_fingerprint_bits() {
    let kappa = 8;
    let codec = PayloadCodec::new(64, 16, PlainSpace::pow2(kappa).unwrap()).unwrap();
    let any = anylane(2, 0).with_fingerprint_bits(64).unwrap();
    let hash = LanePlacement::hash_lane(
        ToyRibbonLane::new(),
        3,
        RhoPolicy::TargetLoadNoBump {
            load: 0.6,
            step: 0.1,
            max_retries: 20,
        },
    )
    .unwrap()
    .with_fingerprint_bits(64)
    .unwrap();
    fn check(a: &LanePlacement<ToyRibbonLane>, codec: &PayloadCodec, kappa: u32, name: &str) {
        let w = codec.width() as usize;
        let kv = store(100, name);
        let e = a
            .encode(&kv, codec, &mut BuildCtx::new(Seed::from_u64(3)))
            .unwrap();
        let pp = &e.public;
        for i in [0usize, 17, 60, 99] {
            let key = SyntheticKv::key(i);
            let y = naive_product(&a.locate(pp, &key), &e.db);
            assert_eq!(
                a.decode(pp, &key, &y).as_deref(),
                Some(&kv.value(i)[..]),
                "{name}: control, key {i}"
            );
            // The lane that shows fp(k) (the key's own lane; the others show it at rate 2^-64).
            let fp = fingerprint(pp.fp_seed.as_bytes(), &key, 64).unwrap();
            let mu = (0..pp.lanes as usize)
                .find(|&mu| codec.fingerprint(&y[mu * w..(mu + 1) * w]) == fp)
                .expect("one lane shows the key's fingerprint");
            for bit in [0u32, 31, 32, 40, 63] {
                let mut z = y.clone();
                flip_stream_bit(&mut z[mu * w..(mu + 1) * w], bit, kappa);
                assert_eq!(
                    a.decode(pp, &key, &z),
                    None,
                    "{name}: flipping fingerprint bit {bit} of key {i} must reject"
                );
            }
        }
    }
    check(&any, &codec, kappa, "all64-any");
    check(&hash, &codec, kappa, "all64-hash");
}

/// T4: Sigma_lane keyword failure rate. The mock corrupts each of the L lane groups of the answer with
/// probability `rho * delta_row`, so `delta_lin = L rho delta_row` spans all omega columns. A key only
/// depends on its own lane, so the observed rate is `rho * delta_row`: within the bound and, as the bound is
/// the union over L lanes, not below `bound / L` (that would drop or double count the own lane).
#[test]
fn keyword_failure_rate_respects_delta_r_plus_delta_lin() {
    let delta_row = 1e-3;
    let red = LinearReduction::new(
        MockPir::new(8).with_failure(FailureModel::PerRow(delta_row)),
        anylane(2, 0).with_fingerprint_bits(64).unwrap(),
    )
    .unwrap();
    let (mut fails, mut absent_hits, mut trials, mut absent) = (0u64, 0u64, 0u64, 0u64);
    let mut r = rng(80);
    let (mut lanes, mut rho) = (0u32, 0u32);
    for setup_seed in 0..128u64 {
        let (kv, mut s) = setup(&red, 128, 4000 + setup_seed);
        let g = red.adapter().geometry(&s.public.adapter);
        (lanes, rho) = (g.lanes, g.rows);
        for i in 0..128usize {
            let got = ask(&red, &mut s, &SyntheticKv::key(i), &mut r).unwrap();
            trials += 1;
            fails += u64::from(got.as_deref() != Some(&kv.value(i)[..]));
        }
        for i in 0..16u64 {
            absent += 1;
            let key = SyntheticKv::absent_key(setup_seed * 16 + i);
            absent_hits += u64::from(ask(&red, &mut s, &key, &mut r).unwrap().is_some());
        }
    }
    assert!(lanes >= 3, "the delta_lin term must span several lanes");
    let (_, s) = setup(&red, 128, 4000);
    let b = red.bounds(&s.public).unwrap();
    let bound = b.delta.total.log2().exp2();
    let own = f64::from(rho) * delta_row;
    assert!(
        bound > 1.5 * own,
        "the bound is the union over {lanes} lanes: {bound} vs {own}"
    );
    claim_not_refuted("thm_lane_failure", fails, trials, bound).unwrap();
    rate_in("thm_lane_rate", fails, trials, 0.5 * own, bound).unwrap();
    claim_not_refuted(
        "thm_lane_absent",
        absent_hits,
        absent,
        b.xi.total.log2().exp2(),
    )
    .unwrap();
}

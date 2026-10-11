//! Theorem 3 (`thm:hom`, Sigma_hom): one answer, key-free `Agg`, the bounds `delta_R + delta_hom`, and the
//! rejection of the Ribbon (not `Mergeable`, D26; compile-fail case CF2). The alignment rules A1-A3 are in
//! `alignment_rules.rs`.
#![allow(clippy::err_expect)]
mod support;
use keyword_pir_compose::*;
use keyword_pir_core::*;
use keyword_pir_testkit::rlwe::ToyRlwe;
use keyword_pir_testkit::stats::{claim_not_refuted, rate_in};
use keyword_pir_testkit::toys::*;
use keyword_pir_testkit::wrappers::{Counters, Counting};
use keyword_pir_testkit::*;
use support::*;

#[test]
fn one_answer_d_partial_runs_one_aggregate() {
    let pir = Counting::new(MockPir::new(8));
    let c = pir.counters();
    let red = HomomorphicReduction::new(pir, Interleave::new(ToyBff::new(3, 32))).unwrap();
    let (kv, mut s) = setup(&red, 120, 1);
    let lens = red.adapter().geometry(&s.public.adapter).part_lens;
    c.reset();
    let got = ask(&red, &mut s, &SyntheticKv::key(5), &mut rng(2)).unwrap();
    assert_eq!(got.as_deref(), Some(&kv.value(5)[..]));
    assert_eq!(Counters::get(&c.queries), 3, "d queries");
    assert_eq!(Counters::get(&c.answers_sent), 1, "one answer");
    assert_eq!(Counters::get(&c.answer_runs), 3, "d runs of Answer");
    assert_eq!(Counters::get(&c.aggregates), 1, "one Agg");
    assert_eq!(
        c.cells_per_run(),
        lens,
        "each run on a database of N_j cells"
    );
    let cost = red.cost(&s.public).unwrap();
    assert_eq!((cost.queries, cost.answers), (3, 1));
    assert!(
        cost.server_extra_ops > 0,
        "Agg adds (d-1) answer-lengths of additions"
    );
}

#[test]
fn hom_decodes_like_partite_on_the_same_store() {
    let hom =
        HomomorphicReduction::new(MockPir::new(8), Interleave::new(ToyBff::default())).unwrap();
    let part = PartiteReduction::new(MockPir::new(8), Interleave::new(ToyBff::default()));
    let (kv, mut a) = setup(&hom, 100, 4);
    let (_, mut b) = setup(&part, 100, 4);
    let mut r = rng(8);
    for i in 0..100usize {
        let key = SyntheticKv::key(i);
        let (x, y) = (
            ask(&hom, &mut a, &key, &mut r).unwrap(),
            ask(&part, &mut b, &key, &mut r).unwrap(),
        );
        assert_eq!(x, y);
        assert_eq!(x.as_deref(), Some(&kv.value(i)[..]));
    }
}

#[test]
fn sum_before_finalize_matters_for_an_rlwe_like_pir() {
    let key = SyntheticKv::key(3);
    // ToyRlwe sums the partials and finalizes once: correct.
    let good =
        HomomorphicReduction::new(ToyRlwe::new(8), Interleave::new(ToyBff::default())).unwrap();
    let (kv, mut s) = setup(&good, 60, 1);
    let mut r = rng(1);
    for i in 0..60usize {
        assert_eq!(
            ask(&good, &mut s, &SyntheticKv::key(i), &mut r)
                .unwrap()
                .as_deref(),
            Some(&kv.value(i)[..])
        );
    }
    let _ = key;
    // The broken variant finalizes each partial and adds the finished answers: wrong.
    let bad = HomomorphicReduction::new(
        ToyRlwe::new(8).broken_aggregate(),
        Interleave::new(ToyBff::default()),
    )
    .unwrap();
    let (_, mut s) = setup(&bad, 60, 1);
    let found = (0..60usize)
        .filter(|&i| {
            ask(&bad, &mut s, &SyntheticKv::key(i), &mut r)
                .unwrap()
                .is_some()
        })
        .count();
    assert!(
        found <= 3,
        "summing finished answers recovered {found} of 60 keys"
    );
    keyword_pir_testkit::checks::keyword::e2e(&good, &Knobs::new("thm_hom/e2e", Tier::Tiny))
        .unwrap();
    assert!(
        keyword_pir_testkit::checks::keyword::e2e(&bad, &Knobs::new("thm_hom/e2e", Tier::Tiny))
            .is_err()
    );
}

#[test]
fn bounds_are_delta_r_plus_delta_hom() {
    let delta_row = 2e-5;
    let pir = MockPir::new(8).with_failure(FailureModel::PerRow(delta_row));
    let red = HomomorphicReduction::new(pir.clone(), Interleave::new(ToyBff::new(4, 32))).unwrap();
    let (_, s) = setup(&red, 300, 3);
    let b = red.bounds(&s.public).unwrap();
    let pps: Vec<&_> = s.public.pirs.iter().collect();
    let hom = pir.log2_correctness_sum(&pps).unwrap();
    // delta_hom after setup equals plan_sum before it, and both are (sum_j N_j) * delta_row.
    let lens = red.adapter().geometry(&s.public.adapter).part_lens;
    let shapes: Vec<DbShape> = lens
        .iter()
        .map(|&n| DbShape {
            cells: n,
            width: 24,
            space: pir.plain_space(),
        })
        .collect();
    assert!(same(pir.plan_sum(&shapes).unwrap().log2(), hom.log2()));
    let want = lens.iter().sum::<u64>() as f64 * delta_row;
    assert!(same(hom.log2(), lg(want)));
    assert!(
        same(b.delta.total.log2(), lg(want)),
        "delta = delta_R + delta_hom"
    );
    assert!(same(b.xi.total.log2(), lg((-32f64).exp2() + want)));
    assert_eq!((b.eps.instances, b.instances), (4, 4));
    for q in [0u64, 1, 5] {
        assert_eq!(b.q_pi_required(q), q);
    }
    // The plan before setup describes the same theorem with the same sum bound.
    let plan = red
        .plan(&StoreShape {
            m: 300,
            value_bytes: 16,
        })
        .unwrap();
    assert!(same(plan.bounds.delta.total.log2(), b.delta.total.log2()));
}

#[test]
fn the_ribbon_has_non_unit_coefficients_so_it_is_not_mergeable() {
    // HomomorphicReduction::new(pir, Interleave::new(ToyRibbon)) is the compile-fail case CF2. At run time the
    // reason is visible: some key has a coefficient other than 1, which no key-free Merge can express.
    let k = Knobs::new("thm_hom/ribbon", Tier::Tiny);
    keyword_pir_testkit::checks::capability::not_mergeable_has_nonunit(
        &Interleave::new(ToyRibbon::default()),
        &k,
    )
    .unwrap();
    // Sigma_part accepts it and works.
    let red = PartiteReduction::new(MockPir::new(8), Interleave::new(ToyRibbon::default()));
    let (kv, mut s) = setup(&red, 60, 2);
    assert_eq!(
        ask(&red, &mut s, &SyntheticKv::key(9), &mut rng(1))
            .unwrap()
            .as_deref(),
        Some(&kv.value(9)[..])
    );
}

#[test]
fn an_index_only_pir_is_not_accepted_at_run_time_either() {
    // CF3 is the compile-time half. MockIndexOnly has no additive_available, so the capability simply is not
    // there; the erased layer reports Unsupported through additive_available() (D58).
    let pir = MockPir::new(8).with_flaw(keyword_pir_testkit::mock::Flaw::LyingAvailable);
    let e = HomomorphicReduction::new(pir, Interleave::new(ToyBff::default()))
        .err()
        .expect("must fail");
    assert_eq!(e.kind(), ErrorKind::Unsupported);
}

/// T3: Sigma_hom has one aggregated answer, so the guard is on the state and client counts.
#[test]
fn recover_with_a_wrong_client_count_is_an_error_not_a_panic() {
    let red =
        HomomorphicReduction::new(MockPir::new(8), Interleave::new(ToyBff::default())).unwrap();
    let (_, mut s) = setup(&red, 60, 9);
    let key = SyntheticKv::key(3);
    // Control: the right counts decode.
    let (q, st) = red
        .query(&s.public, &mut s.client, &key, &mut rng(2))
        .unwrap();
    let a = red.answer(&s.public, &s.server, &q).unwrap();
    let got = red.recover(&s.public, &mut s.client, st, &a).unwrap();
    assert!(got.is_some(), "control");
    let (q, st) = red
        .query(&s.public, &mut s.client, &key, &mut rng(2))
        .unwrap();
    let a = red.answer(&s.public, &s.server, &q).unwrap();
    let mut short = s.client.clone();
    short.pop();
    let e = red.recover(&s.public, &mut short, st, &a).unwrap_err();
    assert_eq!(e.kind(), ErrorKind::Invariant, "one client too few");
    let (q, st) = red
        .query(&s.public, &mut s.client, &key, &mut rng(2))
        .unwrap();
    let a = red.answer(&s.public, &s.server, &q).unwrap();
    let mut long = s.client.clone();
    long.push(long[0].clone());
    let e = red.recover(&s.public, &mut long, st, &a).unwrap_err();
    assert_eq!(e.kind(), ErrorKind::Invariant, "one client too many");
}

/// T4: the keyword failure rate of Sigma_hom respects `delta_R + delta_hom`, and is not far below it: the
/// mock fails the summed answer with probability `delta_Pi`, once per keyword query. 2^14 trials.
#[test]
fn keyword_failure_rate_respects_delta_r_plus_delta_hom() {
    for delta_pi in [0.02, 0.05] {
        let red = HomomorphicReduction::new(
            MockPir::new(8).with_failure(FailureModel::Constant(delta_pi)),
            Interleave::new(ToyBff::new(3, 32)),
        )
        .unwrap();
        let (mut fails, mut absent_hits, mut trials, mut absent) = (0u64, 0u64, 0u64, 0u64);
        let mut r = rng(79);
        for setup_seed in 0..1024u64 {
            let (kv, mut s) = setup(&red, 16, 3000 + setup_seed);
            for i in 0..16usize {
                let got = ask(&red, &mut s, &SyntheticKv::key(i), &mut r).unwrap();
                trials += 1;
                fails += u64::from(got.as_deref() != Some(&kv.value(i)[..]));
            }
            for i in 0..2u64 {
                absent += 1;
                let key = SyntheticKv::absent_key(setup_seed * 2 + i);
                absent_hits += u64::from(ask(&red, &mut s, &key, &mut r).unwrap().is_some());
            }
        }
        let (_, s) = setup(&red, 16, 3000);
        let b = red.bounds(&s.public).unwrap();
        let bound = b.delta.total.log2().exp2();
        claim_not_refuted("thm_hom_failure", fails, trials, bound).unwrap();
        rate_in("thm_hom_rate", fails, trials, 0.5 * delta_pi, bound).unwrap();
        claim_not_refuted(
            "thm_hom_absent",
            absent_hits,
            absent,
            b.xi.total.log2().exp2(),
        )
        .unwrap();
    }
}

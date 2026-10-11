//! Theorem 1 (`thm:generic`, Sigma_gen): `d` queries to one PIR instance on the flattened array.
//! Checks: counted costs, reduction structure, the bound grid including the Q-budget clause, the stateful
//! budget, and the keyword failure rate against `delta_R + d delta_Pi`.
mod support;
use keyword_pir_compose::*;
use keyword_pir_core::*;
use keyword_pir_testkit::stats::{claim_not_refuted, rate_in};
use keyword_pir_testkit::toys::*;
use keyword_pir_testkit::wrappers::{Counters, Counting};
use keyword_pir_testkit::*;
use support::*;

fn mock() -> Counting<MockPir> {
    Counting::new(MockPir::new(8))
}

/// Answer runs d times, each on a database of N cells; d queries, d answers.
fn counted<A: Adapter>(adapter: A) {
    let pir = mock();
    let c = pir.counters();
    let red = GenericReduction::new(pir, adapter);
    let (kv, mut s) = setup(&red, 100, 1);
    c.reset();
    let key = SyntheticKv::key(7);
    let got = ask(&red, &mut s, &key, &mut rng(2)).unwrap();
    assert_eq!(got.as_deref(), Some(&kv.value(7)[..]));
    let d = red.adapter().probes() as u64;
    let n = red.adapter().geometry(&s.public.adapter).total_cells();
    assert_eq!(Counters::get(&c.queries), d, "d queries");
    assert_eq!(Counters::get(&c.answers_sent), d, "d answers");
    assert_eq!(Counters::get(&c.answer_runs), d, "Answer runs d times");
    assert_eq!(
        c.cells_per_run(),
        vec![n; d as usize],
        "each run on a database of N cells"
    );
    let cost = red.cost(&s.public).unwrap();
    assert_eq!(
        (
            u64::from(cost.queries),
            u64::from(cost.answers),
            cost.answer_cells
        ),
        (d, d, d * n)
    );
    assert!((cost.work_multiple - d as f64).abs() < 1e-12, "work is d");
}

#[test]
fn counted_costs_over_the_adapters() {
    counted(ToyBff::default());
    counted(Interleave::new(ToyBff::default()));
    counted(Stack::new(Interleave::new(ToyBff::default())));
    counted(ToyCuckoo::default());
    counted(Stack::new(ToyCuckoo::default()));
    counted(ToyRibbon::default());
    counted(Interleave::new(ToyRibbon::default()));
}

/// The d PIR queries equal Pi.query at the flat position of Locate(k)_j, in order.
fn structure<A: Adapter>(adapter: A) {
    let red = GenericReduction::new(MockPir::new(8), adapter);
    let (_, mut s) = setup(&red, 80, 3);
    let pir = MockPir::new(8);
    for i in [0usize, 5, 40] {
        let key = SyntheticKv::key(i);
        let (qs, _) = red
            .query(&s.public, &mut s.client, &key, &mut rng(9))
            .unwrap();
        let mut probes = Vec::new();
        red.adapter().locate(&s.public.adapter, &key, &mut probes);
        let geo = red.adapter().geometry(&s.public.adapter);
        let mut cp = pir.client_init(&s.public.pir).unwrap();
        let mut r = rng(9);
        assert_eq!(qs.len(), probes.len());
        for (q, p) in qs.iter().zip(&probes) {
            let (want, _) = pir
                .query(&s.public.pir, &mut cp, geo.flat_index(p).unwrap(), &mut r)
                .unwrap();
            assert_eq!(q.to_bytes(), want.to_bytes());
        }
    }
}

#[test]
fn reduction_structure() {
    structure(ToyBff::default());
    structure(Interleave::new(ToyBff::default()));
    structure(Stack::new(ToyCuckoo::default()));
    structure(Interleave::new(ToyRibbon::default()));
}

fn xi_r(f: f64) -> f64 {
    (-f).exp2()
}

/// Independent re-derivation of Theorem 1 for `Lossy<ToyBff>` and a Constant(delta_pi) mock.
fn grid_point(d: u32, delta_pi: f64, delta_r: f64) {
    let pir = if delta_pi > 0.0 {
        MockPir::new(8).with_failure(FailureModel::Constant(delta_pi))
    } else {
        MockPir::new(8)
    };
    let adapter = Lossy::new(ToyBff::new(d, 32), delta_r);
    let red = GenericReduction::new(pir, adapter);
    let (_, s) = setup(&red, 60, 5);
    let b = red.bounds(&s.public).unwrap();
    let dd = f64::from(d);
    let want_delta = lg(delta_r + dd * delta_pi);
    let want_xi = lg(xi_r(32.0) + dd * delta_pi);
    assert!(
        same(b.delta.total.log2(), want_delta),
        "d={d} dpi={delta_pi} dr={delta_r}: {} vs {want_delta}",
        b.delta.total.log2()
    );
    assert!(
        same(b.xi.total.log2(), want_xi),
        "xi: {} vs {want_xi}",
        b.xi.total.log2()
    );
    assert_eq!((b.d, b.eps.instances, b.instances), (d, d, 1));
    assert_eq!(b.construction, ConstructionKind::Generic);
    for q in [0u64, 1, 2, 10] {
        assert_eq!(
            b.q_pi_required(q),
            u64::from(d) * (q + 1) - 1,
            "Q-budget of Theorem 1"
        );
    }
}

#[test]
fn bound_grid_including_the_q_budget() {
    for d in [2u32, 3, 4] {
        for delta_pi in [0.0, 0.02, 0.05] {
            for delta_r in [0.0, 0.01] {
                grid_point(d, delta_pi, delta_r);
            }
        }
    }
}

#[test]
fn stateful_budget_gives_floor_b_over_d_keyword_queries() {
    let d = 3u64;
    for budget in [10u64, 11, 12, 20] {
        let red = GenericReduction::new(MockPir::new(8).stateful(budget), ToyBff::default());
        let (kv, mut s) = setup(&red, 60, 6);
        let mut r = rng(1);
        let mut ok = 0;
        loop {
            match ask(&red, &mut s, &SyntheticKv::key(ok as usize), &mut r) {
                Ok(v) => {
                    assert_eq!(v.as_deref(), Some(&kv.value(ok as usize)[..]));
                    ok += 1;
                }
                Err(e) => {
                    assert_eq!(e.kind(), ErrorKind::Exhausted, "never a wrong value");
                    break;
                }
            }
            assert!(ok < 100);
        }
        assert_eq!(
            ok,
            budget / d,
            "exactly floor(B/d) complete keyword queries for B = {budget}"
        );
    }
    // Q_Pi >= d(Q+1) - 1 is the budget that supports Q keyword queries plus the hybrid query.
    let b = {
        let red = GenericReduction::new(MockPir::new(8), ToyBff::default());
        let (_, s) = setup(&red, 60, 6);
        red.bounds(&s.public).unwrap()
    };
    for q in [1u64, 2, 5] {
        assert_eq!(
            b.q_pi_required(q) / d,
            q,
            "a PIR budget of d(Q+1) - 1 supports Q keyword queries"
        );
    }
}

/// 2^14 keyword trials per (d, delta_Pi) from many small setups with fresh seeds (independence).
#[test]
fn keyword_failure_rate_respects_delta_r_plus_d_delta_pi() {
    for d in [2u32, 3] {
        for delta_pi in [0.02, 0.05] {
            let red = GenericReduction::new(
                MockPir::new(8).with_failure(FailureModel::Constant(delta_pi)),
                ToyBff::new(d, 32),
            );
            let (mut fails, mut absent_hits, mut trials, mut absent) = (0u64, 0u64, 0u64, 0u64);
            let mut r = rng(77);
            for setup_seed in 0..1024u64 {
                let (kv, mut s) = setup(&red, 16, 1000 + setup_seed);
                for i in 0..16usize {
                    let got = ask(&red, &mut s, &SyntheticKv::key(i), &mut r).unwrap();
                    trials += 1;
                    if got.as_deref() != Some(&kv.value(i)[..]) {
                        fails += 1;
                    }
                }
                for i in 0..2u64 {
                    absent += 1;
                    if ask(
                        &red,
                        &mut s,
                        &SyntheticKv::absent_key(setup_seed * 2 + i),
                        &mut r,
                    )
                    .unwrap()
                    .is_some()
                    {
                        absent_hits += 1;
                    }
                }
            }
            let (_, s) = setup(&red, 16, 1000);
            let b = red.bounds(&s.public).unwrap();
            let bound = b.delta.total.log2().exp2();
            claim_not_refuted("thm_generic_failure", fails, trials, bound).unwrap();
            // Failures of the d cells are independent, so the union bound is nearly tight: far below it
            // would mean the reduction double counts or drops a probe.
            assert!(
                fails as f64 / trials as f64
                    >= 0.5 * bound.min(1.0 - (1.0 - delta_pi).powi(d as i32)) * 0.5,
                "d={d} dpi={delta_pi}: {fails}/{trials}"
            );
            rate_in("thm_generic_rate", fails, trials, 0.5 * bound, bound).unwrap();
            claim_not_refuted(
                "thm_generic_absent",
                absent_hits,
                absent,
                b.xi.total.log2().exp2(),
            )
            .unwrap();
        }
    }
}

#[test]
fn absent_keys_give_none() {
    let red = GenericReduction::new(MockPir::new(8), Interleave::new(ToyBff::default()));
    let (_, mut s) = setup(&red, 100, 8);
    let mut r = rng(4);
    for i in 0..300u64 {
        assert_eq!(
            ask(&red, &mut s, &SyntheticKv::absent_key(i), &mut r).unwrap(),
            None
        );
    }
}

#[test]
fn a_short_query_or_answer_is_an_error_not_a_panic() {
    let red = GenericReduction::new(MockPir::new(8), ToyBff::default());
    let (_, s) = setup(&red, 40, 9);
    let e = red.answer(&s.public, &s.server, &vec![]).unwrap_err();
    assert_eq!(e.kind(), ErrorKind::Invariant);
}

/// T3: `recover` with fewer or more answers than queries is a typed error, never a panic or a `Some`.
#[test]
fn recover_with_a_wrong_answer_count_is_an_error_not_a_panic() {
    let red = GenericReduction::new(MockPir::new(8), ToyBff::default());
    let (_, mut s) = setup(&red, 40, 9);
    let key = SyntheticKv::key(3);
    for extra in [-1i32, 1] {
        let (q, st) = red
            .query(&s.public, &mut s.client, &key, &mut rng(2))
            .unwrap();
        let mut a = red.answer(&s.public, &s.server, &q).unwrap();
        if extra < 0 {
            a.pop();
        } else {
            a.push(a[0].clone());
        }
        let e = red.recover(&s.public, &mut s.client, st, &a).unwrap_err();
        assert_eq!(e.kind(), ErrorKind::Invariant, "{extra:+} answers");
    }
    let (_, st) = red
        .query(&s.public, &mut s.client, &key, &mut rng(2))
        .unwrap();
    let e = red
        .recover(&s.public, &mut s.client, st, &vec![])
        .unwrap_err();
    assert_eq!(e.kind(), ErrorKind::Invariant, "no answers");
}

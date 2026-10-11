//! Theorem 2 (`thm:partite`, Sigma_part): one PIR instance per partition, on `N_j` cells.
#![allow(clippy::err_expect)]
mod support;
use keyword_pir_compose::*;
use keyword_pir_core::*;
use keyword_pir_testkit::stats::{claim_not_refuted, rate_in};
use keyword_pir_testkit::toys::*;
use keyword_pir_testkit::wrappers::{Counters, Counting};
use keyword_pir_testkit::*;
use support::*;

fn run<A: Adapter + Partite>(adapter: A, equal: bool) {
    let pir = Counting::new(MockPir::new(8).with_equal_parts(equal));
    let c = pir.counters();
    let red = PartiteReduction::new(pir, adapter);
    let (kv, mut s) = setup(&red, 150, 1);
    let d = red.adapter().probes();
    let lens = red.adapter().geometry(&s.public.adapter).part_lens;
    assert_eq!(lens.len(), d);
    // d setups; instance j holds N_j cells, or the longest part's length when the PIR needs equal parts.
    assert_eq!(Counters::get(&c.setups), d as u64);
    let max = *lens.iter().max().unwrap();
    let seen: Vec<u64> = s
        .public
        .pirs
        .iter()
        .map(|p| red.pir().plan_for(p).unwrap().work.cells_processed)
        .collect();
    let want: Vec<u64> = lens.iter().map(|&l| if equal { max } else { l }).collect();
    assert_eq!(seen, want, "instance j on N_j cells");
    c.reset();
    let got = ask(&red, &mut s, &SyntheticKv::key(11), &mut rng(5)).unwrap();
    assert_eq!(got.as_deref(), Some(&kv.value(11)[..]));
    assert_eq!(
        c.cells_per_run(),
        want,
        "instance j runs Answer once on its own database"
    );
    assert_eq!(
        (Counters::get(&c.queries), Counters::get(&c.answers_sent)),
        (d as u64, d as u64)
    );
    let cost = red.cost(&s.public).unwrap();
    let padding = if equal {
        want.iter().sum::<u64>() - lens.iter().sum::<u64>()
    } else {
        0
    };
    assert_eq!(cost.padding_cells, padding, "padding is counted");
    assert_eq!(
        cost.answer_cells,
        want.iter().sum::<u64>(),
        "padding is counted in the cells processed"
    );
    assert_eq!(cost.n_cells, lens.iter().sum::<u64>());
}

#[test]
fn one_instance_per_partition_and_padding_counted() {
    for equal in [false, true] {
        run(Interleave::new(ToyBff::new(3, 32)), equal);
        run(Interleave::new(ToyBff::new(4, 32)), equal);
        run(Interleave::new(ToyRibbon::default()), equal);
        run(ToyCuckoo::default(), equal);
    }
}

#[test]
fn unequal_parts_appear_when_d_does_not_divide_s() {
    let a = Interleave::new(ToyBff::new(4, 32));
    let kv = store(300, "unequal");
    let codec = PayloadCodec::new(32, 16, PlainSpace::pow2(8).unwrap()).unwrap();
    let e = a
        .encode(&kv, &codec, &mut BuildCtx::new(Seed::from_u64(1)))
        .unwrap();
    let lens: Vec<u64> = e.db.parts().iter().map(CellArray::len).collect();
    assert!(
        lens.windows(2).any(|w| w[0] != w[1]),
        "S is not a multiple of d here: {lens:?}"
    );
}

#[test]
fn bounds_sum_the_instances_not_d_times_the_first() {
    // PerRow: delta_j = N_j * delta_row, so the sum over unequal parts is N * delta_row, not d * N_0 * delta_row.
    let delta_row = 1e-5;
    let red = PartiteReduction::new(
        MockPir::new(8).with_failure(FailureModel::PerRow(delta_row)),
        Interleave::new(ToyBff::new(4, 32)),
    );
    let (_, s) = setup(&red, 300, 2);
    let lens = red.adapter().geometry(&s.public.adapter).part_lens;
    assert!(lens.windows(2).any(|w| w[0] != w[1]));
    let b = red.bounds(&s.public).unwrap();
    let sum: f64 = lens.iter().map(|&l| l as f64 * delta_row).sum();
    let d_times_first = lens.len() as f64 * lens[0] as f64 * delta_row;
    let xi_r = (-32f64).exp2();
    assert!(
        same(b.delta.total.log2(), lg(sum)),
        "delta = delta_R + sum_j delta_j"
    );
    assert!(same(b.xi.total.log2(), lg(xi_r + sum)));
    assert!(
        (sum - d_times_first).abs() > 1e-9,
        "the test must tell the two apart"
    );
    assert_eq!((b.eps.instances, b.instances, b.d), (4, 4, 4));
    for q in [0u64, 1, 2, 10] {
        assert_eq!(b.q_pi_required(q), q, "Q <= Q_Pi");
    }
    assert_eq!(
        (b.overhead.pi_setup, b.overhead.pi_query_per_q_plus_one),
        (3, 3)
    );
}

#[test]
fn probe_j_goes_to_instance_j() {
    let red = PartiteReduction::new(MockPir::new(8), Interleave::new(ToyBff::default()));
    let (_, mut s) = setup(&red, 100, 3);
    let pir = MockPir::new(8);
    for i in [1usize, 9, 77] {
        let key = SyntheticKv::key(i);
        let (qs, _) = red
            .query(&s.public, &mut s.client, &key, &mut rng(6))
            .unwrap();
        let mut probes = Vec::new();
        red.adapter().locate(&s.public.adapter, &key, &mut probes);
        let mut r = rng(6);
        for (j, (q, p)) in qs.iter().zip(&probes).enumerate() {
            assert_eq!(p.part as usize, j);
            let mut cp = pir.client_init(&s.public.pirs[j]).unwrap();
            let (want, _) = pir
                .query(&s.public.pirs[j], &mut cp, p.pos, &mut r)
                .unwrap();
            assert_eq!(q.to_bytes(), want.to_bytes());
        }
    }
}

#[test]
fn stack_then_unstack_is_the_identity_on_probes() {
    let il = Interleave::new(ToyBff::default());
    let st = Stack::new(Interleave::new(ToyBff::default()));
    let kv = store(120, "stack");
    let codec = PayloadCodec::new(32, 16, PlainSpace::pow2(8).unwrap()).unwrap();
    let a = il
        .encode(&kv, &codec, &mut BuildCtx::new(Seed::from_u64(4)))
        .unwrap();
    let b = st
        .encode(&kv, &codec, &mut BuildCtx::new(Seed::from_u64(4)))
        .unwrap();
    let lens = il.geometry(&a.public).part_lens;
    for i in 0..120usize {
        let key = SyntheticKv::key(i);
        let (mut p1, mut p2) = (Vec::new(), Vec::new());
        il.locate(&a.public, &key, &mut p1);
        st.locate(&b.public, &key, &mut p2);
        for (x, y) in p1.iter().zip(&p2) {
            // un-stack: subtract the lengths of the parts before x.part
            let before: u64 = lens[..x.part as usize].iter().sum();
            assert_eq!((y.part, y.pos), (0, before + x.pos));
        }
    }
}

#[test]
fn partite_reduction_with_a_wrong_part_count_is_an_error() {
    // A partite adapter must produce d partitions: Setup refuses a database with another count.
    struct Odd(ToyCuckoo);
    impl Adapter for Odd {
        type Public = <ToyCuckoo as Adapter>::Public;
        type Private = ();
        fn name(&self) -> String {
            "odd".into()
        }
        fn probes(&self) -> usize {
            5
        }
        fn fingerprint_bits(&self) -> u32 {
            self.0.fingerprint_bits()
        }
        fn cell_width(&self, c: &PayloadCodec) -> u32 {
            self.0.cell_width(c)
        }
        fn encode(
            &self,
            kv: &dyn KvSource,
            c: &PayloadCodec,
            ctx: &mut BuildCtx,
        ) -> Result<Encoded<Self>> {
            let e = self.0.encode(kv, c, ctx)?;
            Ok(Encoded {
                db: e.db,
                public: e.public,
                private: (),
                report: e.report,
            })
        }
        fn codec(&self, pp: &Self::Public) -> PayloadCodec {
            self.0.codec(pp)
        }
        fn geometry(&self, pp: &Self::Public) -> Geometry {
            self.0.geometry(pp)
        }
        fn locate(&self, pp: &Self::Public, k: &[u8], o: &mut Vec<Probe>) {
            self.0.locate(pp, k, o)
        }
        fn decode(&self, pp: &Self::Public, k: &[u8], c: &[&[u16]]) -> Option<Vec<u8>> {
            self.0.decode(pp, k, c)
        }
        fn bounds(&self, pp: &Self::Public) -> AdapterBounds {
            self.0.bounds(pp)
        }
        fn plan(&self, s: StoreShape, c: &PayloadCodec) -> AdapterPlan {
            self.0.plan(s, c)
        }
    }
    impl Partite for Odd {}
    let red = PartiteReduction::new(MockPir::new(8), Odd(ToyCuckoo::default()));
    let kv = store(40, "odd");
    let e = red
        .setup(&kv, &mut BuildCtx::new(Seed::from_u64(1)), &mut rng(1))
        .err()
        .expect("must fail");
    assert_eq!(e.kind(), ErrorKind::Invariant);
}

/// T3: `recover` with fewer or more answers than queries is a typed error, never a panic or a `Some`.
#[test]
fn recover_with_a_wrong_answer_count_is_an_error_not_a_panic() {
    let red = PartiteReduction::new(MockPir::new(8), Interleave::new(ToyBff::default()));
    let (_, mut s) = setup(&red, 60, 9);
    let key = SyntheticKv::key(3);
    for extra in [-1i32, 1, 0] {
        let (q, st) = red
            .query(&s.public, &mut s.client, &key, &mut rng(2))
            .unwrap();
        let mut a = red.answer(&s.public, &s.server, &q).unwrap();
        match extra {
            -1 => {
                a.pop();
            }
            1 => a.push(a[0].clone()),
            _ => a.clear(),
        }
        let e = red.recover(&s.public, &mut s.client, st, &a).unwrap_err();
        assert_eq!(e.kind(), ErrorKind::Invariant, "answers changed by {extra}");
    }
}

/// T4: the keyword failure rate of Sigma_part respects `delta_R + sum_j delta_j`, and is not far below the
/// union bound (the d instances fail independently), so a reduction that drops or double counts an
/// instance is caught. 2^14 trials per (d, delta_Pi), from small setups with fresh seeds.
#[test]
fn keyword_failure_rate_respects_delta_r_plus_the_instance_sum() {
    for d in [2u32, 3] {
        for delta_pi in [0.02, 0.05] {
            let red = PartiteReduction::new(
                MockPir::new(8).with_failure(FailureModel::Constant(delta_pi)),
                Interleave::new(ToyBff::new(d, 32)),
            );
            let (mut fails, mut absent_hits, mut trials, mut absent) = (0u64, 0u64, 0u64, 0u64);
            let mut r = rng(78);
            for setup_seed in 0..1024u64 {
                let (kv, mut s) = setup(&red, 16, 2000 + setup_seed);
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
            let (_, s) = setup(&red, 16, 2000);
            let b = red.bounds(&s.public).unwrap();
            let bound = b.delta.total.log2().exp2();
            let exact = 1.0 - (1.0 - delta_pi).powi(d as i32);
            claim_not_refuted("thm_partite_failure", fails, trials, bound).unwrap();
            rate_in(
                "thm_partite_rate",
                fails,
                trials,
                0.5 * bound.min(exact),
                bound,
            )
            .unwrap();
            claim_not_refuted(
                "thm_partite_absent",
                absent_hits,
                absent,
                b.xi.total.log2().exp2(),
            )
            .unwrap();
        }
    }
}

//! The native RisePIR row on MockPir: `PartiteReduction<MockPir, Scf>` end to end.
use keyword_pir_compose::PartiteReduction;
use keyword_pir_core::rand_core::SeedableRng;
use keyword_pir_core::*;
use keyword_pir_scf::{Scf, SegmentRule};
use keyword_pir_testkit::wrappers::Counting;
use keyword_pir_testkit::*;
use rand_chacha::ChaCha20Rng;

fn scf(arity: u32, bucket: u32, f: u32) -> Scf {
    Scf::new(arity, bucket, f, SegmentRule::Pow2AtMostLoad(0.96)).unwrap()
}

fn mock() -> Counting<MockPir> {
    Counting::new(MockPir::new(9))
}

keyword_pir_conformance!(
    risepir_mock,
    PartiteReduction::new(mock(), scf(4, 1, 32)),
    counters = |r| r.pir().counters()
);
keyword_pir_conformance!(
    risepir_mock_arity2_bucket4,
    PartiteReduction::new(mock(), scf(2, 4, 32)),
    counters = |r| r.pir().counters()
);
keyword_pir_conformance!(
    risepir_mock_arity3,
    PartiteReduction::new(mock(), scf(3, 1, 32)),
    counters = |r| r.pir().counters()
);
keyword_pir_conformance!(
    risepir_mock_bucket2,
    PartiteReduction::new(mock(), scf(4, 2, 32)),
    counters = |r| r.pir().counters()
);

#[test]
fn present_and_absent_keys_end_to_end_and_plan_sizes() {
    let red = PartiteReduction::new(mock(), scf(4, 1, 64));
    let kv = SyntheticKv::new(3000, 32, "native");
    let mut ctx = BuildCtx::new(Seed::from_u64(3));
    let mut rng = ChaCha20Rng::seed_from_u64(4);
    let mut s = red.setup(&kv, &mut ctx, &mut rng).unwrap();
    let mut ask = |key: &[u8]| {
        let (q, st) = red.query(&s.public, &mut s.client, key, &mut rng).unwrap();
        let a = red.answer(&s.public, &s.server, &q).unwrap();
        red.recover(&s.public, &mut s.client, st, &a).unwrap()
    };
    for i in (0..3000).step_by(7) {
        assert_eq!(ask(&SyntheticKv::key(i)).as_deref(), Some(&kv.value(i)[..]));
    }
    for i in 0..200 {
        assert_eq!(ask(&SyntheticKv::absent_key(i)), None);
    }
    // the plan at the store shape equals the built cost columns (4 instances, 1 query each)
    let plan = red
        .plan(&StoreShape {
            m: 3000,
            value_bytes: 32,
        })
        .unwrap();
    let built = red.cost(&s.public).unwrap();
    assert_eq!(
        (plan.cost.instances, plan.cost.queries, plan.cost.answers),
        (4, 4, 4)
    );
    assert_eq!(plan.cost.n_cells, built.n_cells);
    assert_eq!(plan.cost.w, built.w);
}

#[test]
fn paper_point_plan_is_the_d45_configuration() {
    let red = PartiteReduction::new(mock(), scf(4, 1, 64));
    let p = red
        .plan(&StoreShape {
            m: 1_000_000,
            value_bytes: 256,
        })
        .unwrap();
    assert_eq!(p.cost.n_cells, 4 * 262_144);
    assert!((p.cost.expansion - 1.048576).abs() < 1e-12);
    assert_eq!((p.cost.instances, p.cost.w), (4, 235));
    // (4, 1): each of the d = 4 instances answers w elements of 4 bytes, 4 w 4 = 3 760 B in
    // payload bytes (RisePIR's own code adds a 12-byte header per wire object, D79).
    assert_eq!(
        u64::from(p.cost.instances) * u64::from(p.cost.w) * 4,
        940 * 4
    );
    assert_eq!(940u64 * 4, 3760);
    assert_eq!(p.bounds.d, 4);
}

/// The paper run's configuration (D110, the `risepir-s` and `risepir-f` recipes): arity 2, bucket 4.
#[test]
fn paper_run_configuration_plan() {
    let red = PartiteReduction::new(mock(), scf(2, 4, 64));
    let p = red
        .plan(&StoreShape {
            m: 1_000_000,
            value_bytes: 256,
        })
        .unwrap();
    assert_eq!(p.cost.n_cells, 2 * 131_072);
    assert!((p.cost.expansion - 1.048576).abs() < 1e-12);
    assert_eq!((p.cost.instances, p.cost.w), (2, 235));
    assert_eq!(p.bounds.d, 2);
}

/// A store the segment rule cannot size is an unbuildable layout: the plan has empty parts and an infinite
/// expansion, never a capped table with `e < 1` (F-ADPB-04), and the keyword-level plan is refused.
#[test]
fn plan_beyond_the_sizing_limit_is_refused() {
    let shape = StoreShape {
        m: 1 << 34,
        value_bytes: 256,
    };
    let a = scf(2, 4, 64);
    let c = PayloadCodec::new(64, 256, PlainSpace::pow2(9).unwrap()).unwrap();
    let p = a.plan(shape, &c);
    assert_eq!(p.parts, vec![0; 2]);
    assert!(p.expansion >= 1.0, "e = {}", p.expansion);
    for m in [1u64 << 30, 1 << 32, 1 << 34, u64::MAX] {
        let p = a.plan(StoreShape { m, ..shape }, &c);
        assert!(p.expansion >= 1.0, "m = {m}: e = {}", p.expansion);
    }
    let red = PartiteReduction::new(mock(), a);
    assert!(red.plan(&shape).is_err());
}

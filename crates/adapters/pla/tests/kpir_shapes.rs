//! The KPIR-index shape pins through `WholeRows::plan` (shape kpir, slack 1; D46), and the native
//! KPIR-index row on MockPir: `LinearReduction<MockPir, WholeRows<Pla>>`.
use keyword_pir_compose::{LinearReduction, RowShape, WholeRows};
use keyword_pir_core::rand_core::SeedableRng;
use keyword_pir_core::*;
use keyword_pir_pla::Pla;
use keyword_pir_testkit::wrappers::Counting;
use keyword_pir_testkit::*;
use rand_chacha::ChaCha20Rng;

fn kpir(eps: u32, f: u32) -> WholeRows<Pla> {
    WholeRows::new(Pla::new(eps, f).unwrap(), RowShape::Kpir, 1).unwrap()
}

/// `(rows, stride, lanes, e)` at m = 10^6, eps = 4, f = 64.
fn shape(kappa: u32, value_bytes: u32) -> (u32, u32, u32, f64) {
    let a = kpir(4, 64);
    let c = PayloadCodec::new(64, value_bytes, PlainSpace::pow2(kappa).unwrap()).unwrap();
    let p = a.plan(
        StoreShape {
            m: 1_000_000,
            value_bytes,
        },
        &c,
    );
    let (rows, stride) = a.layout(1_000_000, 11, c.width()).unwrap();
    assert_eq!(rows, p.rows);
    assert_eq!(p.cell_width, c.width());
    (p.rows, stride, p.lanes, p.expansion)
}

/// Port map 4.5 / `matches_mpc4j_byte_geometry`, with kappa pinned instead of chosen.
#[test]
fn kpir_index_shape_pins() {
    let (rows, stride, lanes, e) = shape(9, 256);
    assert_eq!((rows, stride, lanes), (15_330, 66, 77));
    assert_eq!(format!("{e:.4}"), "1.1804");
    // 1 kB at kappa = 9 (D111) has w = 918, L = 45; kappa 8 is the CANS-era override (the baseline's own noise
    // rule, which D111 dropped), pinned here only as the baseline's geometry
    let (rows, stride, lanes, e) = shape(8, 1024);
    assert_eq!((rows, stride, lanes), (32_125, 32, 43));
    assert_eq!(format!("{e:.4}"), "1.3814");
    let (rows, stride, lanes, e) = shape(9, 1024);
    assert_eq!((rows, stride, lanes), (30_299, 34, 45));
    assert_eq!(format!("{e:.4}"), "1.3635");
    // the other two rows of the baseline's golden table
    assert_eq!(shape(9, 32).0, 6_000);
    assert_eq!(shape(9, 32).1, 167);
    assert_eq!(shape(9, 32).2, 178);
    assert_eq!(format!("{:.4}", shape(9, 32).3), "1.0680");
    let (rows, stride, lanes, e) = shape(8, 256);
    assert_eq!((rows, stride, lanes), (16_249, 62, 73));
    assert_eq!(format!("{e:.4}"), "1.1862");
}

/// Slack 1 repeats exactly the baseline's `2 eps + 3` cells: lanes = stride + d - 1 + 1 with d = 11.
#[test]
fn slack_one_reproduces_the_baseline_repetition() {
    let (_, stride, lanes, _) = shape(9, 256);
    assert_eq!(lanes, stride + 11);
    // slack 0 (`tight`) is smaller: it drops the dead lane and the unneeded rows
    let tight = WholeRows::new(Pla::new(4, 64).unwrap(), RowShape::Tight, 0).unwrap();
    let c = PayloadCodec::new(64, 256, PlainSpace::pow2(9).unwrap()).unwrap();
    let p = tight.plan(
        StoreShape {
            m: 1_000_000,
            value_bytes: 256,
        },
        &c,
    );
    assert_eq!(p.lanes, stride + 10);
    assert!(p.expansion < 1.1804);
}

fn mock() -> Counting<MockPir> {
    Counting::new(MockPir::new(9))
}

keyword_pir_conformance!(
    kpir_index_mock,
    LinearReduction::new(mock(), kpir(4, 32)).unwrap(),
    counters = |r| r.pir().counters()
);
// eps = 8 as well as 4. Not eps = 1: `built_linear_plan` (compose) takes the map size from the
// adapter's *model* and derives the seed bytes by subtraction, which saturates when the model
// overshoots the learned map (eps = 1: model 0.2 m segments, learned fewer; D96, #30).
keyword_pir_conformance!(
    kpir_index_mock_eps8,
    LinearReduction::new(mock(), kpir(8, 32)).unwrap(),
    counters = |r| r.pir().counters()
);

#[test]
fn native_row_present_and_absent_and_plan_sizes() {
    let red = LinearReduction::new(mock(), kpir(4, 64)).unwrap();
    let kv = SyntheticKv::new(4000, 32, "native");
    let mut ctx = BuildCtx::new(Seed::from_u64(3));
    let mut rng = ChaCha20Rng::seed_from_u64(4);
    let mut s = red.setup(&kv, &mut ctx, &mut rng).unwrap();
    let mut ask = |key: &[u8]| {
        let (q, st) = red.query(&s.public, &mut s.client, key, &mut rng).unwrap();
        let a = red.answer(&s.public, &s.server, &q).unwrap();
        red.recover(&s.public, &mut s.client, st, &a).unwrap()
    };
    for i in (0..4000).step_by(11) {
        assert_eq!(ask(&SyntheticKv::key(i)).as_deref(), Some(&kv.value(i)[..]));
    }
    for i in 0..200 {
        assert_eq!(ask(&SyntheticKv::absent_key(i)), None);
    }
    let plan = red
        .plan(&StoreShape {
            m: 4000,
            value_bytes: 32,
        })
        .unwrap();
    let built = red.cost(&s.public).unwrap();
    assert_eq!((plan.cost.rho, plan.cost.lanes), (built.rho, built.lanes));
    assert_eq!((plan.cost.queries, plan.cost.answers), (1, 1));
    assert_eq!(plan.cost.query_bytes, built.query_bytes);
    assert_eq!(plan.cost.answer_bytes, built.answer_bytes);
    // the planned map is the model (0.01297 m segments). The built cost report takes the model too, not the
    // learner's count (D96, #30), so only positivity is asserted here, not equality with `PlaPublic::map_bytes`
    assert!(built.client_map_bytes > 0 && plan.cost.client_map_bytes > 0);
}

#[test]
fn paper_point_plan_is_the_kpir_index_row() {
    let red = LinearReduction::new(mock(), kpir(4, 64)).unwrap();
    let p = red
        .plan(&StoreShape {
            m: 1_000_000,
            value_bytes: 256,
        })
        .unwrap();
    assert_eq!(
        (p.cost.rho, p.cost.lanes, p.cost.w),
        (Some(15_330), Some(77), 235)
    );
    assert_eq!((p.cost.queries, p.cost.answers), (1, 1));
    assert_eq!(p.cost.client_map_bytes, 12_970 * 24); // 311.3 kB, the model constant
    // Public header 60 + WholeRows layout 12 + the store size m (8)
    assert_eq!(p.cost.adapter_seed_bytes, 60 + 12 + 8);
}

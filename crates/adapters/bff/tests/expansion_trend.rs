//! The BFF half of `app:anylane` (the other half is `keyword-pir-ribbon/tests/app_anylane.rs`): the
//! binary fuse filter's expansion `e = N / m` grows as the array shrinks, i.e. it decreases with `m`
//! towards its floors 1.125 (arity 3) and 1.075 (arity 4). Checked on the analytic geometry over decades of
//! `m`, and on built filters at tiny `m`.
use keyword_pir_bff::{Bff, BffGeometry};
use keyword_pir_core::*;
use keyword_pir_testkit::*;

#[test]
fn bff_expansion_grows_as_the_array_shrinks() {
    // Analytic: e(m) falls with m on decades, towards the floors.
    for (arity, floor) in [(3u32, 1.125f64), (4, 1.075)] {
        let e = |m: u64| {
            let g = BffGeometry::for_keys(arity, m).unwrap();
            f64::from(g.array_len()) / m as f64
        };
        let decades: Vec<f64> = (3..=7).map(|k| e(10u64.pow(k))).collect();
        for w in decades.windows(2) {
            assert!(
                w[0] >= w[1],
                "arity {arity}: e must not grow with m: {decades:?}"
            );
        }
        assert!(decades[0] > decades[4] + 0.02, "arity {arity}: {decades:?}");
        assert!(decades.iter().all(|&x| x >= floor - 1e-9));
        assert!(
            (decades[4] - floor).abs() < 0.06,
            "arity {arity}: {decades:?}"
        );
    }
}

#[test]
fn built_bff_expansion_follows_the_same_trend_at_tiny_scale() {
    for arity in [3u32, 4] {
        let a = Bff::new(arity, 32).unwrap();
        let mut es = Vec::new();
        for m in [100usize, 1_000, 10_000] {
            let kv = SyntheticKv::new(m, 16, "app-anylane-bff");
            let codec = PayloadCodec::new(32, 16, PlainSpace::pow2(9).unwrap()).unwrap();
            let e = a
                .encode(&kv, &codec, &mut BuildCtx::new(Seed::from_u64(m as u64)))
                .unwrap();
            es.push(e.db.total_cells() as f64 / m as f64);
        }
        assert!(es[0] > es[1] && es[1] > es[2], "arity {arity}: {es:?}");
    }
}

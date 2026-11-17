//! The plan of `SpiralPir`: closed-form sizes, work and both bounds, at the conformance set and at the named
//! configurations, against the numbers of the source (`interleaved-bff-pir` `presets.rs` @ `7e440a7`).
use keyword_pir_core::{DbShape, IndexPir, PlainSpace};
use keyword_pir_spiral::noise::{Model, log2_failure};
use keyword_pir_spiral::presets::{L256, L1024, TINY};
use keyword_pir_spiral::{PAPER_BOUND_LABEL, RUST_BOUND_LABEL, SpiralPir};

fn shape(kappa: u32, cells: u64, width: u32) -> DbShape {
    DbShape {
        cells,
        width,
        space: PlainSpace::pow2(kappa).unwrap(),
    }
}

#[test]
fn the_conformance_set_is_valid_and_far_below_2_pow_minus_30() {
    let pir = SpiralPir::new(TINY).unwrap();
    assert_eq!(pir, SpiralPir::tiny());
    // Every shape the suites reach: 1 item (dim0 = 1, nu2 = 0) up to the template's 512 items.
    for cells in [1, 7, 64, 683, 1000, 4097, 65_536, 128 * 4 * 682] {
        let plan = pir.plan(&shape(8, cells, 3)).unwrap();
        let (paper, alt) = (plan.bounds.paper, plan.bounds.alt.unwrap());
        assert_eq!(paper.label, PAPER_BOUND_LABEL);
        assert_eq!(alt.label, RUST_BOUND_LABEL);
        assert_eq!(paper.delta, paper.delta_lin);
        assert_eq!(alt.delta, alt.delta_lin);
        assert!(paper.delta.log2() < -100.0, "{cells}: {paper:?}");
        assert!(alt.delta.log2() < -100.0, "{cells}: {alt:?}");
    }
}

#[test]
fn bounds_are_the_noise_estimators_at_the_shape_as_built() {
    let pir = SpiralPir::tiny();
    // 4097 cells of 3 elements: 7 items, nu2 = 2, dim0 = 2.
    let plan = pir.plan(&shape(8, 4097, 3)).unwrap();
    let mut cfg = TINY;
    (cfg.dim0, cfg.nu2) = (2, 2);
    assert_eq!(
        plan.bounds.paper.delta.log2(),
        log2_failure(&cfg, 1, Model::Paper).min(0.0)
    );
    assert_eq!(
        plan.bounds.alt.unwrap().delta.log2(),
        log2_failure(&cfg, 1, Model::Rust5b).min(0.0)
    );
}

/// `spiral-l256-d3`, `full` mode: the source records `items_real = 41871`, `dim0 = 655`, `nu2 = 6`,
/// 18944 response bytes, 5,046,304 public-parameter bytes and `log2 delta` (paper) `-54.9115`.
#[test]
fn l256_reproduces_the_studys_full_mode() {
    let pir = SpiralPir::l256();
    assert_eq!(pir.config(), &L256);
    // 1,130,496 filter cells of 302 elements: Lambda = 27, 41871 items.
    let plan = pir.plan(&shape(7, 1_130_496, 302)).unwrap();
    assert_eq!(plan.arrangement.rows, 41_871);
    assert_eq!(plan.arrangement.lanes, 27);
    assert_eq!(plan.sizes.query, 16_416);
    assert_eq!(plan.sizes.answer, 18_944);
    assert_eq!(plan.sizes.upload, 5_046_304);
    assert_eq!((plan.sizes.hint, plan.sizes.partial), (0, 0));
    let paper = plan.bounds.paper.delta.log2();
    assert!((paper - -54.911_500_226_108_03).abs() < 1e-6, "{paper}");
    assert!(plan.bounds.alt.unwrap().delta.log2() < -40.0);
    // The padded database the server holds: dim0 * 2^nu2 = 655 * 64 items of 4 * 2048 words.
    assert_eq!(plan.work.macs, 655 * 64 * 4 * 2048);
    assert_eq!(plan.work.cells_processed, 655 * 64 * 27);
}

/// `spiral-l1024-d3`, `full` mode as built (`nu2 = 8`, `dim0 = 736`): the source's 22016 response bytes.
#[test]
fn l1024_has_the_studys_query_and_response() {
    let pir = SpiralPir::l1024();
    assert_eq!(pir.config(), &L1024);
    let plan = pir.plan(&shape(7, 1_130_496, 1180)).unwrap();
    assert_eq!(plan.arrangement.rows, 188_416);
    assert_eq!(plan.arrangement.lanes, 6);
    assert_eq!(plan.sizes.query, 16_416);
    assert_eq!(plan.sizes.answer, 22_016);
    assert!(plan.bounds.paper.delta.log2() < -40.0);
    assert!(plan.bounds.alt.unwrap().delta.log2() < -40.0);
}

#[test]
fn the_pir_declares_a_keyed_hintless_scheme_without_a_claim() {
    use keyword_pir_core::Caps;
    let info = SpiralPir::tiny().info();
    assert_eq!(info.id, "spiral");
    assert_eq!(info.citation, "menon2022spiral");
    assert!(info.caps.contains(Caps::HINTLESS) && info.caps.contains(Caps::CLIENT_KEYS));
    assert!(!info.caps.contains(Caps::ADDITIVE) && !info.caps.contains(Caps::LINEAR_ANSWER));
    assert!(info.security.is_none());
}

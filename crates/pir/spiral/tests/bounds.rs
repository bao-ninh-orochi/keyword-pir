//! The plan of `SpiralPir`: closed-form sizes, work and both bounds, at the conformance set and at the named
//! configurations (ring degree 4096, P14), against the numbers of the parameter study (`P-SPIRAL-study.md`, family F1,
//! its `dualx` search under the exact gadget digit: `out/pspiral-search-F1-{256,1024}-dualx.tsv`, columns
//! `log2d_paper_exactdig` and `log2d_x32_exactdig`, two decimals).
use keyword_pir_core::{DbShape, IndexPir, PlainSpace};
use keyword_pir_spiral::noise::{Model, log2_failure, meets_target};
use keyword_pir_spiral::presets::{L256, L1024, TINY};
use keyword_pir_spiral::{PAPER_BOUND_LABEL, RUST_BOUND_LABEL, SpiralConfig, SpiralPir};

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
    for cells in [1, 7, 64, 683, 1000, 4097, 65_536, 128 * 4 * 1365] {
        let plan = pir.plan(&shape(8, cells, 3)).unwrap();
        let (paper, alt) = (plan.bounds.paper, plan.bounds.alt.unwrap());
        assert_eq!(paper.label, PAPER_BOUND_LABEL);
        assert_eq!(alt.label, RUST_BOUND_LABEL);
        assert_eq!(paper.delta, paper.delta_lin);
        assert_eq!(alt.delta, alt.delta_lin);
        assert!(paper.delta.log2() < -60.0, "{cells}: {paper:?}");
        assert!(alt.delta.log2() < -60.0, "{cells}: {alt:?}");
    }
    // The template shape is the noisiest one: about 2^-90.8 (paper) and 2^-226.6 (x32).
    let plan = pir.plan(&shape(8, 128 * 4 * 1365, 3)).unwrap();
    assert!((plan.bounds.paper.delta.log2() - -90.8).abs() < 0.05);
    assert!((plan.bounds.alt.unwrap().delta.log2() - -226.6).abs() < 0.05);
}

#[test]
fn bounds_are_the_noise_estimators_at_the_shape_as_built() {
    let pir = SpiralPir::tiny();
    // 8191 cells of 3 elements: Lambda = 1365, 7 items, nu2 = 2, dim0 = 2.
    let plan = pir.plan(&shape(8, 8191, 3)).unwrap();
    assert_eq!(plan.arrangement.rows, 7);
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

/// `L256` at `N = 10^6` cells of 256 bytes: `w = ceil((64 + 8 * 256) / 4) = 528` elements, `Lambda = 16384 / 528 = 31`
/// cells per item, 32259 items, `nu2 = 6`, `dim0 = ceil(32259 / 64) = 505`. The study's row (`front`, `2 4 6 505
/// 8 3 5 20 19`): paper `-60.20`, `x32` `-152.66`, answer 31744, upload 6815776.
#[test]
fn l256_reproduces_the_studys_dualx_row() {
    let pir = SpiralPir::l256();
    assert_eq!(pir.config(), &L256);
    let plan = pir.plan(&shape(4, 1_000_000, 528)).unwrap();
    assert_eq!(plan.arrangement.rows, 32_259);
    assert_eq!(plan.arrangement.lanes, 31);
    assert_eq!(plan.sizes.query, 32 + 4096 * 8);
    assert_eq!(plan.sizes.query, 32_800);
    // (19 * 2 * 4096 + (4 + 2) * 4 * 4096) / 8 bytes.
    assert_eq!(plan.sizes.answer, 31_744);
    // 32 + 8 * 4096 * (n^2 t_conv + g t_left + (stop_round + 1) t_right + 2 t_conv)
    //    = 32 + 32768 * (12 + 10 * 5 + 7 * 20 + 6), g = 10, stop_round = 6.
    assert_eq!(plan.sizes.upload, 32 + 32_768 * 208);
    assert_eq!(plan.sizes.upload, 6_815_776);
    assert_eq!((plan.sizes.hint, plan.sizes.partial), (0, 0));
    let (paper, alt) = (
        plan.bounds.paper.delta.log2(),
        plan.bounds.alt.unwrap().delta.log2(),
    );
    assert!((paper - -60.20).abs() < 0.005, "{paper}");
    assert!((alt - -152.66).abs() < 0.005, "{alt}");
    assert!(paper.max(alt) <= -40.0);
    // The padded database the server holds: dim0 * 2^nu2 = 505 * 64 items of 4 * 4096 words.
    assert_eq!(plan.work.macs, 505 * 64 * 4 * 4096);
    assert_eq!(plan.work.cells_processed, 505 * 64 * 31);
}

/// `L1024` at `N = 10^6` cells of 1024 bytes: `w = ceil((64 + 8 * 1024) / 5) = 1652`, `Lambda = 16384 / 1652 = 9`,
/// 111112 items, `nu2 = 7`, `dim0 = 869`. The study's row (`front`, `2 5 7 869 9 3 6 32 19`): paper `-97.46`,
/// `x32` `-103.78`, answer 33792, upload 10092576.
#[test]
fn l1024_reproduces_the_studys_dualx_row() {
    let pir = SpiralPir::l1024();
    assert_eq!(pir.config(), &L1024);
    let plan = pir.plan(&shape(5, 1_000_000, 1652)).unwrap();
    assert_eq!(plan.arrangement.rows, 111_112);
    assert_eq!(plan.arrangement.lanes, 9);
    assert_eq!(plan.sizes.query, 32_800);
    // (19 * 2 * 4096 + (5 + 2) * 4 * 4096) / 8 bytes.
    assert_eq!(plan.sizes.answer, 33_792);
    // 32 + 32768 * (12 + 11 * 6 + 7 * 32 + 6), g = 11, stop_round = 6.
    assert_eq!(plan.sizes.upload, 32 + 32_768 * 308);
    assert_eq!(plan.sizes.upload, 10_092_576);
    let (paper, alt) = (
        plan.bounds.paper.delta.log2(),
        plan.bounds.alt.unwrap().delta.log2(),
    );
    assert!((paper - -97.46).abs() < 0.005, "{paper}");
    assert!((alt - -103.78).abs() < 0.005, "{alt}");
    assert!(paper.max(alt) <= -40.0);
    assert_eq!(plan.work.macs, 869 * 128 * 4 * 4096);
}

/// The sets of the study's first search (shipped gadget digit) fail with the digit the code uses: the reason `L256`
/// and `L1024` are not `7/3/4/20` and `8/3/6/20` (study columns `log2d_{paper,x32}_exactdig`: `-4.14`/`-34.06` and
/// `-1.03`/`-21.11`).
#[test]
fn the_sets_of_the_first_search_fail_under_the_exact_digit() {
    for (cfg, paper, alt) in [
        (
            SpiralConfig {
                kappa: 4,
                nu2: 6,
                dim0: 505,
                t_gsw: 7,
                t_conv: 3,
                t_exp_left: 4,
                t_exp_right: 20,
                ..L256
            },
            -4.14,
            -34.06,
        ),
        (
            SpiralConfig {
                kappa: 5,
                nu2: 7,
                dim0: 869,
                t_gsw: 8,
                t_conv: 3,
                t_exp_left: 6,
                t_exp_right: 20,
                ..L1024
            },
            -1.03,
            -21.11,
        ),
    ] {
        let p = log2_failure(&cfg, 1, Model::Paper);
        let a = log2_failure(&cfg, 1, Model::Rust5b);
        assert!((p - paper).abs() < 0.005, "{p}");
        assert!((a - alt).abs() < 0.005, "{a}");
        assert!(!meets_target(&cfg, 1));
    }
}

#[test]
fn the_pir_declares_a_keyed_hintless_scheme_with_the_p10_claim() {
    use keyword_pir_core::Caps;
    for pir in [SpiralPir::tiny(), SpiralPir::l256(), SpiralPir::l1024()] {
        let info = pir.info();
        assert_eq!(info.id, "spiral");
        assert_eq!(info.citation, "menon2022spiral");
        assert!(info.caps.contains(Caps::HINTLESS) && info.caps.contains(Caps::CLIENT_KEYS));
        assert!(!info.caps.contains(Caps::ADDITIVE) && !info.caps.contains(Caps::LINEAR_ANSWER));
        let claim = info
            .security
            .expect("every set runs on the 128-bit lattice");
        assert_eq!(claim.bits, 128.0);
        assert!(claim.assumption.contains("d=4096"), "{}", claim.assumption);
        assert!(claim.assumption.contains("7d59f86"));
        assert!(claim.assumption.contains("244.8"));
    }
}

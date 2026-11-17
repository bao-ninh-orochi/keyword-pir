//! P10: the error distributions of the presets are the ones the full lattice estimator rated at 128.77 bits (ring 1,
//! std 4.5) and 129.65 bits (ring 2 at `D2 = 512`, std 110), `reports/S0-security.md` section 5.2. The tests check the
//! constants, that the discrete-Gaussian sampler draws from them, that the correctness bound still holds, and that
//! the security claim is present exactly at these parameters (the study's old widths, in `tests/common`, give none).
mod common;
use keyword_pir_core::rand_core::SeedableRng;
use keyword_pir_core::{DbShape, IndexPir};
use keyword_pir_respire::presets::*;
use keyword_pir_respire::respire::math::discrete_gaussian::DiscreteGaussian;
use keyword_pir_respire::respire::scheme::RespireParamsExpanded;
use keyword_pir_respire::{RespirePir, RespireShape, respire};
use rand_chacha::ChaCha20Rng;

const SQRT_2PI: f64 = 2.506_628_274_631_000_7;

fn std_of(width_millionths: u64) -> f64 {
    width_millionths as f64 / 1e6 / SQRT_2PI
}

#[test]
fn the_widths_are_the_p10_standard_deviations() {
    // Rounded up to the next millionth, so the standard deviation is never below the estimated one.
    for (width, want) in [
        (ERROR_WIDTH_MILLIONTHS, 4.5),
        (L256_D3.error_width_compress_millionths, 110.0),
        (L256_D3.secret_width_compress_millionths, 110.0),
    ] {
        let s = std_of(width);
        assert!(
            s >= want && s - want < want * 1e-5,
            "width {width}: std {s}"
        );
    }
    assert_eq!(L256_D4.error_width_compress_millionths, 275_730_000);
    assert_eq!(DEV.error_width_compress_millionths, 275_730_000);
    // The `D2 = 2048` sets keep the study's width (355 bits, section 3.2).
    assert_eq!(L1024_D3.error_width_compress_millionths, 2_001_000);
    assert_eq!(L1024_D4.secret_width_compress_millionths, 2_001_000);
    for p in [L256_D3_FULL, L1024_D3_FULL, DEV_SHAPE, TOY_SHAPE] {
        assert_eq!(p.ERROR_WIDTH_VEC_MILLIONTHS, ERROR_WIDTH_MILLIONTHS);
        assert_eq!(p.SECRET_WIDTH_VEC_MILLIONTHS, ERROR_WIDTH_MILLIONTHS);
    }
}

/// The sampler at the new widths: support within 8 widths, mean 0, standard deviation as estimated (fixed seed).
fn moments<const W: u64>(n: usize, seed: u64) -> (f64, f64, i64) {
    let mut rng = ChaCha20Rng::seed_from_u64(seed);
    let (mut sum, mut sq, mut max) = (0f64, 0f64, 0i64);
    for _ in 0..n {
        let x = DiscreteGaussian::sample::<_, W>(&mut rng);
        sum += x as f64;
        sq += (x as f64) * (x as f64);
        max = max.max(x.abs());
    }
    let mean = sum / n as f64;
    (mean, (sq / n as f64 - mean * mean).sqrt(), max)
}

#[test]
fn the_sampler_draws_the_new_widths() {
    let n = 400_000;
    let (mean, sd, max) = moments::<11_279_828>(n, 1);
    assert!(mean.abs() < 0.03, "mean {mean}");
    assert!((sd - 4.5).abs() < 0.03, "std {sd}");
    assert!(max <= (11.279_828f64 * 8.0).ceil() as i64);
    // Ring 2: std 110, support up to ceil(8 * 275.73) = 2206 (probability of the cut below 2^-64 at 9.3 std).
    let (mean, sd, max) = moments::<275_730_000>(n, 2);
    assert!(mean.abs() < 1.0, "mean {mean}");
    assert!((sd - 110.0).abs() < 0.8, "std {sd}");
    assert!(max <= 2206 && max > 3 * 110, "max {max}");
}

/// `log2 delta` of one answer at a shape, through the plan (the estimator of `noise.rs`).
fn log2_delta<S: RespireShape>() -> f64 {
    let pir = RespirePir::<S>::new().unwrap().with_limits(PRESET_LIMITS);
    let shape = DbShape {
        cells: 10,
        width: 10,
        space: pir.plain_space(),
    };
    pir.plan(&shape).unwrap().bounds.paper.delta.log2()
}

/// Study widths, for the negative control and the old/new comparison: dev shape with the old error widths.
const OLD_DEV: RespireParamsExpanded = common::DEV_PART;
type OldDev = respire!(OLD_DEV);

#[test]
fn the_correctness_bound_still_holds_at_every_preset() {
    // Old log2 delta (study widths) in the comments: -70.6, -82.9, -112.3, -114.0, -79.6, -102.0.
    for (name, d) in [
        ("l256d3", log2_delta::<L256D3Full>()),
        ("l256d4", log2_delta::<L256D4Full>()),
        ("l1024d3", log2_delta::<L1024D3Full>()),
        ("l1024d4", log2_delta::<L1024D4Full>()),
        ("dev", log2_delta::<DevShape>()),
        ("toy", log2_delta::<ToyShape>()),
    ] {
        assert!(d <= -40.0, "{name}: log2 delta {d}");
    }
    // The old widths were better for correctness (smaller noise): the new ones cost bits, not safety.
    assert!(log2_delta::<OldDev>() < log2_delta::<DevShape>());
}

fn claim<S: RespireShape>() -> Option<keyword_pir_core::SecurityClaim> {
    RespirePir::<S>::new().unwrap().info().security
}

#[test]
fn the_security_claim_is_present_exactly_at_the_p10_parameters() {
    for c in [
        claim::<L256D3Full>(),
        claim::<L256D4Full>(),
        claim::<L1024D3Full>(),
        claim::<L1024D4Full>(),
        claim::<DevShape>(),
        claim::<ToyShape>(),
    ] {
        let c = c.expect("a claim at the P10 parameters");
        assert_eq!(c.bits, 128.0);
        assert!(c.assumption.contains("P10") && c.assumption.contains("7d59f86"));
    }
    // Negative control: the study's old widths carry no claim.
    assert!(claim::<OldDev>().is_none());
}

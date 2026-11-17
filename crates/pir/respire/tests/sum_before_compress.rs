//! Claim: the merge must sum the pre-Compress encodings. (1) The
//! measured pre-Compress noise of `d` summed answers grows like `√d` (independent
//! errors add in variance), and stays below the estimator's bound. (2) Compress
//! adds a gadget and a rounding term that do not scale with `d`, so summing
//! *finished* answers (after Compress) pays them `d` times: on deterministic stress
//! parameters (the development preset with a small `Q3`) the pre-Compress sum
//! decodes every coefficient while the post-Compress sum of the very same answers
//! does not.
//!
//! Technique: the vendored scheme driven directly (the noise of a partial answer is
//! measured with the key, `noise_subgaussian_bits`), the development shape, fixed
//! seeds. Stress parameters: `dev-respire-l256-d3` with `Q3 = 128` (`Q3/p = 4`, a
//! decoding threshold of `±2` units of the final modulus): the rounding of one
//! Compress is about half a unit, the pre-Compress noise of `d = 4` sums stays far
//! below the threshold, four summed roundings (and four summed key-switch
//! noises) do not.

mod common;

use common::{DEV, DEV_PART, Set, below};
use keyword_pir_core::rand_core::SeedableRng;
use keyword_pir_respire::noise::{self, SumPoint};
use keyword_pir_respire::respire;
use keyword_pir_respire::respire::scheme::{Respire, RespireParamsExpanded};
use keyword_pir_testkit::Tier;
use rand_chacha::ChaCha20Rng;

type Dev = respire!(DEV_PART);

fn records(rng: &mut ChaCha20Rng, n: usize) -> Vec<Vec<u32>> {
    (0..n)
        .map(|_| (0..512).map(|_| below(rng, 32) as u32).collect())
        .collect()
}

#[test]
fn pre_compress_noise_grows_like_sqrt_d_and_stays_below_the_estimate() {
    let mut rng = ChaCha20Rng::seed_from_u64(41);
    let (qk, pp) = Dev::setup(&mut rng);
    let recs = records(&mut rng, Dev::DB_SIZE);
    let db = Dev::encode_db(|i| Dev::record_from_coeffs(&recs[i]));
    let e_pre = noise::terms(&DEV_PART).pre;
    // 6 trials per `d` at the Small and Heavy tiers (`KWPIR_TESTKIT_PROFILE`), 2 by default (an answer of the
    // development shape takes about 0.3 s in the test profile). Same seed and assertions.
    let trials = Tier::from_env().pick(2u32, 6, 6);
    let mut width_bits = Vec::new();
    for d in [1usize, 3, 4] {
        let mut total = 0.0;
        for _ in 0..trials {
            let mut sum = None;
            for _ in 0..d {
                let idx = below(&mut rng, Dev::DB_SIZE as u64) as usize;
                let q = Dev::query_one(&qk, idx, &mut rng).unwrap();
                let a = Dev::answer_one(&pp, &db, &q).unwrap();
                match sum.as_mut() {
                    None => sum = Some(a),
                    Some(s) => *s += &a,
                }
            }
            total += Dev::noise_subgaussian_bits(&qk.0, &sum.unwrap());
        }
        width_bits.push(total / f64::from(trials));
        // The estimate's pre-Compress variance, scaled to d answers, bounds the measure
        // (both are square subgaussian widths; bits = half the base-2 log).
        let bound_bits = 0.5 * (d as f64 * e_pre).log2();
        assert!(
            width_bits[width_bits.len() - 1] <= bound_bits,
            "d = {d}: measured {:.2} bits, estimate {bound_bits:.2}",
            width_bits[width_bits.len() - 1]
        );
    }
    // A sum of d independent errors has d times the variance: width * sqrt(d), +0.5 log2(d) bits.
    for (k, d) in [(1usize, 3.0f64), (2, 4.0)] {
        let growth = width_bits[k] - width_bits[0];
        let want = 0.5 * d.log2();
        assert!(
            (growth - want).abs() < 0.2,
            "d = {d}: width grew by {growth:.3} bits, sqrt(d) predicts {want:.3} ({width_bits:?})"
        );
    }
}

/// The stress parameters: the development preset with `Q3 = 128`.
const STRESS: RespireParamsExpanded = Set { q3: 128, ..DEV }.params(64, 4);
type Stress = respire!(STRESS);

#[test]
fn summing_after_compress_overruns_the_budget_where_pre_compress_does_not() {
    let mut rng = ChaCha20Rng::seed_from_u64(42);
    let (qk, pp) = Stress::setup(&mut rng);
    let recs = records(&mut rng, Stress::DB_SIZE);
    let db = Stress::encode_db(|i| Stress::record_from_coeffs(&recs[i]));
    let d = 4usize;
    // 12 trials at the Small and Heavy tiers, 4 by default (`KWPIR_TESTKIT_PROFILE`); same seed and assertions.
    let trials = Tier::from_env().pick(4, 12, 12);
    let (mut bad_pre, mut bad_post, mut total) = (0usize, 0usize, 0usize);
    for _ in 0..trials {
        let mut expect = vec![0u32; 512];
        let mut partials = Vec::new();
        for _ in 0..d {
            let idx = below(&mut rng, Stress::DB_SIZE as u64) as usize;
            let q = Stress::query_one(&qk, idx, &mut rng).unwrap();
            partials.push(Stress::answer_one(&pp, &db, &q).unwrap());
            for (e, x) in expect.iter_mut().zip(&recs[idx]) {
                *e = (*e + x) % 32;
            }
        }
        let count_bad = |answer| {
            let out = Stress::extract_one(&qk, &answer).unwrap();
            let got = Stress::record_to_coeffs(&out[0], 512);
            got.iter().zip(&expect).filter(|(a, b)| a != b).count()
        };
        // Pre-Compress: sum the encodings mod Q1, compress once (the merge).
        bad_pre += count_bad(Stress::answer_sum_compress(&pp, &partials).unwrap());
        // Post-Compress: compress every answer, then add the finished answers.
        let mut finished = partials
            .iter()
            .map(|p| Stress::answer_compress_chunk(&pp, std::slice::from_ref(p)));
        let mut sum = finished.next().unwrap();
        for f in finished {
            sum.0 += &f.0;
            sum.1[0] += &f.1[0];
        }
        bad_post += count_bad(sum);
        total += 512;
    }
    assert_eq!(bad_pre, 0, "the merge must decode every coefficient");
    assert!(
        bad_post >= 20,
        "{bad_post} of {total} coefficients wrong after summing finished answers"
    );

    // The estimator says the same: at these parameters the post-Compress bound
    // is vacuous (the rounding bound of d Compresses alone reaches the
    // threshold) while the pre-Compress bound is finite, and at the preset's own
    // Q3 the post-Compress sum is worse than the pre-Compress one by many bits.
    assert!(noise::log2_failure(&STRESS, d as u32, SumPoint::PostCompress) > 0.0);
    assert!(noise::log2_failure(&STRESS, d as u32, SumPoint::PreCompress) < 0.0);
    let dev = &DEV_PART;
    let pre = noise::log2_failure(dev, 3, SumPoint::PreCompress);
    let post = noise::log2_failure(dev, 3, SumPoint::PostCompress);
    assert!(post > pre + 20.0, "pre {pre}, post {post}");
}

#[test]
fn the_estimator_is_monotone_in_the_summed_answers() {
    // The four paper sets and the development set, at a toy shape (the estimate's shape terms do
    // not change the monotonicity).
    for (name, set) in [
        ("l256-d3", common::L256_D3),
        ("l256-d4", common::L256_D4),
        ("l1024-d3", common::L1024_D3),
        ("l1024-d4", common::L1024_D4),
        ("dev", common::DEV),
    ] {
        let p = set.params(24, 3);
        let mut prev = f64::NEG_INFINITY;
        for s in 1..=6u32 {
            let v = noise::log2_failure(&p, s, SumPoint::PreCompress);
            assert!(v > prev, "{name}: s = {s}");
            prev = v;
        }
        // One answer: the two sum points coincide.
        let a = noise::log2_failure(&p, 1, SumPoint::PreCompress);
        let b = noise::log2_failure(&p, 1, SumPoint::PostCompress);
        assert!((a - b).abs() < 1e-9, "{name}");
    }
}

#[test]
fn the_noise_probe_agrees_with_the_variance_and_bounds_it_by_the_maximum() {
    // `noise_stats_of` is the generic-caller face of `noise_variance` (the
    // inherent methods are not reachable through `S: Respire`): same mean
    // square, plus the maximum, which can not be below the root mean square.
    let mut rng = ChaCha20Rng::seed_from_u64(43);
    let (qk, pp) = Dev::setup(&mut rng);
    let recs = records(&mut rng, Dev::DB_SIZE);
    let db = Dev::encode_db(|i| Dev::record_from_coeffs(&recs[i]));
    let q = Dev::query_one(&qk, 7, &mut rng).unwrap();
    let a = Dev::answer_one(&pp, &db, &q).unwrap();
    let (mean_sq, max_abs) = Dev::noise_stats_of(&qk, &a);
    let variance = Dev::noise_variance(&qk.0, &a);
    assert!(
        (mean_sq - variance).abs() <= 1e-9 * variance,
        "{mean_sq} vs {variance}"
    );
    assert!(max_abs * max_abs >= mean_sq);
    // And below the decoding threshold Q1 / (2p): this answer decodes.
    let p = Dev::params();
    assert!(max_abs < p.Q1 as f64 / (2.0 * p.P as f64));
}

#[test]
fn answer_sum_is_the_sum_half_of_answer_sum_compress() {
    // Compressing `answer_sum` of the partials is exactly `answer_sum_compress`.
    let mut rng = ChaCha20Rng::seed_from_u64(44);
    let (qk, pp) = Dev::setup(&mut rng);
    let recs = records(&mut rng, Dev::DB_SIZE);
    let db = Dev::encode_db(|i| Dev::record_from_coeffs(&recs[i]));
    let mut partials = Vec::new();
    let mut expect = vec![0u32; 512];
    for _ in 0..3 {
        let idx = below(&mut rng, Dev::DB_SIZE as u64) as usize;
        let q = Dev::query_one(&qk, idx, &mut rng).unwrap();
        partials.push(Dev::answer_one(&pp, &db, &q).unwrap());
        for (e, x) in expect.iter_mut().zip(&recs[idx]) {
            *e = (*e + x) % 32;
        }
    }
    let refs: Vec<_> = partials.iter().collect();
    let sum = Dev::answer_sum(&refs).unwrap();
    let via_sum = Dev::answer_compress_chunk(&pp, std::slice::from_ref(&sum));
    let direct = Dev::answer_sum_compress(&pp, &partials).unwrap();
    for ans in [via_sum, direct] {
        let out = Dev::extract_one(&qk, &ans).unwrap();
        assert_eq!(Dev::record_to_coeffs(&out[0], 512), expect);
    }
    assert!(Dev::answer_sum(&[]).is_err());
}

#[test]
fn one_answer_reproduces_the_vendored_estimate() {
    // `noise::log2_failure(p, 1, _)` is the log2 of `Respire::params_error_rate_estimate` (which
    // returns the probability) of the same set.
    type Dev = respire!(DEV_PART);
    let vendored = Dev::params_error_rate_estimate().log2();
    for point in [SumPoint::PreCompress, SumPoint::PostCompress] {
        let ours = noise::log2_failure(&DEV_PART, 1, point);
        assert!(
            (ours - vendored).abs() < 1e-9,
            "{point:?}: {ours} against {vendored}"
        );
    }
}

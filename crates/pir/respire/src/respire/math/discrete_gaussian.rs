// PORTED-FROM: interleaved-bff-pir crates/ibff-respire/src/respire/math/discrete_gaussian.rs @ 7e440a716e416635608548d506045081bfbf953b (MIT, Copyright 2024 Alexander Burton and others)
// Changed: P4 (lead ruling): no `rand_distr`. `WeightedAliasIndex` is replaced by a cumulative-distribution table
//   (CDT) sampler over the same table of weights the source builds (support `-max_val..=max_val`,
//   `max_val = ceil(8 * width)`, weights `exp(-pi i^2 / width^2)`, memoised per width): one uniform `u64`
//   draw and a binary search (`partition_point`) over `2^64 * P(sample <= value)` kept in `u128`.
//   The two halves of the table are built from their own ends (prefix sums left of the centre, suffix
//   sums right of it) so that tails keep their precision to `2^-64`, the resolution of the draw: the
//   values of probability below `2^-64` get an empty interval and are never drawn (for width 9.9 these
//   are the values beyond +-36 of the table's +-80; the statistical distance is below `2^-62`).
//   `rand::Rng` becomes `keyword_pir_core::rand_core::Rng`. Tests added: the support and the CDT against
//   the source's table, the empirical distribution (Kolmogorov distance and chi-square, fixed seed),
//   the extreme draws.
// PORTED-FROM: AMACB/respire src/math/discrete_gaussian.rs @ fd20d38 (MIT, Copyright 2024 Alexander Burton and others)
// Changed:
//  - `once_cell::sync::Lazy` becomes `std::sync::LazyLock` (one dependency fewer).
//  - rand 0.9 / rand_distr 0.5 paths: `rand::distr::Distribution`,
//    `rand_distr::weighted::WeightedAliasIndex`.
//  - The intra-doc link of the module header names its target by full path.
//  - Otherwise identical: the same alias-method table of width `NOISE_WIDTH_MILLIONTHS`, cut at
//    `NUM_WIDTHS` widths, memoised per width.
//  - rustfmt (the workspace configuration, edition 2024 style): layout and import order only.

//! Discrete gaussian distribution over the integers. Related to [RandDiscreteGaussianSampled](crate::respire::math::rand_sampled::RandDiscreteGaussianSampled).

use keyword_pir_core::rand_core::Rng;
use std::collections::HashMap;
use std::f64::consts::PI;
use std::sync::{LazyLock, RwLock};

/// Number of std deviations (width) to sample from. A z-score of 8 has probability < 1.23 x 10^-15.
pub const NUM_WIDTHS: usize = 8;

/// A single table used for sampling a discrete gaussian of a particular width: the support
/// `choices` (`-max_val..=max_val`) and the cumulative distribution table `cdt`, where `cdt[i]` is
/// `2^64 * P(sample <= choices[i])`, rounded. A draw `u` of a uniform `u64` selects the first `i`
/// with `u < cdt[i]` (binary search). Values of probability below `2^-64` get a zero-width
/// interval and cannot be drawn.
struct DiscreteGaussianTable {
    choices: Vec<i64>,
    cdt: Vec<u128>,
}

impl DiscreteGaussianTable {
    fn init(noise_width: f64) -> Self {
        let max_val = (noise_width * (NUM_WIDTHS as f64)).ceil() as i64;
        let mut choices = Vec::new();
        let mut weights = vec![0f64; 0];
        for i in -max_val..max_val + 1 {
            let p_val = f64::exp(-PI * f64::powi(i as f64, 2) / f64::powi(noise_width, 2));
            choices.push(i);
            weights.push(p_val);
        }
        let total: f64 = weights.iter().sum();
        // `cdt[i] = 2^64 * P(sample <= choices[i])`. A cumulative sum near 1 cannot hold a tiny
        // probability in an `f64`, so each half is built from its own end: the entries left of the
        // centre from the prefix sums (`P(sample <= choices[i])` is small there), the others from
        // the suffix sums (`1 - P(sample > choices[i])`, with `P(sample > choices[i])` small). The
        // weights are symmetric, so both ends keep their tails to the full `2^-64`.
        let scale = 2f64.powi(64);
        let mid = weights.len() / 2;
        let mut cdt = vec![0u128; weights.len()];
        let mut prefix = 0f64;
        for i in 0..mid {
            prefix += weights[i];
            cdt[i] = (prefix / total * scale).round() as u128;
        }
        let mut suffix = 0f64;
        for i in (mid..weights.len()).rev() {
            cdt[i] = (1u128 << 64) - (suffix / total * scale).round() as u128;
            suffix += weights[i];
        }
        Self { choices, cdt }
    }

    fn sample<T: Rng>(&self, rng: &mut T) -> i64 {
        let u = u128::from(rng.next_u64());
        // The first index whose threshold exceeds `u`; the last threshold is `2^64 > u`.
        self.choices[self.cdt.partition_point(|&c| c <= u)]
    }
}

/// Memoization table for discrete gaussian sampling.
static DISCRETE_GAUSSIAN_TABLES: LazyLock<RwLock<HashMap<u64, DiscreteGaussianTable>>> =
    LazyLock::new(|| RwLock::new(HashMap::new()));

/// Discrete gaussian distributions
pub struct DiscreteGaussian {}

impl DiscreteGaussian {
    /// Samples a discrete gaussian of the given width. This function memoized based on the noise
    /// width, so the first call of a particular noise width will take longer than future calls.
    pub fn sample<T: Rng, const NOISE_WIDTH_MILLIONTHS: u64>(rng: &mut T) -> i64 {
        if let Some(table) = DISCRETE_GAUSSIAN_TABLES
            .read()
            .unwrap()
            .get(&NOISE_WIDTH_MILLIONTHS)
        {
            return table.sample(rng);
        }

        let table = DiscreteGaussianTable::init(NOISE_WIDTH_MILLIONTHS as f64 / 1_000_000_f64);
        let ret = table.sample(rng);
        DISCRETE_GAUSSIAN_TABLES
            .write()
            .unwrap()
            .insert(NOISE_WIDTH_MILLIONTHS, table);
        ret
    }
}

#[cfg(test)]
mod test {
    use super::*;
    use keyword_pir_core::rand_core::SeedableRng;
    use rand_chacha::ChaCha20Rng;

    /// The error width of every parameter set of the study (9.9, in millionths).
    const WIDTH_MILLIONTHS: u64 = 9_900_000;

    /// The table the source builds: support `-max_val..=max_val` and the weights
    /// `exp(-pi i^2 / width^2)`, normalised.
    fn reference(width: f64) -> (Vec<i64>, Vec<f64>) {
        let max_val = (width * (NUM_WIDTHS as f64)).ceil() as i64;
        let choices: Vec<i64> = (-max_val..=max_val).collect();
        let weights: Vec<f64> = choices
            .iter()
            .map(|&i| f64::exp(-PI * (i as f64).powi(2) / width.powi(2)))
            .collect();
        let total: f64 = weights.iter().sum();
        (choices, weights.iter().map(|w| w / total).collect())
    }

    #[test]
    fn the_support_is_the_sources_table() {
        let width = WIDTH_MILLIONTHS as f64 / 1_000_000_f64;
        let table = DiscreteGaussianTable::init(width);
        let (choices, probs) = reference(width);
        // The same support: -80..=80 for width 9.9, `ceil(9.9 * 8) = 80`.
        assert_eq!(table.choices, choices);
        assert_eq!((choices[0], choices[choices.len() - 1]), (-80, 80));
        assert_eq!(table.cdt.len(), choices.len());
        // A CDT: non-decreasing, ending at 2^64 (every draw lands on some entry).
        assert!(table.cdt.windows(2).all(|w| w[0] <= w[1]));
        assert_eq!(*table.cdt.last().unwrap(), 1u128 << 64);
        // The interval of entry `i` has the table's probability, up to the rounding of one unit
        // of 2^-64 per boundary; an entry is drawable exactly when its interval is not empty, so
        // every entry of probability above 2^-60 can be drawn.
        let mut lo = 0u128;
        for (i, &p) in probs.iter().enumerate() {
            let hi = table.cdt[i];
            let got = (hi - lo) as f64 / 2f64.powi(64);
            assert!(
                (got - p).abs() <= 2f64.powi(-63) + 1e-12 * p,
                "entry {i}: {got} vs {p}"
            );
            if p > 2f64.powi(-60) {
                assert!(hi > lo, "entry {i} (value {}) can not be drawn", choices[i]);
            }
            lo = hi;
        }
    }

    #[test]
    fn samples_follow_the_table() {
        let width = WIDTH_MILLIONTHS as f64 / 1_000_000_f64;
        let (choices, probs) = reference(width);
        let mut rng = ChaCha20Rng::seed_from_u64(0x6764);
        let n: u64 = 1 << 22;
        let mut count = vec![0u64; choices.len()];
        let offset = choices[choices.len() - 1];
        for _ in 0..n {
            let x = DiscreteGaussian::sample::<_, WIDTH_MILLIONTHS>(&mut rng);
            assert!((-offset..=offset).contains(&x), "outside the support: {x}");
            count[(x + offset) as usize] += 1;
        }

        // (1) Kolmogorov distance between the empirical and the table's CDF. Tolerance
        // 2.6 / sqrt(n) = 1.27e-3 (the two-sided p-value of the KS statistic is below 3e-6).
        let (mut emp, mut exact, mut max_dev) = (0f64, 0f64, 0f64);
        for (c, p) in count.iter().zip(&probs) {
            emp += *c as f64 / n as f64;
            exact += p;
            max_dev = max_dev.max((emp - exact).abs());
        }
        assert!(max_dev < 2.6 / (n as f64).sqrt(), "KS distance {max_dev}");

        // (2) Chi-square over the values with expected count >= 50 (the tails pooled into one
        // bin each side). With k bins the statistic has mean k - 1 and standard deviation
        // sqrt(2 (k - 1)); the tolerance is mean + 6 sd.
        let mut stat = 0f64;
        let mut bins = 0usize;
        let (mut tail_obs, mut tail_exp) = ([0f64; 2], [0f64; 2]);
        for (i, (c, p)) in count.iter().zip(&probs).enumerate() {
            let expect = p * n as f64;
            if expect >= 50.0 {
                stat += (*c as f64 - expect).powi(2) / expect;
                bins += 1;
            } else {
                let side = usize::from(i > choices.len() / 2);
                tail_obs[side] += *c as f64;
                tail_exp[side] += expect;
            }
        }
        for (o, e) in tail_obs.iter().zip(&tail_exp) {
            if *e > 0.0 {
                stat += (o - e).powi(2) / e;
                bins += 1;
            }
        }
        let df = (bins - 1) as f64;
        assert!(
            stat < df + 6.0 * (2.0 * df).sqrt(),
            "chi-square {stat} with {df} degrees of freedom"
        );
    }

    #[test]
    fn the_cdt_sampler_hits_the_extreme_draws() {
        // The smallest and the largest possible draws select the first and the last entry that
        // has a non-empty interval: the left and right tails are symmetric.
        let width = WIDTH_MILLIONTHS as f64 / 1_000_000_f64;
        let table = DiscreteGaussianTable::init(width);
        let first = table.choices[table.cdt.partition_point(|&c| c == 0)];
        let last = table.choices[table.cdt.partition_point(|&c| c <= u128::from(u64::MAX))];
        assert_eq!(first, -last);
        // The table reaches 80 (8 widths); the values beyond 36 have probability below 2^-64
        // (`exp(-pi 37^2 / 9.9^2) / 9.9 = 8e-21`, against `2^-64 = 5.4e-20`), the resolution of a
        // `u64` draw, and are the only ones the CDT drops.
        assert_eq!(last, 36);
    }
}

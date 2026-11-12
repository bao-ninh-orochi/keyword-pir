//! Helpers of the labelled security smoke tests (design `08` section 8).
//!
//! These are sanity checks, not security proofs. The module holds the small statistics the smoke tests of
//! `keyword-pir-lwe`, `keyword-pir-compose` and `keyword-pir-zoo` share, so that no test file carries its own copy:
//!
//! - [`chi2_sf`], [`normal_two_sided_p`], [`ks_two_sample_p`]: p-values from the regularised incomplete gamma
//!   function and the asymptotic Kolmogorov law. The critical values used are the p-values compared with
//!   [`ALPHA`] (`1e-6`): a test rejects iff its p-value is below `alpha`, which for a chi-square
//!   with 255 degrees of freedom means a statistic above about 363.
//! - [`compare`]: the three two-sample tests (byte-histogram chi-square, per-coordinate mean and variance z-tests,
//!   two-sample KS on the `u32` words) between two sets of queries.
//! - [`advantage`]: the distinguisher game that rates the three tests. It compares query sets of two different
//!   indices (the alternative) against two independent query sets of one index (the null); its advantage is the
//!   difference of the rejection rates. The negative controls must reach an advantage above 0.99.
//! - [`mutate`], [`wire_hardening`], [`contains_window`]: random wire mutations and the substring search.
use crate::stats::ALPHA;
use keyword_pir_core::Wire;
use keyword_pir_core::rand_core::Rng;
use std::panic::{AssertUnwindSafe, catch_unwind};

// ---------------------------------------------------------------------------------------------------------
// Special functions
// ---------------------------------------------------------------------------------------------------------

/// `ln Gamma(x)` for `x > 0` (Lanczos, g = 7, n = 9; relative error about `1e-13`).
pub fn ln_gamma(x: f64) -> f64 {
    const G: [f64; 9] = [
        0.999_999_999_999_809_9,
        676.520_368_121_885_1,
        -1_259.139_216_722_402_8,
        771.323_428_777_653_1,
        -176.615_029_162_140_6,
        12.507_343_278_686_905,
        -0.138_571_095_265_720_12,
        9.984_369_578_019_572e-6,
        1.505_632_735_149_311_6e-7,
    ];
    let x = x - 1.0;
    let mut a = G[0];
    let t = x + 7.5;
    for (i, g) in G.iter().enumerate().skip(1) {
        a += g / (x + i as f64);
    }
    0.5 * (2.0 * std::f64::consts::PI).ln() + (x + 0.5) * t.ln() - t + a.ln()
}

/// The regularised upper incomplete gamma function `Q(a, x)` (series below `a + 1`, continued fraction above).
pub fn gamma_q(a: f64, x: f64) -> f64 {
    if x <= 0.0 {
        return 1.0;
    }
    let lead = (a * x.ln() - x - ln_gamma(a)).exp();
    if x < a + 1.0 {
        let (mut sum, mut term, mut n) = (1.0 / a, 1.0 / a, a);
        for _ in 0..10_000 {
            n += 1.0;
            term *= x / n;
            sum += term;
            if term.abs() < sum.abs() * 1e-16 {
                break;
            }
        }
        1.0 - lead * sum
    } else {
        // Lentz's method for the continued fraction.
        let tiny = 1e-300;
        let mut b = x + 1.0 - a;
        let mut c = 1.0 / tiny;
        let mut d = 1.0 / b;
        let mut h = d;
        for i in 1..10_000 {
            let an = -(i as f64) * (i as f64 - a);
            b += 2.0;
            d = an * d + b;
            if d.abs() < tiny {
                d = tiny;
            }
            c = b + an / c;
            if c.abs() < tiny {
                c = tiny;
            }
            d = 1.0 / d;
            let delta = d * c;
            h *= delta;
            if (delta - 1.0).abs() < 1e-15 {
                break;
            }
        }
        lead * h
    }
}

/// Survival function of the chi-square law with `df` degrees of freedom.
pub fn chi2_sf(stat: f64, df: f64) -> f64 {
    gamma_q(df / 2.0, stat / 2.0).clamp(0.0, 1.0)
}

/// Two-sided p-value of a standard normal statistic.
pub fn normal_two_sided_p(z: f64) -> f64 {
    gamma_q(0.5, z * z / 2.0).clamp(0.0, 1.0)
}

/// Two-sample Kolmogorov-Smirnov p-value (asymptotic law with the Stephens correction). Sorts both inputs.
pub fn ks_two_sample_p(a: &mut [u32], b: &mut [u32]) -> f64 {
    a.sort_unstable();
    b.sort_unstable();
    let (na, nb) = (a.len(), b.len());
    if na == 0 || nb == 0 {
        return 1.0;
    }
    let (mut i, mut j, mut d) = (0usize, 0usize, 0.0f64);
    while i < na && j < nb {
        let v = a[i].min(b[j]);
        while i < na && a[i] == v {
            i += 1;
        }
        while j < nb && b[j] == v {
            j += 1;
        }
        d = d.max((i as f64 / na as f64 - j as f64 / nb as f64).abs());
    }
    let ne = (na as f64 * nb as f64) / (na as f64 + nb as f64);
    let lambda = (ne.sqrt() + 0.12 + 0.11 / ne.sqrt()) * d;
    if lambda < 0.2 {
        return 1.0;
    }
    let mut p = 0.0;
    for k in 1..=100 {
        let k = f64::from(k);
        let term = (-2.0 * k * k * lambda * lambda).exp();
        p += if (k as i64) % 2 == 1 { term } else { -term };
        if term < 1e-18 {
            break;
        }
    }
    (2.0 * p).clamp(0.0, 1.0)
}

// ---------------------------------------------------------------------------------------------------------
// The three two-sample tests
// ---------------------------------------------------------------------------------------------------------

/// The byte histogram of `words` (little-endian bytes).
pub fn byte_hist(words: &[u32]) -> [u64; 256] {
    let mut h = [0u64; 256];
    for w in words {
        for b in w.to_le_bytes() {
            h[usize::from(b)] += 1;
        }
    }
    h
}

/// Chi-square p-value of "the bytes are uniform" (255 degrees of freedom).
pub fn chi2_uniform_p(h: &[u64; 256]) -> f64 {
    let total: u64 = h.iter().sum();
    let e = total as f64 / 256.0;
    let stat: f64 = h.iter().map(|&o| (o as f64 - e).powi(2) / e).sum();
    chi2_sf(stat, 255.0)
}

/// Chi-square p-value of "the two histograms come from one law" (homogeneity). The histograms may have any
/// length; the shorter one is padded with empty bins, and empty columns do not count.
pub fn chi2_homogeneity_p(a: &[u64], b: &[u64]) -> f64 {
    let (ta, tb) = (a.iter().sum::<u64>() as f64, b.iter().sum::<u64>() as f64);
    let t = ta + tb;
    let mut stat = 0.0;
    let mut cols = 0.0;
    for c in 0..a.len().max(b.len()) {
        let (xa, xb) = (
            a.get(c).copied().unwrap_or(0),
            b.get(c).copied().unwrap_or(0),
        );
        let col = (xa + xb) as f64;
        if col == 0.0 {
            continue;
        }
        cols += 1.0;
        let (ea, eb) = (col * ta / t, col * tb / t);
        stat += (xa as f64 - ea).powi(2) / ea + (xb as f64 - eb).powi(2) / eb;
    }
    if cols < 2.0 {
        return 1.0;
    }
    chi2_sf(stat, cols - 1.0)
}

/// Welch two-sample z-test p-value from `(mean, variance, n)` of both samples; a zero standard error with equal
/// means gives 1 and with different means gives 0.
fn welch_p(a: (f64, f64, f64), b: (f64, f64, f64)) -> f64 {
    let se = (a.1 / a.2 + b.1 / b.2).sqrt();
    if se == 0.0 {
        return if a.0 == b.0 { 1.0 } else { 0.0 };
    }
    normal_two_sided_p((a.0 - b.0) / se)
}

fn moments(v: impl Iterator<Item = f64>) -> (f64, f64, f64) {
    let v: Vec<f64> = v.collect();
    let n = v.len() as f64;
    let m = v.iter().sum::<f64>() / n;
    let var = v.iter().map(|x| (x - m).powi(2)).sum::<f64>() / (n - 1.0).max(1.0);
    (m, var, n)
}

/// The p-values of the three two-sample tests between two sets of queries (each query a `Vec<u32>` of words).
#[derive(Clone, Debug, PartialEq)]
pub struct Cmp {
    /// The two sets have different query lengths: a distinguisher by itself.
    pub length_mismatch: bool,
    /// Byte-histogram chi-square (homogeneity), over all words.
    pub chi2: f64,
    /// Smallest per-coordinate mean z-test p-value times the number of coordinates (Bonferroni, capped at 1).
    pub mean: f64,
    /// The same for the variance (a z-test on the squared deviations from the pooled mean).
    pub var: f64,
    /// Two-sample KS on all `u32` words pooled.
    pub ks: f64,
}

impl Cmp {
    /// The smallest of the four p-values (0 on a length mismatch).
    pub fn min_p(&self) -> f64 {
        if self.length_mismatch {
            return 0.0;
        }
        self.chi2.min(self.mean).min(self.var).min(self.ks)
    }

    /// True iff any test rejects at `alpha`.
    pub fn rejects(&self, alpha: f64) -> bool {
        self.min_p() < alpha
    }
}

/// Run the three tests between sample sets `a` and `b`.
pub fn compare(a: &[Vec<u32>], b: &[Vec<u32>]) -> Cmp {
    let len = a.first().map_or(0, Vec::len);
    let same_len = a.iter().chain(b).all(|q| q.len() == len);
    if !same_len || len == 0 {
        return Cmp {
            length_mismatch: true,
            chi2: 0.0,
            mean: 0.0,
            var: 0.0,
            ks: 0.0,
        };
    }
    let flat = |s: &[Vec<u32>]| -> Vec<u32> { s.iter().flatten().copied().collect() };
    let (mut fa, mut fb) = (flat(a), flat(b));
    let chi2 = chi2_homogeneity_p(&byte_hist(&fa), &byte_hist(&fb));
    let ks = ks_two_sample_p(&mut fa, &mut fb);
    let unit = |w: u32| f64::from(w) / 4_294_967_296.0;
    let (mut mean, mut var) = (1.0f64, 1.0f64);
    for c in 0..len {
        let ma = moments(a.iter().map(|q| unit(q[c])));
        let mb = moments(b.iter().map(|q| unit(q[c])));
        mean = mean.min(welch_p(ma, mb));
        let pooled = (ma.0 * ma.2 + mb.0 * mb.2) / (ma.2 + mb.2);
        let sq = |s: &[Vec<u32>]| moments(s.iter().map(|q| (unit(q[c]) - pooled).powi(2)));
        var = var.min(welch_p(sq(a), sq(b)));
    }
    let k = len as f64;
    Cmp {
        length_mismatch: false,
        chi2,
        mean: (mean * k).min(1.0),
        var: (var * k).min(1.0),
        ks,
    }
}

/// Rejection counts of the distinguisher game of [`advantage`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Advantage {
    /// Trials per side.
    pub trials: u32,
    /// Rejections when comparing the queries of index 0 with those of index 1.
    pub alt_rejects: u32,
    /// Rejections when comparing two independent query sets of index 0.
    pub null_rejects: u32,
}

impl Advantage {
    /// `Pr[reject | alt] - Pr[reject | null]`, estimated.
    pub fn value(&self) -> f64 {
        (f64::from(self.alt_rejects) - f64::from(self.null_rejects)) / f64::from(self.trials)
    }
}

/// The distinguisher game. `sampler(which, tag)` returns the words of one query for index `which` (0 or 1) using a
/// fresh rng seeded from the unique `tag`. Each of `trials` rounds compares two sets of `n` queries, once on the
/// alternative (index 0 against index 1) and once on the null (index 0 against index 0), at [`ALPHA`].
pub fn advantage(
    trials: u32,
    n: usize,
    sampler: &mut dyn FnMut(usize, u64) -> Vec<u32>,
) -> Advantage {
    let mut tag = 0u64;
    let mut set =
        |which: usize, sampler: &mut dyn FnMut(usize, u64) -> Vec<u32>| -> Vec<Vec<u32>> {
            (0..n)
                .map(|_| {
                    tag += 1;
                    sampler(which, tag)
                })
                .collect()
        };
    let (mut alt, mut null) = (0, 0);
    for _ in 0..trials {
        let a = set(0, sampler);
        let b = set(1, sampler);
        let c = set(0, sampler);
        alt += u32::from(compare(&a, &b).rejects(ALPHA));
        null += u32::from(compare(&a, &c).rejects(ALPHA));
    }
    Advantage {
        trials,
        alt_rejects: alt,
        null_rejects: null,
    }
}

// ---------------------------------------------------------------------------------------------------------
// Wire mutations and substring search
// ---------------------------------------------------------------------------------------------------------

/// One random mutation of `base`: byte flips, a truncation, an extension, or an extreme `u32` written over an
/// aligned word (0, 1, `u32::MAX`, `2^31 - 1`, `2^31`: the values that break counts and sizes).
pub fn mutate<R: Rng + ?Sized>(rng: &mut R, base: &[u8]) -> Vec<u8> {
    let mut m = base.to_vec();
    let pick = |rng: &mut R, n: usize| -> usize {
        usize::try_from(rng.next_u64() % (n.max(1) as u64)).unwrap_or(0)
    };
    match rng.next_u64() % 5 {
        0 if !m.is_empty() => {
            for _ in 0..=pick(rng, 8) {
                let i = pick(rng, m.len());
                m[i] ^= u8::try_from(1 + rng.next_u64() % 255).unwrap_or(1);
            }
        }
        1 if !m.is_empty() => m.truncate(pick(rng, m.len())),
        2 => {
            for _ in 0..=pick(rng, 16) {
                m.push(u8::try_from(rng.next_u64() & 255).unwrap_or(0));
            }
        }
        3 | 4 if m.len() >= 4 => {
            let at = pick(rng, m.len() / 4) * 4;
            let v: u32 = [0, 1, u32::MAX, 0x7fff_ffff, 0x8000_0000][pick(rng, 5)];
            m[at..at + 4].copy_from_slice(&v.to_le_bytes());
        }
        _ => {
            let i = pick(rng, m.len().max(1));
            if i < m.len() {
                m[i] = u8::try_from(rng.next_u64() & 255).unwrap_or(0);
            }
        }
    }
    m
}

/// What [`wire_hardening`] saw.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hardening {
    /// Mutations that decoded.
    pub accepted: u32,
    /// Mutations that returned `Err`.
    pub rejected: u32,
}

/// Decode `rounds` random mutations of `valid` as `T`, each under `catch_unwind`.
///
/// Fails (panics with the mutation) on a panic inside `T::from_bytes` or inside `then`, and when a decoded value is
/// larger than its input (`encoded_len > input length`): a decoder that trusts a count field returns a value
/// bigger than what it was given. Only the size of an accepted value is observed; an allocation made before an
/// error return is not. `then` is run on every accepted value (for example `plan_for` or `bind_public`) and must
/// not panic either.
pub fn wire_hardening<T: Wire, R: Rng + ?Sized>(
    name: &str,
    rng: &mut R,
    valid: &[u8],
    rounds: u32,
    mut then: impl FnMut(&T),
) -> Hardening {
    let (mut accepted, mut rejected) = (0, 0);
    for r in 0..rounds {
        let m = mutate(rng, valid);
        let out = catch_unwind(AssertUnwindSafe(|| match T::from_bytes(&m) {
            Ok(v) => {
                assert!(
                    v.encoded_len() <= m.len(),
                    "{name}: decoded {} bytes from {}",
                    v.encoded_len(),
                    m.len()
                );
                then(&v);
                true
            }
            Err(_) => false,
        }));
        match out {
            Ok(true) => accepted += 1,
            Ok(false) => rejected += 1,
            Err(_) => panic!("{name}: panic on mutation #{r}: {m:02x?}"),
        }
    }
    Hardening { accepted, rejected }
}

/// True iff some `window` consecutive words of `needle` occur (little-endian, contiguous) in `haystack`.
pub fn contains_window(haystack: &[u8], needle: &[u32], window: usize) -> bool {
    if needle.len() < window || window == 0 {
        return false;
    }
    needle.windows(window).any(|w| {
        let pat: Vec<u8> = w.iter().flat_map(|x| x.to_le_bytes()).collect();
        haystack.windows(pat.len()).any(|h| h == pat.as_slice())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chi2_critical_values() {
        // Textbook values: P(chi2_1 > 3.8415) = 0.05, P(chi2_255 > 293.25) = 0.05.
        assert!((chi2_sf(3.841_458_8, 1.0) - 0.05).abs() < 1e-6);
        assert!((chi2_sf(293.247_835, 255.0) - 0.05).abs() < 1e-5);
        // The alpha = 1e-6 critical value for 255 degrees of freedom is about 363.
        let p = chi2_sf(363.0, 255.0);
        assert!(p > 1e-7 && p < 1e-5, "{p}");
    }

    #[test]
    fn normal_tail() {
        assert!((normal_two_sided_p(1.959_964) - 0.05).abs() < 1e-6);
        assert!((normal_two_sided_p(4.891_638) - 1e-6).abs() < 1e-7);
    }

    #[test]
    fn ks_separates_shifted_samples() {
        let mut a: Vec<u32> = (0..2000).map(|i| i * 1_000_000).collect();
        let mut b: Vec<u32> = (0..2000).map(|i| i * 1_000_000 + 300_000_000).collect();
        assert!(ks_two_sample_p(&mut a.clone(), &mut a) > 0.99);
        assert!(ks_two_sample_p(&mut a, &mut b) < 1e-6);
    }

    #[test]
    fn window_search() {
        let hay: Vec<u8> = [1u32, 2, 3, 4]
            .iter()
            .flat_map(|x| x.to_le_bytes())
            .collect();
        assert!(contains_window(&hay, &[0, 2, 3], 2));
        assert!(!contains_window(&hay, &[3, 2], 2));
    }
}

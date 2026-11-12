//! Hand-rolled Clopper-Pearson intervals and the two assertions built on them (design `08` section 4, D39).
//!
//! No dependency: `statrs` 0.19.1 needs Rust 1.89. The binomial probabilities use Loader's saddle-point
//! algorithm (`stirlerr` and `bd0`), which keeps relative error near 1e-15 for `n` up to 2^23 where a
//! `ln_gamma` difference would lose eight digits to cancellation.
//!
//! Convention: `alpha` is per side. `lo(k, n, a)` solves `P(Bin(n, p) >= k) = a` and `hi(k, n, a)` solves
//! `P(Bin(n, p) <= k) = a`; so `k = 0` gives `lo = 0, hi = 1 - a^(1/n)` and `k = n` gives `hi = 1, lo = a^(1/n)`.
//!
//! The assertion helpers [`claim_not_refuted`] and [`rate_in`] are the units `scripts/check-census.sh` counts, as
//! call sites: a two-sided call site counts twice. A call site is not one evaluation. A call site in `checks/*.rs`
//! runs once per conformance suite that uses it, and compose's claim tests call the helpers in loops, so the
//! evaluations of one Tiny run of the workspace outnumber the sites: a temporary counter measured 174
//! one-sided and 27 two-sided evaluations (228 in the census's unit, 2026-11-12), against the budget of 1000 at
//! `alpha = 1e-6`, so the family-wise error stays below the budget with margin. The script bounds the sites,
//! not the evaluations; the margin, not the script, is what keeps the real count under 1000.
use crate::knobs::{Check, Failure, FailureKind};

/// The significance level of every assertion: 1e-6 per side.
pub const ALPHA: f64 = 1e-6;

const LN_2PI: f64 = 1.837_877_066_409_345_5;

fn stirlerr(n: u64) -> f64 {
    if n == 0 {
        return 0.0;
    }
    if n < 16 {
        // ln(n!) - ((n + 1/2) ln n - n + ln(sqrt(2 pi)))
        let ln_fact: f64 = (2..=n).map(|i| (i as f64).ln()).sum();
        let x = n as f64;
        return ln_fact - ((x + 0.5) * x.ln() - x + 0.5 * LN_2PI);
    }
    let x = n as f64;
    let x2 = x * x;
    let s = 1.0 / 12.0
        - (1.0 / 360.0 - (1.0 / 1260.0 - (1.0 / 1680.0 - 1.0 / (1188.0 * x2)) / x2) / x2) / x2;
    s / x
}

fn bd0(x: f64, np: f64) -> f64 {
    if (x - np).abs() < 0.1 * (x + np) {
        let mut v = (x - np) / (x + np);
        let mut s = (x - np) * v;
        let mut ej = 2.0 * x * v;
        v *= v;
        for j in 1..1000 {
            ej *= v;
            let s1 = s + ej / f64::from(2 * j + 1);
            if s1 == s {
                return s1;
            }
            s = s1;
        }
        s
    } else {
        x * (x / np).ln() + np - x
    }
}

/// `ln P(Bin(n, p) = x)` (Loader), `q = 1 - p`.
fn ln_pmf(x: u64, n: u64, p: f64, q: f64) -> f64 {
    if p == 0.0 {
        return if x == 0 { 0.0 } else { f64::NEG_INFINITY };
    }
    if q == 0.0 {
        return if x == n { 0.0 } else { f64::NEG_INFINITY };
    }
    let nf = n as f64;
    if x == 0 {
        return if p < 0.1 {
            -bd0(nf, nf * q) - nf * p
        } else {
            nf * q.ln()
        };
    }
    if x == n {
        return if q < 0.1 {
            -bd0(nf, nf * p) - nf * q
        } else {
            nf * p.ln()
        };
    }
    let (xf, yf) = (x as f64, (n - x) as f64);
    let lc = stirlerr(n) - stirlerr(x) - stirlerr(n - x) - bd0(xf, nf * p) - bd0(yf, nf * q);
    let lf = LN_2PI + xf.ln() + (-xf / nf).ln_1p();
    lc - 0.5 * lf
}

/// `sum_{i >= k} P(X = i)` by the ratio recursion from the term at `k`.
fn sum_up(k: u64, n: u64, p: f64, q: f64) -> f64 {
    if k > n {
        return 0.0;
    }
    let mut term = ln_pmf(k, n, p, q).exp();
    let (mut sum, mut i) = (term, k);
    let ratio = p / q;
    while i < n {
        term *= ((n - i) as f64 / (i + 1) as f64) * ratio;
        sum += term;
        i += 1;
        if term < sum * 1e-17 {
            break;
        }
    }
    sum
}

/// `sum_{i <= k} P(X = i)` by the ratio recursion downward from the term at `k`.
fn sum_down(k: u64, n: u64, p: f64, q: f64) -> f64 {
    let k = k.min(n);
    let mut term = ln_pmf(k, n, p, q).exp();
    let (mut sum, mut i) = (term, k);
    let ratio = q / p;
    while i > 0 {
        term *= (i as f64 / (n - i + 1) as f64) * ratio;
        sum += term;
        i -= 1;
        if term < sum * 1e-17 {
            break;
        }
    }
    sum
}

/// `P(Bin(n, p) >= k)`.
pub fn binomial_tail_ge(k: u64, n: u64, p: f64) -> f64 {
    if k == 0 {
        return 1.0;
    }
    if k > n || p <= 0.0 {
        return 0.0;
    }
    if p >= 1.0 {
        return 1.0;
    }
    let q = 1.0 - p;
    if (k as f64) > (n as f64) * p {
        sum_up(k, n, p, q).min(1.0)
    } else {
        (1.0 - sum_down(k - 1, n, p, q)).clamp(0.0, 1.0)
    }
}

/// `P(Bin(n, p) <= k)`.
pub fn binomial_cdf_le(k: u64, n: u64, p: f64) -> f64 {
    if k >= n || p <= 0.0 {
        return 1.0;
    }
    if p >= 1.0 {
        return 0.0;
    }
    let q = 1.0 - p;
    if (k as f64) < (n as f64) * p {
        sum_down(k, n, p, q).min(1.0)
    } else {
        (1.0 - sum_up(k + 1, n, p, q)).clamp(0.0, 1.0)
    }
}

/// Geometric bisection for the root of a monotone `f(p) - target` on `(1e-300, 1)`.
fn solve(increasing: bool, target: f64, f: impl Fn(f64) -> f64) -> f64 {
    let (mut lo, mut hi) = (1e-300f64, 1.0f64);
    for _ in 0..400 {
        let mid = (lo * hi).sqrt();
        let above = f(mid) > target;
        // `increasing`: f grows with p, so f(mid) > target means the root is below mid.
        if above == increasing {
            hi = mid;
        } else {
            lo = mid;
        }
        if hi / lo < 1.0 + 1e-15 {
            break;
        }
    }
    (lo * hi).sqrt()
}

/// The exact two-sided-by-parts Clopper-Pearson interval `(lo, hi)` at `alpha` per side.
pub fn clopper_pearson(k: u64, n: u64, alpha: f64) -> (f64, f64) {
    let k = k.min(n);
    let lo = if k == 0 {
        0.0
    } else if k == n {
        alpha.powf(1.0 / n as f64)
    } else {
        solve(true, alpha, |p| binomial_tail_ge(k, n, p))
    };
    let hi = if k == n {
        1.0
    } else if k == 0 {
        1.0 - alpha.powf(1.0 / n as f64)
    } else {
        solve(false, alpha, |p| binomial_cdf_le(k, n, p))
    };
    (lo, hi)
}

/// Fails iff the one-sided Clopper-Pearson lower bound at [`ALPHA`] exceeds `claim`: the data refute "rate <=
/// claim". `id` names the assertion in the failure text.
pub fn claim_not_refuted(id: &str, k: u64, n: u64, claim: f64) -> Check {
    let (lo, _) = clopper_pearson(k, n, ALPHA);
    if lo > claim {
        Err(Failure::new(
            FailureKind::Statistical,
            format!("{id}: {k}/{n} refutes the claim {claim:e} (CP lower bound {lo:e})"),
        ))
    } else {
        Ok(())
    }
}

/// Fails iff the Clopper-Pearson interval at [`ALPHA`] per side does not meet `[lo, hi]`. With
/// `[claim/4, claim]` for an exact-law rate it also catches a check that is never made.
pub fn rate_in(id: &str, k: u64, n: u64, lo: f64, hi: f64) -> Check {
    let (cl, ch) = clopper_pearson(k, n, ALPHA);
    if ch < lo || cl > hi {
        Err(Failure::new(
            FailureKind::Statistical,
            format!("{id}: {k}/{n} has CP interval [{cl:e}, {ch:e}], outside [{lo:e}, {hi:e}]"),
        ))
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn closed_forms() {
        let (lo, hi) = clopper_pearson(0, 2000, ALPHA);
        assert_eq!(lo, 0.0);
        assert!((hi - (1.0 - ALPHA.powf(1.0 / 2000.0))).abs() < 1e-15);
        let (lo, hi) = clopper_pearson(64, 64, ALPHA);
        assert_eq!(hi, 1.0);
        assert!((lo - ALPHA.powf(1.0 / 64.0)).abs() < 1e-12);
        let (lo, _) = clopper_pearson(1, 1, ALPHA);
        assert!((lo - ALPHA).abs() < 1e-12);
    }

    #[test]
    fn tails_are_consistent() {
        for &(n, p) in &[(10u64, 0.3), (200, 0.01), (5000, 0.5), (1 << 15, 0.001)] {
            let mut prev = 1.0;
            for k in 0..=n.min(60) {
                let ge = binomial_tail_ge(k, n, p);
                assert!(ge <= prev + 1e-12);
                prev = ge;
                let le = binomial_cdf_le(k, n, p);
                let below = if k == 0 {
                    0.0
                } else {
                    1.0 - binomial_tail_ge(k, n, p)
                };
                assert!(
                    (le - below - ln_pmf_exp(k, n, p)).abs() < 1e-9,
                    "n={n} p={p} k={k}"
                );
            }
        }
    }

    fn ln_pmf_exp(k: u64, n: u64, p: f64) -> f64 {
        ln_pmf(k, n, p, 1.0 - p).exp()
    }

    #[test]
    fn monotone_in_k() {
        let mut prev = (0.0, 0.0);
        for k in 0..40 {
            let cur = clopper_pearson(k, 1000, ALPHA);
            assert!(cur.0 >= prev.0 && cur.1 >= prev.1);
            prev = cur;
        }
    }

    #[test]
    fn spot_values() {
        // (k=32, n=2^15): lo 3.6247e-4, hi 2.0682e-3 (prep S8 section 3.2).
        let (lo, hi) = clopper_pearson(32, 1 << 15, ALPHA);
        assert!((lo / 3.6247e-4 - 1.0).abs() < 1e-3 && (hi / 2.0682e-3 - 1.0).abs() < 1e-3);
        assert!(claim_not_refuted("spot", 137, 20_000, 6.836e-3).is_ok());
        assert!(claim_not_refuted("spot", 400, 20_000, 6.836e-3).is_err());
        assert!(rate_in("spot", 0, 100, 0.2, 0.5).is_err());
    }

    /// The committed 200-row table, generated by `scripts/dev/gen_cp.py` with 60-digit decimals.
    #[test]
    fn matches_the_committed_table() {
        let text = include_str!("../tests/data/cp_table.csv");
        let mut rows = 0;
        for line in text.lines().skip(1).filter(|l| !l.trim().is_empty()) {
            let f: Vec<&str> = line.split(',').collect();
            let (k, n): (u64, u64) = (f[1].parse().unwrap(), f[2].parse().unwrap());
            let alpha: f64 = f[3].parse().unwrap();
            let (want_lo, want_hi): (f64, f64) = (f[4].parse().unwrap(), f[5].parse().unwrap());
            let (lo, hi) = clopper_pearson(k, n, alpha);
            for (got, want, side) in [(lo, want_lo, "lo"), (hi, want_hi, "hi")] {
                let tol = 1e-9 * want.abs().max(1e-300);
                assert!(
                    (got - want).abs() <= tol,
                    "{} k={k} n={n} {side}: got {got:e} want {want:e}",
                    f[0]
                );
            }
            rows += 1;
        }
        assert_eq!(rows, 200);
    }
}

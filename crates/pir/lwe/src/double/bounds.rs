//! The correctness bound of DoublePIR (`Plan.bounds.paper`, label `"gaussian"`).
//!
//! Source: Henzinger et al., USENIX Security 2023, Appendix E.2, Theorem E.1 (equation (3) and
//! Propositions E.2 and E.3). A record is correct when every read it makes is correct, and each
//! read is one SimplePIR recovery, `|<row, e>| < Delta / 2` for a row of the database it reads
//! and a fresh discrete Gaussian `e`. For a row of length `r` with entries in `[-p/2, p/2)`,
//! `||row|| <= sqrt(r) p / 2` and [68, Lemma 2.2] gives `Pr[|<row, e>| >= Delta/2] <= 2 exp(-E)`
//! with `E = Delta^2 / (2 sigma^2 p^2 r)` (the "centered Gaussian" tail of `crate::bounds`).
//!
//! A record of `X = w` elements reads
//!
//! - `X` entries of the first-level database (rows of length `m`, the query `q1`), and
//! - `X * delta * (n + 1)` entries of the second-level databases (`H1'` and `a1'`, rows of length
//!   `l / X`, the query `q2`): `delta n` digits of the `n` entries of `H1` and `delta` digits of
//!   the entry of the first-level answer, for each of the `X` elements.
//!
//! The bound is the union of the two sums. For `X = 1` and `l = m` it is the paper's equation (3),
//! `(delta (n + 1) + 1) * 2 exp(-Delta^2 / (2 sigma^2 p^2 max(m, l)))`, up to the paper's use of
//! `max(m, l)` for both levels. The paper's `p` is any integer; here `p = 2^kappa`.
//! `delta_lin` equals `delta`: one Answer decodes exactly the reads of one record.

use keyword_pir_core::{BoundForm, Log2Prob, PirBounds, Result};

use super::params::Params;
use crate::scheme::Simple;

/// The label of the paper form.
pub(crate) const LABEL: &str = "gaussian";

const LN_2: f64 = std::f64::consts::LN_2;

/// `log2(2 exp(-E))` for the tail exponent of one read over a row of length `r`.
fn log2_tail(sigma: f64, p: &Params, r: f64) -> f64 {
    let big = p.big_delta() as f64;
    let pf = p.p as f64;
    let e = big * big / (2.0 * sigma * sigma * pf * pf * r);
    1.0 - e / LN_2
}

/// `log2` of the failure probability of one record of `x` elements, with LWE dimension `p.n`,
/// first-level width `p.m` and second-level width `p.l / x`.
pub(crate) fn log2_record_failure(sigma: f64, p: &Params, x: u64) -> Result<Log2Prob> {
    let reads2 = (x as f64) * (p.delta() as f64) * (p.n as f64 + 1.0);
    let first = Log2Prob::new((x as f64).log2() + log2_tail(sigma, p, p.m as f64))?;
    let second = Log2Prob::new(reads2.log2() + log2_tail(sigma, p, (p.l / x) as f64))?;
    Ok(first.union(second))
}

/// The two bound forms of a plan: the paper form and no alternative.
pub(crate) fn bound_forms(p: &Params, x: u64) -> Result<PirBounds> {
    let delta = log2_record_failure(Simple::SIGMA, p, x)?;
    Ok(PirBounds {
        paper: BoundForm {
            label: LABEL,
            delta,
            delta_lin: delta,
        },
        alt: None,
    })
}

#[cfg(test)]
mod tests {
    use super::super::params::PARAMS_CSV_DOUBLE;
    use super::*;

    fn at(n: u64, l: u64, m: u64, p: u64, x: u64) -> f64 {
        log2_record_failure(Simple::SIGMA, &Params { n, l, m, p }, x)
            .unwrap()
            .log2()
    }

    /// `params.csv` of the reference picks `p_double`, the largest `p` whose failure is at most
    /// `2^-40`, with `max(l, m) = 2^(log m)` (`PickParams` takes the first row whose `m` bound
    /// covers `max(l, m)`). The paper's equation (3) at `l = m = 2^(log m)`, `X = 1`, `n = 1024`
    /// reproduces it within one: `p_double` meets the target and `p_double + 2` does not.
    #[test]
    fn params_csv_double_rows_agree_with_the_bound() {
        let target = -40.0;
        for &(log_m, p_double) in &PARAMS_CSV_DOUBLE {
            let dim = 1u64 << log_m;
            let ok = |p: u64| at(1024, dim, dim, p, 1) <= target;
            assert!(
                ok(p_double),
                "log m = {log_m}: p_double = {p_double} must meet 2^-40"
            );
            assert!(
                !ok(p_double + 2),
                "log m = {log_m}: p_double + 2 must fail 2^-40 (the csv value is the largest p)"
            );
            let best = (2..=2048u64).filter(|&p| ok(p)).max().unwrap();
            assert!(
                (p_double..=p_double + 1).contains(&best),
                "log m = {log_m}: largest p with failure <= 2^-40 is {best}, csv says {p_double}"
            );
        }
    }

    /// The paper's table after Theorem E.1: `p = 929, 781, 657, 464, 328, 231` for `N = 2^26,
    /// 2^28, 2^30, 2^34, 2^38, 2^42` (square databases, `l = m = sqrt N`).
    #[test]
    fn paper_table_of_appendix_e1() {
        for (log_n, p) in [
            (26, 929u64),
            (28, 781),
            (30, 657),
            (34, 464),
            (38, 328),
            (42, 231),
        ] {
            let dim = 1u64 << (log_n / 2);
            assert!(at(1024, dim, dim, p, 1) <= -40.0, "N = 2^{log_n}");
            assert!(at(1024, dim, dim, p + 2, 1) > -40.0, "N = 2^{log_n}");
        }
    }

    #[test]
    fn the_bound_grows_with_the_record_width_and_the_database() {
        let base = at(256, 3 * 100, 20_000, 1 << 9, 3);
        assert!(
            at(256, 3 * 100, 20_000, 1 << 9, 6) > base,
            "more elements, more reads"
        );
        assert!(
            at(256, 3 * 100, 80_000, 1 << 9, 3) > base,
            "a wider database"
        );
        assert!(
            at(256, 3 * 1000, 20_000, 1 << 9, 3) >= base,
            "a taller database"
        );
        assert!(at(256, 3 * 100, 20_000, 1 << 8, 3) < base, "a smaller p");
    }

    #[test]
    fn forms_are_labelled_and_alt_is_none() {
        let b = bound_forms(
            &Params {
                n: 64,
                l: 3,
                m: 4096,
                p: 256,
            },
            3,
        )
        .unwrap();
        assert_eq!(b.paper.label, "gaussian");
        assert!(b.alt.is_none());
        assert_eq!(b.paper.delta, b.paper.delta_lin);
        assert!(b.paper.delta.log2() < -1000.0, "{:?}", b.paper.delta);
    }
}

//! Log-domain probabilities (D5).
use crate::error::{Error, Result};

/// log2 of a probability, always `<= 0`. [`Log2Prob::ZERO`] is `-inf` (impossible), [`Log2Prob::ONE`] is `0`.
///
/// Every probability in the framework is a `Log2Prob`, never a bare `f64`; nothing underflows.
#[derive(Clone, Copy, Debug, PartialEq, PartialOrd)]
pub struct Log2Prob(f64);

impl Log2Prob {
    /// The impossible event (`-inf`).
    pub const ZERO: Self = Log2Prob(f64::NEG_INFINITY);
    /// The certain event (`0`).
    pub const ONE: Self = Log2Prob(0.0);

    /// Wrap a base-2 logarithm; rejects NaN and clamps positive values to `0`.
    pub fn new(v: f64) -> Result<Self> {
        if v.is_nan() {
            Err(Error::invalid("NaN log2 probability"))
        } else {
            Ok(Log2Prob(v.min(0.0)))
        }
    }

    /// The base-2 logarithm.
    #[must_use]
    pub fn log2(self) -> f64 {
        self.0
    }

    /// `log2(2^a + 2^b)`, a stable log-sum-exp, capped at `0`.
    #[must_use]
    pub fn union(self, o: Self) -> Self {
        let (hi, lo) = if self.0 >= o.0 {
            (self.0, o.0)
        } else {
            (o.0, self.0)
        };
        if lo == f64::NEG_INFINITY {
            return Log2Prob(hi);
        }
        Log2Prob((hi + (1.0 + (lo - hi).exp2()).log2()).min(0.0))
    }

    /// Union bound over `n` events of this probability, capped at `0`. `n = 0` gives [`Log2Prob::ZERO`].
    #[must_use]
    pub fn times(self, n: u64) -> Self {
        if n == 0 {
            return Self::ZERO;
        }
        // u64 -> f64 may round above 2^53; the bound moves by < 2^-52 in log2, far below any reported digit.
        Log2Prob((self.0 + (n as f64).log2()).min(0.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arithmetic() {
        let h = Log2Prob::new(-1.0).unwrap();
        assert!((h.union(h).log2() - 0.0).abs() < 1e-12); // 1/2 + 1/2 = 1
        assert_eq!(h.union(Log2Prob::ZERO), h);
        assert_eq!(h.times(4), Log2Prob::ONE); // 4 * 1/2 = 2, capped at 1
        let tiny = Log2Prob::new(-100.0).unwrap();
        assert!((tiny.times(4).log2() + 98.0).abs() < 1e-12);
        assert_eq!(tiny.times(0), Log2Prob::ZERO);
        assert_eq!(Log2Prob::new(3.0).unwrap(), Log2Prob::ONE);
        assert!(Log2Prob::new(f64::NAN).is_err());
        assert!(tiny < h);
    }

    /// Edge cases of the impossible event and of huge counts (review #120).
    #[test]
    fn zero_and_huge_counts() {
        assert_eq!(Log2Prob::ZERO.union(Log2Prob::ZERO), Log2Prob::ZERO);
        assert_eq!(Log2Prob::ZERO.times(u64::MAX), Log2Prob::ZERO);
        assert_eq!(Log2Prob::ONE.union(Log2Prob::ONE), Log2Prob::ONE);
        let tiny = Log2Prob::new(-100.0).unwrap();
        // u64::MAX as f64 is 2^64, so the union bound is 2^-100 * 2^64 = 2^-36
        assert!((tiny.times(u64::MAX).log2() + 36.0).abs() < 1e-9);
        assert_eq!(Log2Prob::ONE.times(u64::MAX), Log2Prob::ONE);
    }
}

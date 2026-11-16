//! `Bounds`: Theorems 1-4 as a value. `compose_bounds` itself lives in `keyword-pir-compose`; the
//! plain data lives here so every `KeywordPir` can return it.
use crate::error::{Error, Result};
use crate::num::u64_of;
use crate::plan::{Basis, ConstructionKind};
use crate::prob::Log2Prob;

/// Which closed form a bound term uses (the 06 enum previously called `BoundForm`, renamed in D52).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum BoundLabel {
    /// The paper's form: the Bernstein tail for the ternary error (D117), the Gaussian tail for SimplePIR.
    Paper,
    /// The sub-Gaussian form (D21, D69); not proven in the paper.
    SubGaussian,
}

impl BoundLabel {
    /// The name an index PIR reports its second form under (`AdditivePir::plan_sum_alt`): `"paper"` or
    /// `"subgaussian"`. A report prints this name, so it never changes.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            BoundLabel::Paper => "paper",
            BoundLabel::SubGaussian => "subgaussian",
        }
    }

    /// The label a PIR's form name denotes: [`BoundLabel::name`] of each label, and `"bernstein"` and `"gaussian"`,
    /// the names of the two paper forms of `PirBounds::paper`. `None` for any other name, so a construction can
    /// refuse a form it does not know instead of relabelling it.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "paper" | "bernstein" | "gaussian" => Some(BoundLabel::Paper),
            "subgaussian" => Some(BoundLabel::SubGaussian),
            _ => None,
        }
    }
}

/// One additive term of a failure bound.
#[derive(Clone, Debug, PartialEq)]
pub struct BoundTerm {
    /// Term name, e.g. `"delta_R"`.
    pub name: &'static str,
    /// Value in the paper form.
    pub value: Log2Prob,
    /// The same term in another labelled form.
    pub alt: Option<(BoundLabel, Log2Prob)>,
    /// Provenance.
    pub basis: Basis,
}

/// A sum of terms and its total (the log-sum-exp union).
#[derive(Clone, Debug, PartialEq)]
pub struct BoundSum {
    /// The terms.
    pub terms: Vec<BoundTerm>,
    /// Union bound over the terms.
    pub total: Log2Prob,
}

impl BoundSum {
    /// Sum the terms: `total` is their union.
    #[must_use]
    pub fn new(terms: Vec<BoundTerm>) -> Self {
        let total = terms.iter().fold(Log2Prob::ZERO, |a, t| a.union(t.value));
        BoundSum { terms, total }
    }
}

/// `eps <= sum_{j < instances} eps_j` (all weights 1; Sigma_gen has `instances = d` on one PIR).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EpsRule {
    /// Number of summed instance advantages.
    pub instances: u32,
}

/// The `Q_Pi` an adversary of `Q` queries needs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum BudgetRule {
    /// `Q_Pi >= d (Q + 1) - 1` (Sigma_gen).
    DTimesQPlusOneMinusOne {
        /// Probes per key.
        d: u32,
    },
    /// `Q_Pi >= Q`.
    Q,
}

/// Counts that enter the reduction's running time `t`, as functions of `Q`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReductionOverhead {
    /// `Encode` runs.
    pub encode: u32,
    /// `Locate` runs `Q + locate_extra` times (2).
    pub locate_extra: u32,
    /// `Pi.Setup` runs (`d - 1` for Sigma_part and Sigma_hom).
    pub pi_setup: u32,
    /// `Pi.Query` runs `pi_query_per_q_plus_one * (Q + 1)` times (`d - 1`).
    pub pi_query_per_q_plus_one: u32,
}

/// The bounds of a construction instance (Theorems 1-4).
#[derive(Clone, Debug, PartialEq)]
pub struct Bounds {
    /// Which theorem applies.
    pub construction: ConstructionKind,
    /// Probes per key.
    pub d: u32,
    /// PIR instances.
    pub instances: u32,
    /// Theorem label.
    pub theorem: &'static str,
    /// Failure on a present key.
    pub delta: BoundSum,
    /// False-positive probability on an absent key.
    pub xi: BoundSum,
    /// How the instance advantages add up.
    pub eps: EpsRule,
    /// The `Q_Pi` budget rule.
    pub budget: BudgetRule,
    /// Overhead counts.
    pub overhead: ReductionOverhead,
}

impl Bounds {
    /// Total PIR advantage. `eps_pi` holds one advantage per instance, or a single advantage shared by all
    /// (Sigma_gen runs one PIR `d` times: a one-element slice is multiplied by `eps.instances`).
    ///
    /// Any other length (empty, short or long) is [`Error::ShapeMismatch`]: a short slice would silently
    /// under-report the advantage.
    ///
    /// `eps_pi` is a hardness assumption, not a probability of the construction, hence `f64`.
    pub fn eps_total(&self, eps_pi: &[f64]) -> Result<f64> {
        match eps_pi {
            [one] => Ok(f64::from(self.eps.instances) * one),
            many if many.len() == self.eps.instances as usize => Ok(many.iter().sum()),
            many => Err(Error::ShapeMismatch {
                what: "per-instance advantages",
                expected: u64::from(self.eps.instances),
                got: u64_of(many.len()),
            }),
        }
    }

    /// The `Q_Pi` an adversary making `q` queries requires (saturating).
    #[must_use]
    pub fn q_pi_required(&self, q: u64) -> u64 {
        match self.budget {
            BudgetRule::DTimesQPlusOneMinusOne { d } => u64::from(d)
                .saturating_mul(q.saturating_add(1))
                .saturating_sub(1),
            BudgetRule::Q => q,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(crate) fn sample(kind: ConstructionKind, budget: BudgetRule, instances: u32) -> Bounds {
        let term = |v: f64| BoundTerm {
            name: "t",
            value: Log2Prob::new(v).unwrap(),
            alt: Some((BoundLabel::SubGaussian, Log2Prob::new(v - 20.0).unwrap())),
            basis: Basis::Derived,
        };
        Bounds {
            construction: kind,
            d: 3,
            instances,
            theorem: "Thm 1",
            delta: BoundSum::new(vec![term(-40.0), term(-40.0)]),
            xi: BoundSum::new(vec![term(-64.0)]),
            eps: EpsRule { instances },
            budget,
            overhead: ReductionOverhead {
                encode: 1,
                locate_extra: 2,
                pi_setup: 0,
                pi_query_per_q_plus_one: 0,
            },
        }
    }

    #[test]
    fn sums_and_budgets() {
        let b = sample(
            ConstructionKind::Generic,
            BudgetRule::DTimesQPlusOneMinusOne { d: 3 },
            3,
        );
        assert!((b.delta.total.log2() + 39.0).abs() < 1e-9); // 2^-40 + 2^-40 = 2^-39
        assert_eq!(b.q_pi_required(10), 32);
        assert_eq!(b.eps_total(&[0.5]).unwrap(), 1.5);
        assert_eq!(b.eps_total(&[1.0, 2.0, 3.0]).unwrap(), 6.0);
        // short, empty and long slices are errors, not a silently smaller sum
        for bad in [&[][..], &[1.0, 2.0], &[1.0, 2.0, 3.0, 4.0]] {
            assert_eq!(
                b.eps_total(bad).unwrap_err().kind(),
                crate::error::ErrorKind::ShapeMismatch
            );
        }
        let p = sample(ConstructionKind::Partite, BudgetRule::Q, 3);
        assert_eq!(p.q_pi_required(10), 10);
    }
}

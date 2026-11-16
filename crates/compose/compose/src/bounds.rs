//! `compose_bounds`: Theorems 1-4 as a [`Bounds`] value.
//!
//! | Construction | delta (present key) | xi (absent key) | eps | Q relation |
//! |---|---|---|---|---|
//! | Sigma_gen (Thm 1) | `delta_R + d delta_Pi(N)` | `xi_R + d delta_Pi(N)` | `d eps_Pi` | `Q_Pi >= d (Q+1) - 1` |
//! | Sigma_part (Thm 2) | `delta_R + sum_j delta_j` | `xi_R + sum_j delta_j` | `sum_j eps_j` | `Q_Pi >= Q` |
//! | Sigma_hom (Thm 3) | `delta_R + delta_hom` | `xi_R + delta_hom` | `sum_j eps_j` | `Q_Pi >= Q` |
//! | Sigma_lane (Thm 4) | `delta_R + delta_lin` | `xi_R + delta_lin` | `eps_lin` | `Q_Pi >= Q` |
//!
//! All probability arithmetic is `Log2Prob` (`union`, `times`), never a bare `f64`.
use crate::inputs::{AdapterInputs, ComponentInputs};
use keyword_pir_core::*;

fn need(cond: bool, what: &'static str) -> Result<()> {
    if cond {
        Ok(())
    } else {
        Err(Error::invariant(what))
    }
}

/// Compose the bounds of a construction instance from its component values.
pub fn compose_bounds(i: &ComponentInputs) -> Result<Bounds> {
    let (adapter, d) = match &i.adapter {
        AdapterInputs::Probe(p) => (p.bounds, p.d),
        AdapterInputs::Linear(p) => (p.bounds, 1),
    };
    need(d >= 1, "an adapter with no probes")?;
    // The second form keeps the label its PIR reports. A PIR's `PirBounds` carries it as a name, which is mapped
    // to its `BoundLabel`; a name that denotes none is refused, never relabelled (#112). `AdditivePir` reports the
    // typed label itself.
    let pir_term =
        |name: &'static str, value: Log2Prob, alt: Option<(&str, Log2Prob)>| -> Result<BoundTerm> {
            let alt = match alt {
                None => None,
                Some((label, v)) => {
                    let label = BoundLabel::from_name(label).ok_or(Error::invariant(
                        "a PIR reports a second bound form that has no label",
                    ))?;
                    Some((label, v))
                }
            };
            Ok(BoundTerm {
                name,
                value,
                alt,
                basis: Basis::Derived,
            })
        };
    let fold = |f: &dyn Fn(&Plan) -> Option<Log2Prob>| -> Option<Log2Prob> {
        i.instances
            .iter()
            .try_fold(Log2Prob::ZERO, |a, p| f(p).map(|v| a.union(v)))
    };
    // The union of the second forms of all instances, under the label of the first.
    let fold_alt = |f: &dyn Fn(&BoundForm) -> Log2Prob| -> Option<(&'static str, Log2Prob)> {
        let label = i.instances.first()?.bounds.alt.as_ref()?.label;
        let v = i.instances.iter().try_fold(Log2Prob::ZERO, |a, p| {
            p.bounds.alt.as_ref().map(|b| a.union(f(b)))
        })?;
        Some((label, v))
    };
    let (term, eps, instances, budget, hybrid, theorem) = match i.kind {
        ConstructionKind::Generic => {
            need(i.instances.len() == 1, "Sigma_gen runs one PIR instance")?;
            let p = &i.instances[0];
            let t = pir_term(
                "d*delta_Pi(N)",
                p.bounds.paper.delta.times(u64::from(d)),
                p.bounds
                    .alt
                    .as_ref()
                    .map(|a| (a.label, a.delta.times(u64::from(d)))),
            )?;
            (
                t,
                d,
                1,
                BudgetRule::DTimesQPlusOneMinusOne { d },
                false,
                "Theorem 1 (Sigma_gen)",
            )
        }
        ConstructionKind::Partite => {
            need(
                i.instances.len() == d as usize,
                "Sigma_part runs d PIR instances",
            )?;
            let t = pir_term(
                "sum_j delta_j",
                fold(&|p| Some(p.bounds.paper.delta)).unwrap_or(Log2Prob::ZERO),
                fold_alt(&|a| a.delta),
            )?;
            (t, d, d, BudgetRule::Q, true, "Theorem 2 (Sigma_part)")
        }
        ConstructionKind::Homomorphic => {
            need(
                i.instances.len() == d as usize,
                "Sigma_hom runs d PIR instances",
            )?;
            let s = i.sum.ok_or(Error::invariant("Sigma_hom needs delta_hom"))?;
            let t = pir_term(
                "delta_hom",
                s.delta_hom,
                s.alt.map(|(label, v)| (label.name(), v)),
            )?;
            (t, d, d, BudgetRule::Q, true, "Theorem 3 (Sigma_hom)")
        }
        ConstructionKind::Linear => {
            need(i.instances.len() == 1, "Sigma_lane runs one PIR instance")?;
            let p = &i.instances[0];
            let t = pir_term(
                "delta_lin",
                p.bounds.paper.delta_lin,
                p.bounds.alt.as_ref().map(|a| (a.label, a.delta_lin)),
            )?;
            (t, 1, 1, BudgetRule::Q, false, "Theorem 4 (Sigma_lane)")
        }
        _ => return Err(Error::unsupported("construction kind")),
    };
    let r = |name: &'static str, value: Log2Prob| BoundTerm {
        name,
        value,
        alt: None,
        basis: adapter.basis,
    };
    Ok(Bounds {
        construction: i.kind,
        d,
        instances,
        theorem,
        delta: BoundSum::new(vec![r("delta_R", adapter.log2_delta), term.clone()]),
        xi: BoundSum::new(vec![r("xi_R", adapter.log2_xi), term]),
        eps: EpsRule { instances: eps },
        budget,
        overhead: ReductionOverhead {
            encode: 1,
            locate_extra: 2,
            pi_setup: if hybrid { d - 1 } else { 0 },
            pi_query_per_q_plus_one: if hybrid { d - 1 } else { 0 },
        },
    })
}

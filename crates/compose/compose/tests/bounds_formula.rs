//! The composition grid of Theorems 1-4, including the Q-budget clauses (D71): for each
//! construction, `d`, `delta_Pi` and adapter error pair, `compose_bounds` equals an independent f64 derivation.
mod support;
use keyword_pir_compose::*;
use keyword_pir_core::*;
use support::*;

fn lp(x: f64) -> Log2Prob {
    Log2Prob::new(lg(x)).unwrap()
}

fn plan_with(delta: f64, lin: f64, alt: Option<(f64, f64)>) -> Plan {
    let form = |label, d: f64, l: f64| BoundForm {
        label,
        delta: lp(d),
        delta_lin: lp(l),
    };
    Plan {
        sizes: Sizes {
            query: 40,
            answer: 24,
            partial: 24,
            hint: 0,
            public: 36,
            client_resident: 0,
            server_resident: 100,
            upload: 0,
        },
        work: Work {
            macs: 0,
            cells_processed: 10,
        },
        bounds: PirBounds {
            paper: form("paper", delta, lin),
            alt: alt.map(|(d, l)| form("subgaussian", d, l)),
        },
        arrangement: MatrixShape {
            rows: 10,
            lanes: 1,
            width: 3,
            space: PlainSpace::pow2(8).unwrap(),
        },
    }
}

fn probe_plan(d: u32, dr: f64, xi: f64) -> AdapterPlan {
    AdapterPlan {
        d,
        parts: vec![30; d as usize],
        cell_width: 3,
        expansion: 1.5,
        bounds: AdapterBounds {
            log2_delta: lp(dr),
            log2_xi: lp(xi),
            basis: Basis::Derived,
        },
        seed_bytes: 64,
        map_bytes: 0,
        aux_bytes: 0,
        basis: PlanBasis::Model,
        window: None,
    }
}

fn inputs(kind: ConstructionKind, d: u32, dpi: f64, dr: f64, xi: f64) -> ComponentInputs {
    let n = if matches!(kind, ConstructionKind::Generic | ConstructionKind::Linear) {
        1
    } else {
        d as usize
    };
    let adapter = if kind == ConstructionKind::Linear {
        AdapterInputs::Linear(LinearPlan {
            rows: 10,
            lanes: 3,
            cell_width: 3,
            expansion: 1.0,
            bounds: AdapterBounds {
                log2_delta: lp(dr),
                log2_xi: lp(xi),
                basis: Basis::Proven("Prop. 5"),
            },
            seed_bytes: 64,
            map_bytes: 0,
            aux_bytes: 0,
            basis: PlanBasis::Model,
        })
    } else {
        AdapterInputs::Probe(probe_plan(d, dr, xi))
    };
    ComponentInputs {
        kind,
        origin: CostOrigin::Planned {
            shape_basis: PlanBasis::Model,
        },
        store: StoreShape {
            m: 20,
            value_bytes: 16,
        },
        kappa: 8,
        w: 3,
        pir: "synthetic".into(),
        adapter_name: "synthetic".into(),
        adapter,
        instances: (0..n)
            .map(|j| {
                plan_with(
                    dpi * (1.0 + j as f64),
                    dpi * 3.0,
                    Some((dpi / 8.0, dpi / 4.0)),
                )
            })
            .collect(),
        sum: Some(SumInputs {
            delta_hom: lp(dpi * 2.5),
            alt: Some((BoundLabel::SubGaussian, lp(dpi / 3.0))),
        }),
        padding_cells: 0,
    }
}

#[test]
fn grid_matches_the_independent_formulas() {
    let adapters = [
        (0.0, 2f64.powi(-32)),
        (2f64.powi(-40), 2f64.powi(-30)),
        (0.01, 0.02),
    ];
    for kind in [
        ConstructionKind::Generic,
        ConstructionKind::Partite,
        ConstructionKind::Homomorphic,
        ConstructionKind::Linear,
    ] {
        for d in [1u32, 2, 3, 4] {
            for dpi in [0.0, 2f64.powi(-20), 2f64.powi(-7)] {
                for (dr, xi) in adapters {
                    let i = inputs(kind, d, dpi, dr, xi);
                    let b = compose_bounds(&i).unwrap();
                    let dd = f64::from(d);
                    let term = match kind {
                        ConstructionKind::Generic => (dd * dpi).min(1.0),
                        ConstructionKind::Partite => (0..d)
                            .map(|j| dpi * (1.0 + f64::from(j)))
                            .sum::<f64>()
                            .min(1.0),
                        ConstructionKind::Homomorphic => dpi * 2.5,
                        _ => dpi * 3.0,
                    };
                    let tag = format!("{kind:?} d={d} dpi={dpi} dr={dr}");
                    assert!(
                        same(b.delta.total.log2(), lg(dr + term)),
                        "{tag}: delta {} vs {}",
                        b.delta.total.log2(),
                        lg(dr + term)
                    );
                    assert!(same(b.xi.total.log2(), lg(xi + term)), "{tag}: xi");
                    assert_eq!(b.construction, kind);
                    let (eps, inst, hybrid) = match kind {
                        ConstructionKind::Generic => (d, 1, false),
                        ConstructionKind::Partite | ConstructionKind::Homomorphic => (d, d, true),
                        _ => (1, 1, false),
                    };
                    assert_eq!((b.eps.instances, b.instances), (eps, inst), "{tag}");
                    assert_eq!(
                        b.d,
                        if kind == ConstructionKind::Linear {
                            1
                        } else {
                            d
                        },
                        "{tag}"
                    );
                    for q in [0u64, 1, 2, 10, 1000] {
                        let want = if kind == ConstructionKind::Generic {
                            u64::from(d) * (q + 1) - 1
                        } else {
                            q
                        };
                        assert_eq!(b.q_pi_required(q), want, "{tag}: Q-budget at Q = {q}");
                    }
                    let o = b.overhead;
                    let dm1 = if hybrid { d - 1 } else { 0 };
                    assert_eq!(
                        (
                            o.encode,
                            o.locate_extra,
                            o.pi_setup,
                            o.pi_query_per_q_plus_one
                        ),
                        (1, 2, dm1, dm1),
                        "{tag}"
                    );
                    // eps_total: Sigma_gen multiplies one advantage by d; the others sum per-instance advantages.
                    let adv = [0.5, 0.25, 0.125, 0.0625];
                    let total = match kind {
                        ConstructionKind::Generic => dd * 0.5,
                        ConstructionKind::Linear => 0.5,
                        _ => adv[..d as usize].iter().sum(),
                    };
                    let given: &[f64] =
                        if kind == ConstructionKind::Generic || kind == ConstructionKind::Linear {
                            &adv[..1]
                        } else {
                            &adv[..d as usize]
                        };
                    assert!(
                        (b.eps_total(given).unwrap() - total).abs() < 1e-12,
                        "{tag}: eps"
                    );
                    // The second labelled form is reported next to the paper form on the PIR term.
                    let pir_term = &b.delta.terms[1];
                    assert!(pir_term.alt.is_some() || dpi == 0.0, "{tag}: alt");
                }
            }
        }
    }
}

/// #112: the name a PIR's `PirBounds` reports for its second form is mapped to its `BoundLabel`; a name that
/// denotes none is refused, never relabelled.
#[test]
fn an_unknown_alt_form_name_is_refused() {
    let dpi = 2f64.powi(-12);
    let mut i = inputs(ConstructionKind::Generic, 3, dpi, 0.0, 2f64.powi(-32));
    assert!(compose_bounds(&i).is_ok());
    i.instances[0].bounds.alt.as_mut().unwrap().label = "mystery";
    assert!(compose_bounds(&i).is_err());
}

#[test]
fn alt_forms_are_composed_like_the_paper_forms() {
    let dpi = 2f64.powi(-12);
    let b = compose_bounds(&inputs(
        ConstructionKind::Generic,
        3,
        dpi,
        0.0,
        2f64.powi(-32),
    ))
    .unwrap();
    let (label, alt) = b.delta.terms[1].alt.unwrap();
    assert_eq!(label, BoundLabel::SubGaussian);
    assert!(same(alt.log2(), lg(3.0 * dpi / 8.0)));
    let b = compose_bounds(&inputs(
        ConstructionKind::Linear,
        1,
        dpi,
        0.0,
        2f64.powi(-32),
    ))
    .unwrap();
    assert!(
        same(b.delta.terms[1].alt.unwrap().1.log2(), lg(dpi / 4.0)),
        "delta_lin alt"
    );
    let b = compose_bounds(&inputs(
        ConstructionKind::Homomorphic,
        3,
        dpi,
        0.0,
        2f64.powi(-32),
    ))
    .unwrap();
    assert!(
        same(b.delta.terms[1].alt.unwrap().1.log2(), lg(dpi / 3.0)),
        "delta_hom alt"
    );
}

#[test]
fn inconsistent_inputs_are_errors() {
    let mut i = inputs(ConstructionKind::Partite, 3, 0.01, 0.0, 0.001);
    i.instances.pop();
    assert_eq!(compose_bounds(&i).unwrap_err().kind(), ErrorKind::Invariant);
    assert_eq!(compose_costs(&i).unwrap_err().kind(), ErrorKind::Invariant);
    let mut i = inputs(ConstructionKind::Homomorphic, 3, 0.01, 0.0, 0.001);
    i.sum = None;
    assert_eq!(compose_bounds(&i).unwrap_err().kind(), ErrorKind::Invariant);
    let mut i = inputs(ConstructionKind::Generic, 3, 0.01, 0.0, 0.001);
    i.instances.clear();
    assert_eq!(compose_costs(&i).unwrap_err().kind(), ErrorKind::Invariant);
}

#[test]
fn byte_columns_follow_the_formulas_of_section_6_2() {
    let (d, dd) = (3u32, 3u64);
    for kind in [
        ConstructionKind::Generic,
        ConstructionKind::Partite,
        ConstructionKind::Homomorphic,
        ConstructionKind::Linear,
    ] {
        let i = inputs(kind, d, 0.01, 0.0, 0.001);
        let c = compose_costs(&i).unwrap();
        let n = i.instances.len() as u64;
        let (q, a) = (40u64, 24u64);
        let (queries, answers) = match kind {
            ConstructionKind::Generic | ConstructionKind::Partite => (3, 3),
            ConstructionKind::Homomorphic => (3, 1),
            _ => (1, 1),
        };
        assert_eq!((c.queries, c.answers), (queries, answers), "{kind:?}");
        let per_query = if kind == ConstructionKind::Generic {
            dd
        } else {
            n
        };
        assert_eq!(c.query_bytes, per_query * q, "{kind:?}");
        let ans = if kind == ConstructionKind::Homomorphic {
            1
        } else if kind == ConstructionKind::Generic {
            dd
        } else {
            n
        };
        assert_eq!(c.answer_bytes, ans * a, "{kind:?}");
        assert_eq!(
            c.answer_cells,
            per_query * 10,
            "{kind:?}: cells processed by all Answer runs"
        );
        assert_eq!(
            c.server_extra_ops,
            if kind == ConstructionKind::Homomorphic {
                2 * 3
            } else {
                0
            }
        );
        assert_eq!(c.adapter_seed_bytes, 64 + 8);
        assert_eq!(u64::from(c.instances), n);
        assert!(
            c.origin
                == CostOrigin::Planned {
                    shape_basis: PlanBasis::Model
                }
        );
    }
}

//! Section 6.3 of the design: the built shapes of the six rows of paper Table II fed into `compose_costs` give
//! the printed payload bytes. The byte columns match only because they are payload bytes (D51).
mod support;
use keyword_pir_compose::*;
use keyword_pir_core::*;

/// A PIR instance in the LWE size formulas: query `4 rho`, answer `4 omega`, hint `4 n omega`.
fn lwe_plan(rho: u32, lanes: u32, w: u32, n: u64, cells: u64) -> Plan {
    let shape = MatrixShape {
        rows: rho,
        lanes,
        width: w,
        space: PlainSpace::pow2(9).unwrap(),
    };
    let hint = 4 * n * shape.omega();
    let bf = BoundForm {
        label: "lwe",
        delta: Log2Prob::ZERO,
        delta_lin: Log2Prob::ZERO,
    };
    Plan {
        sizes: Sizes {
            query: 4 * u64::from(rho),
            answer: 4 * shape.omega(),
            partial: 4 * shape.omega(),
            hint,
            public: hint + 52,
            client_resident: 0,
            server_resident: 0,
        },
        work: Work {
            macs: 0,
            cells_processed: cells,
        },
        bounds: PirBounds {
            paper: bf,
            alt: None,
        },
        arrangement: shape,
    }
}

fn adapter(d: u32, parts: Vec<u64>, w: u32) -> AdapterInputs {
    AdapterInputs::Probe(AdapterPlan {
        d,
        parts,
        cell_width: w,
        expansion: 1.13,
        bounds: AdapterBounds {
            log2_delta: Log2Prob::ZERO,
            log2_xi: Log2Prob::ZERO,
            basis: Basis::Derived,
        },
        seed_bytes: 60,
        map_bytes: 0,
        aux_bytes: 0,
        basis: PlanBasis::Model,
        window: None,
    })
}

fn cost(kind: ConstructionKind, adapter: AdapterInputs, instances: Vec<Plan>, w: u32) -> Table2Row {
    let i = ComponentInputs {
        kind,
        origin: CostOrigin::Built,
        store: StoreShape {
            m: 1_000_000,
            value_bytes: 256,
        },
        kappa: 9,
        w,
        pir: "frodo".into(),
        adapter_name: "table".into(),
        adapter,
        instances,
        sum: Some(SumInputs {
            delta_hom: Log2Prob::ZERO,
            alt: None,
        }),
        padding_cells: 0,
    };
    compose_costs(&i).unwrap().table2_row()
}

fn one_decimal(x: f64) -> f64 {
    (x * 10.0).round() / 10.0
}

fn two_decimals(x: f64) -> f64 {
    (x * 100.0).round() / 100.0
}

#[test]
fn the_six_table_ii_rows() {
    // KPIR^KVS-S: N = 1,130,496, w = 235, rho = 2^14, L = 69, omega = 16,215, n = 1275.
    let n = 1_130_496;
    let r = cost(
        ConstructionKind::Generic,
        adapter(3, vec![n], 235),
        vec![lwe_plan(1 << 14, 69, 235, 1275, n)],
        235,
    );
    assert_eq!(
        (
            one_decimal(r.query_kb),
            one_decimal(r.answer_kb),
            one_decimal(r.hint_mb)
        ),
        (196.6, 194.6, 82.7)
    );
    assert_eq!((r.queries, r.answers), (3, 3));
    // Interleave_BFF-S: N_j = 376,832, rho = 9,421, omega = 9,400.
    let parts = vec![376_832u64; 3];
    let inst = (0..3)
        .map(|_| lwe_plan(9_421, 40, 235, 1275, 376_832))
        .collect::<Vec<_>>();
    let r = cost(
        ConstructionKind::Partite,
        adapter(3, parts.clone(), 235),
        inst,
        235,
    );
    assert_eq!(
        (
            one_decimal(r.query_kb),
            one_decimal(r.answer_kb),
            one_decimal(r.hint_mb)
        ),
        (113.1, 112.8, 143.8)
    );
    assert!((r.work - 1.0).abs() < 1e-9);
    // LanePIR-S: rho = 15,282, L = 66, omega = 15,510.
    let lane = AdapterInputs::Linear(LinearPlan {
        rows: 15_282,
        lanes: 66,
        cell_width: 235,
        expansion: 1.009,
        bounds: AdapterBounds {
            log2_delta: Log2Prob::ZERO,
            log2_xi: Log2Prob::ZERO,
            basis: Basis::Derived,
        },
        seed_bytes: 90,
        map_bytes: 0,
        aux_bytes: 0,
        basis: PlanBasis::Model,
    });
    let r = cost(
        ConstructionKind::Linear,
        lane,
        vec![lwe_plan(15_282, 66, 235, 1275, 15_282 * 66)],
        235,
    );
    assert_eq!(
        (
            one_decimal(r.query_kb),
            one_decimal(r.answer_kb),
            one_decimal(r.hint_mb)
        ),
        (61.1, 62.0, 79.1)
    );
    assert_eq!((r.queries, r.answers), (1, 1));
    // KPIR^KVS-F: rho = N, one record per row (w = 235), n = 1566.
    let r = cost(
        ConstructionKind::Generic,
        adapter(3, vec![n], 235),
        vec![lwe_plan(n as u32, 1, 235, 1566, n)],
        235,
    );
    assert_eq!(
        (
            r.query_kb.round(),
            two_decimals(r.answer_kb),
            two_decimals(r.hint_mb)
        ),
        (13_566.0, 2.82, 1.47)
    );
    // Sigma_hom-F: 3 instances of 376,832 rows; one answer.
    let inst = (0..3)
        .map(|_| lwe_plan(376_832, 1, 235, 1566, 376_832))
        .collect::<Vec<_>>();
    let r = cost(
        ConstructionKind::Homomorphic,
        adapter(3, parts, 235),
        inst,
        235,
    );
    assert_eq!(
        (
            r.query_kb.round(),
            two_decimals(r.answer_kb),
            two_decimals(r.hint_mb)
        ),
        (4_522.0, 0.94, 4.42)
    );
    assert_eq!((r.queries, r.answers), (3, 1));
    // LanePIR-F: rho = 252,526, L = 4, omega = 940.
    let lane = AdapterInputs::Linear(LinearPlan {
        rows: 252_526,
        lanes: 4,
        cell_width: 235,
        expansion: 1.0,
        bounds: AdapterBounds {
            log2_delta: Log2Prob::ZERO,
            log2_xi: Log2Prob::ZERO,
            basis: Basis::Derived,
        },
        seed_bytes: 90,
        map_bytes: 0,
        aux_bytes: 0,
        basis: PlanBasis::Model,
    });
    let r = cost(
        ConstructionKind::Linear,
        lane,
        vec![lwe_plan(252_526, 4, 235, 1566, 252_526 * 4)],
        235,
    );
    assert_eq!(
        (
            r.query_kb.round(),
            two_decimals(r.answer_kb),
            two_decimals(r.hint_mb)
        ),
        (1_010.0, 3.76, 5.89)
    );
}

//! Table II of the final paper (`tab:steps`), all thirteen rows: the byte formulas of `compose_costs` (D51)
//! applied to the shapes the recipes build give the printed query, answer and hint columns, the number of
//! queries and answers, the expansion `e` and the work in millions of elements of `Z_p`.
//!
//! What is tied to the recipes: `kappa` and `n` (read from the recipe text, so `w` follows from `kappa`) and every
//! shape the recipe pins under `[expect."256"]` (`rho`, `lanes`, `n_cells`, `expansion`). Changing a recipe's
//! `kappa` or pin changes a row here and fails against the paper's number. What is typed here: the shape of the
//! index PIR (`rho`, `L`) for the rows whose recipe pins none (the `ShapePolicy` of the LWE crate, not a
//! dependency of compose), as `keyword-pir estimate` and the paper print them. The recipes' own build is checked
//! by the zoo and the bench pins; this test checks the arithmetic and the paper's table.
use keyword_pir_compose::*;
use keyword_pir_core::*;

const KVS_S: &str = include_str!("../../../../recipes/kpir-kvs-s.toml");
const HASH_S: &str = include_str!("../../../../recipes/kpir-hash-s.toml");
const IBFF_S: &str = include_str!("../../../../recipes/ibff-s.toml");
const RISE_S: &str = include_str!("../../../../recipes/risepir-s.toml");
const INDEX_S: &str = include_str!("../../../../recipes/kpir-index-s.toml");
const LANE_S: &str = include_str!("../../../../recipes/lanepir-s.toml");
const KVS_F: &str = include_str!("../../../../recipes/kpir-kvs-f.toml");
const HASH_F: &str = include_str!("../../../../recipes/kpir-hash-f.toml");
const IBFF_F: &str = include_str!("../../../../recipes/ibff-f.toml");
const RISE_F: &str = include_str!("../../../../recipes/risepir-f.toml");
const HOM_F: &str = include_str!("../../../../recipes/ibff-hom-f.toml");
const CHL_F: &str = include_str!("../../../../recipes/chalamet-layout-f.toml");
const LANE_F: &str = include_str!("../../../../recipes/lanepir-f.toml");

/// The value of `key` in `[section]` of a recipe, as a number (`_` separators allowed).
fn number(recipe: &str, section: &str, key: &str) -> Option<f64> {
    let mut current = "";
    for line in recipe.lines().map(str::trim) {
        if let Some(s) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            current = s;
        } else if current == section {
            if let Some((k, v)) = line.split_once('=') {
                if k.trim() == key {
                    return v.trim().replace('_', "").parse().ok();
                }
            }
        }
    }
    None
}

fn pir_value(recipe: &str, key: &str) -> u64 {
    number(recipe, "pir", key).unwrap_or_else(|| panic!("recipe has no [pir] {key}")) as u64
}

fn pin(recipe: &str, key: &str) -> f64 {
    number(recipe, "expect.\"256\"", key).unwrap_or_else(|| panic!("recipe pins no {key}"))
}

/// What a recipe fixes: `kappa`, `n`, and the cell width `w` of a 256 B value with `f = 64`.
struct Fixed {
    kappa: u32,
    n: u64,
    w: u32,
}

fn fixed(recipe: &str) -> Fixed {
    let kappa = pir_value(recipe, "kappa") as u32;
    let w = PayloadCodec::new(64, 256, PlainSpace::pow2(kappa).unwrap())
        .unwrap()
        .width();
    Fixed {
        kappa,
        n: pir_value(recipe, "n"),
        w,
    }
}

/// A PIR instance in the LWE size formulas: query `4 rho`, answer `4 omega`, hint `4 n omega`.
fn lwe_plan(fx: &Fixed, rho: u32, lanes: u32, width: u32) -> Plan {
    let shape = MatrixShape {
        rows: rho,
        lanes,
        width,
        space: PlainSpace::pow2(fx.kappa).unwrap(),
    };
    let hint = 4 * fx.n * shape.omega();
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
            upload: 0,
        },
        work: Work {
            macs: 0,
            cells_processed: u64::from(rho) * u64::from(lanes),
        },
        bounds: PirBounds {
            paper: bf,
            alt: None,
        },
        arrangement: shape,
    }
}

fn probe(d: u32, parts: Vec<u64>, cell_width: u32, expansion: f64) -> AdapterInputs {
    AdapterInputs::Probe(AdapterPlan {
        d,
        parts,
        cell_width,
        expansion,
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

fn linear(rows: u32, lanes: u32, cell_width: u32, expansion: f64, map_bytes: u64) -> AdapterInputs {
    AdapterInputs::Linear(LinearPlan {
        rows,
        lanes,
        cell_width,
        expansion,
        bounds: AdapterBounds {
            log2_delta: Log2Prob::ZERO,
            log2_xi: Log2Prob::ZERO,
            basis: Basis::Derived,
        },
        seed_bytes: 90,
        map_bytes,
        aux_bytes: 0,
        basis: PlanBasis::Model,
    })
}

fn cost(
    fx: &Fixed,
    kind: ConstructionKind,
    pir: &str,
    adapter: AdapterInputs,
    instances: Vec<Plan>,
) -> CostReport {
    let i = ComponentInputs {
        kind,
        origin: CostOrigin::Built,
        store: StoreShape {
            m: 1_000_000,
            value_bytes: 256,
        },
        kappa: fx.kappa,
        w: fx.w,
        pir: pir.into(),
        adapter_name: "table".into(),
        adapter,
        instances,
        sum: Some(SumInputs {
            delta_hom: Log2Prob::ZERO,
            alt: None,
        }),
        padding_cells: 0,
    };
    compose_costs(&i).unwrap()
}

/// A row as the paper prints it: (queries, answers), `e`, work in millions of elements, query kB, answer kB,
/// hint MB, each with the decimals the paper prints.
struct Printed {
    qa: (u32, u32),
    e: f64,
    work_m: f64,
    query_kb: (f64, i32),
    answer_kb: (f64, i32),
    hint_mb: (f64, i32),
}

fn round(x: f64, decimals: i32) -> f64 {
    let s = 10f64.powi(decimals);
    (x * s).round() / s
}

/// Compare a built cost report with the printed row. `cell_elems` is the number of elements of `Z_p` in one
/// cell the PIR multiplies (the adapter's cell width), for the work column.
#[track_caller]
fn assert_row(name: &str, r: &CostReport, cell_elems: u64, p: &Printed) {
    assert_eq!((r.queries, r.answers), p.qa, "{name}: q, a");
    assert_eq!(round(r.expansion, 3), p.e, "{name}: e");
    assert_eq!(
        round((r.answer_cells * cell_elems) as f64 / 1e6, 1),
        p.work_m,
        "{name}: work (M)"
    );
    // the same column from the report itself, by the definition of the bench report (`answer_runs * rho * omega`)
    assert_eq!(
        round(r.work_elements().expect("a report with queries") / 1e6, 1),
        p.work_m,
        "{name}: work_elements (M)"
    );
    let t = r.table2_row();
    assert_eq!(
        round(t.query_kb, p.query_kb.1),
        p.query_kb.0,
        "{name}: query"
    );
    assert_eq!(
        round(t.answer_kb, p.answer_kb.1),
        p.answer_kb.0,
        "{name}: answer"
    );
    assert_eq!(round(t.hint_mb, p.hint_mb.1), p.hint_mb.0, "{name}: hint");
}

/// The `d = 3` Bff of the Table II rows: `N = 1 130 496` cells (pinned by the Chalamet-layout recipe, whose
/// build is one array) and its expansion.
fn bff() -> (u64, f64) {
    (pin(CHL_F, "n_cells") as u64, pin(CHL_F, "expansion"))
}

// ---- SimplePIR, n = 1275 --------------------------------------------------------------------------------------

#[test]
fn simplepir_rows() {
    let (n_bff, e_bff) = bff();
    // KPIR^KVS-S: one array of N cells; the auto shape is rho = 2^14, L = 69.
    let fx = fixed(KVS_S);
    let r = cost(
        &fx,
        ConstructionKind::Generic,
        "simple",
        probe(3, vec![n_bff], fx.w, e_bff),
        vec![lwe_plan(&fx, 1 << 14, 69, fx.w)],
    );
    let p = Printed {
        qa: (3, 3),
        e: 1.130,
        work_m: 797.0,
        query_kb: (196.6, 1),
        answer_kb: (194.6, 1),
        hint_mb: (82.7, 1),
    };
    assert_row("KPIR^KVS-S", &r, u64::from(fx.w), &p);
    // KPIR^hash-S: the bins of the recipe's build, `b_max = e * m / bins` slots of one record each.
    let fx = fixed(HASH_S);
    let (bins, e) = (pin(HASH_S, "n_cells") as u64, pin(HASH_S, "expansion"));
    let b_max = (e * 1e6 / bins as f64).round() as u32;
    let r = cost(
        &fx,
        ConstructionKind::Generic,
        "simple",
        probe(1, vec![bins], b_max * fx.w, e),
        vec![lwe_plan(&fx, bins as u32, 1, b_max * fx.w)],
    );
    let p = Printed {
        qa: (1, 1),
        e: 1.569,
        work_m: 368.8,
        query_kb: (61.5, 1),
        answer_kb: (95.9, 1),
        hint_mb: (122.2, 1),
    };
    assert_row("KPIR^hash-S", &r, u64::from(b_max * fx.w), &p);
    // IBFF-S: three parts of N / 3 cells, rho = 9 421, L = 40 each.
    let fx = fixed(IBFF_S);
    let r = cost(
        &fx,
        ConstructionKind::Partite,
        "simple",
        probe(3, vec![n_bff / 3; 3], fx.w, e_bff),
        (0..3).map(|_| lwe_plan(&fx, 9_421, 40, fx.w)).collect(),
    );
    assert!((r.work_multiple - 1.0).abs() < 1e-4, "work is N");
    let p = Printed {
        qa: (3, 3),
        e: 1.130,
        work_m: 265.7,
        query_kb: (113.1, 1),
        answer_kb: (112.8, 1),
        hint_mb: (143.8, 1),
    };
    assert_row("IBFF-S", &r, u64::from(fx.w), &p);
    // RisePIR-S: two parts of the Scf's pinned cells; a cell is a bucket of four records; rho = 10 923, L = 12.
    let fx = fixed(RISE_S);
    let (cells, e) = (pin(RISE_S, "n_cells") as u64, pin(RISE_S, "expansion"));
    let bucket = 4 * fx.w;
    let r = cost(
        &fx,
        ConstructionKind::Partite,
        "simple",
        probe(2, vec![cells / 2; 2], bucket, e),
        (0..2).map(|_| lwe_plan(&fx, 10_923, 12, bucket)).collect(),
    );
    let p = Printed {
        qa: (2, 2),
        e: 1.049,
        work_m: 246.4,
        query_kb: (87.4, 1),
        answer_kb: (90.2, 1),
        hint_mb: (115.1, 1),
    };
    assert_row("RisePIR-S", &r, u64::from(bucket), &p);
    // KPIR^index: the rows and lanes of the recipe's build, and its client map.
    let fx = fixed(INDEX_S);
    let (rho, lanes) = (pin(INDEX_S, "rho") as u32, pin(INDEX_S, "lanes") as u32);
    let (e, map) = (pin(INDEX_S, "expansion"), pin(INDEX_S, "map_bytes") as u64);
    let r = cost(
        &fx,
        ConstructionKind::Linear,
        "simple",
        linear(rho, lanes, fx.w, e, map),
        vec![lwe_plan(&fx, rho, lanes, fx.w)],
    );
    assert_eq!(round(r.client_map_bytes as f64 / 1e3, 1), 311.3, "map kB");
    let p = Printed {
        qa: (1, 1),
        e: 1.180,
        work_m: 277.4,
        query_kb: (61.3, 1),
        answer_kb: (72.4, 1),
        hint_mb: (92.3, 1),
    };
    assert_row("KPIR^index", &r, u64::from(fx.w), &p);
    // LanePIR-S.
    let fx = fixed(LANE_S);
    let (rho, lanes) = (pin(LANE_S, "rho") as u32, pin(LANE_S, "lanes") as u32);
    let r = cost(
        &fx,
        ConstructionKind::Linear,
        "simple",
        linear(rho, lanes, fx.w, pin(LANE_S, "expansion"), 0),
        vec![lwe_plan(&fx, rho, lanes, fx.w)],
    );
    let p = Printed {
        qa: (1, 1),
        e: 1.008,
        work_m: 236.9,
        query_kb: (61.1, 1),
        answer_kb: (62.0, 1),
        hint_mb: (79.1, 1),
    };
    assert_row("LanePIR-S", &r, u64::from(fx.w), &p);
}

// ---- FrodoPIR, n = 1566 ---------------------------------------------------------------------------------------

#[test]
fn frodopir_rows() {
    let (n_bff, e_bff) = bff();
    // KPIR^KVS-F: one record per row.
    let fx = fixed(KVS_F);
    let r = cost(
        &fx,
        ConstructionKind::Generic,
        "frodo",
        probe(3, vec![n_bff], fx.w, e_bff),
        vec![lwe_plan(&fx, n_bff as u32, 1, fx.w)],
    );
    let p = Printed {
        qa: (3, 3),
        e: 1.130,
        work_m: 797.0,
        query_kb: (13_566.0, 0),
        answer_kb: (2.82, 2),
        hint_mb: (1.47, 2),
    };
    assert_row("KPIR^KVS-F", &r, u64::from(fx.w), &p);
    // KPIR^hash-F: kappa = 11 (a recipe value), so w = 192; the pinned bins hold `b_max` slots.
    let fx = fixed(HASH_F);
    assert_eq!(fx.kappa, 11, "the recipe's kappa");
    let (bins, e) = (pin(HASH_F, "n_cells") as u64, pin(HASH_F, "expansion"));
    let b_max = (e * 1e6 / bins as f64).round() as u32;
    let r = cost(
        &fx,
        ConstructionKind::Generic,
        "frodo",
        probe(1, vec![bins], b_max * fx.w, e),
        vec![lwe_plan(&fx, bins as u32, 1, b_max * fx.w)],
    );
    let p = Printed {
        qa: (1, 1),
        e: 1.492,
        work_m: 286.5,
        query_kb: (61.5, 1),
        answer_kb: (74.5, 1),
        hint_mb: (116.7, 1),
    };
    assert_row("KPIR^hash-F", &r, u64::from(b_max * fx.w), &p);
    // IBFF-F: three parts of N / 3 rows.
    let fx = fixed(IBFF_F);
    let part = n_bff / 3;
    let r = cost(
        &fx,
        ConstructionKind::Partite,
        "frodo",
        probe(3, vec![part; 3], fx.w, e_bff),
        (0..3)
            .map(|_| lwe_plan(&fx, part as u32, 1, fx.w))
            .collect(),
    );
    let p = Printed {
        qa: (3, 3),
        e: 1.130,
        work_m: 265.7,
        query_kb: (4_522.0, 0),
        answer_kb: (2.82, 2),
        hint_mb: (4.42, 2),
    };
    assert_row("IBFF-F", &r, u64::from(fx.w), &p);
    // RisePIR-F: kappa = 10 (w = 212); two parts, a bucket of four records per cell.
    let fx = fixed(RISE_F);
    assert_eq!((fx.kappa, fx.w), (10, 212), "the recipe's kappa");
    let (cells, e) = (pin(RISE_F, "n_cells") as u64, pin(RISE_F, "expansion"));
    let bucket = 4 * fx.w;
    let r = cost(
        &fx,
        ConstructionKind::Partite,
        "frodo",
        probe(2, vec![cells / 2; 2], bucket, e),
        (0..2)
            .map(|_| lwe_plan(&fx, (cells / 2) as u32, 1, bucket))
            .collect(),
    );
    let p = Printed {
        qa: (2, 2),
        e: 1.049,
        work_m: 222.3,
        query_kb: (1_049.0, 0),
        answer_kb: (6.78, 2),
        hint_mb: (10.6, 1),
    };
    assert_row("RisePIR-F", &r, u64::from(bucket), &p);
    // IBFF-hom-F: the same three instances, one merged answer.
    let fx = fixed(HOM_F);
    let r = cost(
        &fx,
        ConstructionKind::Homomorphic,
        "frodo",
        probe(3, vec![part; 3], fx.w, e_bff),
        (0..3)
            .map(|_| lwe_plan(&fx, part as u32, 1, fx.w))
            .collect(),
    );
    let p = Printed {
        qa: (3, 1),
        e: 1.130,
        work_m: 265.7,
        query_kb: (4_522.0, 0),
        answer_kb: (0.94, 2),
        hint_mb: (4.42, 2),
    };
    assert_row("IBFF-hom-F", &r, u64::from(fx.w), &p);
    // The Chalamet layout: one lane of the pinned rows.
    let fx = fixed(CHL_F);
    let (rho, lanes) = (pin(CHL_F, "rho") as u32, pin(CHL_F, "lanes") as u32);
    let r = cost(
        &fx,
        ConstructionKind::Linear,
        "frodo",
        linear(rho, lanes, fx.w, e_bff, 0),
        vec![lwe_plan(&fx, rho, lanes, fx.w)],
    );
    let p = Printed {
        qa: (1, 1),
        e: 1.130,
        work_m: 265.7,
        query_kb: (4_522.0, 0),
        answer_kb: (0.94, 2),
        hint_mb: (1.47, 2),
    };
    assert_row("Chalamet layout", &r, u64::from(fx.w), &p);
    // LanePIR-F: kappa = 10 (D118), so w = 212 and the answer and the hint are the printed 3.39 kB and 5.31 MB.
    let fx = fixed(LANE_F);
    assert_eq!((fx.kappa, fx.w), (10, 212), "the recipe's kappa");
    let (rho, lanes) = (pin(LANE_F, "rho") as u32, pin(LANE_F, "lanes") as u32);
    let r = cost(
        &fx,
        ConstructionKind::Linear,
        "frodo",
        linear(rho, lanes, fx.w, pin(LANE_F, "expansion"), 0),
        vec![lwe_plan(&fx, rho, lanes, fx.w)],
    );
    let p = Printed {
        qa: (1, 1),
        e: 1.010,
        work_m: 214.1,
        query_kb: (1_010.0, 0),
        answer_kb: (3.39, 2),
        hint_mb: (5.31, 2),
    };
    assert_row("LanePIR-F", &r, u64::from(fx.w), &p);
}

//! `linear_answer_conformance!`: the laws of `LinearAnswerPir` (04 section 7.3, 08 section 3). The reference
//! product `x . DB mod 2^kappa` is the testkit's own naive loop.
use super::*;
use crate::data::{const_cells, naive_product};
use crate::{kp_ensure, kp_try};
use keyword_pir_core::rand_core::SeedableRng;

/// `(rho, lanes, width)` of the matrices: `rho x omega` in `{1x1, 1x7, 7x1, 64x64, 100x33}`.
const SHAPES: [(u32, u32, u32); 5] = [(1, 1, 1), (1, 7, 1), (7, 1, 1), (64, 8, 8), (100, 3, 11)];

struct Inst<P: IndexPir> {
    pp: P::Public,
    cp: P::ClientPriv,
    db: P::ServerDb,
    matrix: CellMatrix,
}

fn matrix_of(
    space: PlainSpace,
    (rows, lanes, width): (u32, u32, u32),
    kind: u32,
    rng: &mut ChaCha20Rng,
) -> Result<CellMatrix> {
    let n = u64::from(rows) * u64::from(lanes);
    let cells = match kind {
        0 => random_cells(space, width, n, rng)?,
        1 => const_cells(space, width, n, 0)?,
        2 => const_cells(space, width, n, space.mask())?,
        _ => {
            let mut c = const_cells(space, width, n, 0)?;
            for i in 0..n {
                if let Some(cell) = c.cell_mut(i) {
                    cell.fill(if i % 2 == 0 { space.mask() } else { 0 });
                }
            }
            c
        }
    };
    cells.into_matrix(lanes)
}

fn build<P: LinearAnswerPir>(
    p: &P,
    k: &Knobs,
    prop: &'static str,
    case: u32,
    shape: (u32, u32, u32),
    kind: u32,
    rng: &mut ChaCha20Rng,
) -> core::result::Result<Inst<P>, Failure> {
    let matrix = kp_try!(
        k,
        prop,
        FailureKind::MatVec,
        case,
        matrix_of(p.plain_space(), shape, kind, rng)
    );
    let mut ctx = BuildCtx::new(Seed::from_u64(k.seed_u64(prop, case)));
    let s = kp_try!(
        k,
        prop,
        FailureKind::MatVec,
        case,
        p.setup_matrix(matrix.clone(), &mut ctx, rng)
    );
    Ok(Inst {
        pp: s.public,
        cp: s.client,
        db: s.server,
        matrix,
    })
}

fn apply<P: LinearAnswerPir>(
    p: &P,
    inst: &mut Inst<P>,
    x: &QueryVector,
    rng: &mut ChaCha20Rng,
) -> Result<Vec<u16>> {
    let (q, st) = p.query_vector(&inst.pp, &mut inst.cp, x, rng)?;
    let a = p.answer(&inst.pp, &inst.db, &q)?;
    p.recover_vector(&inst.pp, &mut inst.cp, st, &a)
}

fn vectors(
    space: PlainSpace,
    rows: u32,
    rng: &mut ChaCha20Rng,
    max_support: u32,
) -> Vec<QueryVector> {
    let mut v = vec![QueryVector::Unit(0), QueryVector::Unit(rows - 1)];
    let p = u64::from(space.modulus());
    let pick = |rng: &mut ChaCha20Rng, support: u32| -> Vec<u32> {
        let mut rs: Vec<u32> = (0..support.min(rows))
            .map(|_| u32::try_from(below(rng, u64::from(rows))).unwrap_or(0))
            .collect();
        rs.sort_unstable();
        rs.dedup();
        rs
    };
    for support in [1, 3, max_support] {
        let rs = pick(rng, support);
        v.push(QueryVector::Sparse(rs.iter().map(|&r| (r, 1)).collect()));
        v.push(QueryVector::Sparse(
            rs.iter()
                .map(|&r| (r, u16::try_from(1 + below(rng, p - 1)).unwrap_or(1)))
                .collect(),
        ));
    }
    v.push(QueryVector::Dense(
        (0..rows)
            .map(|_| u16::try_from(below(rng, p)).unwrap_or(0))
            .collect(),
    ));
    v
}

/// LIN-N1: for `Unit`, `Sparse` (coefficients in `{0, 1}` and full range) and `Dense` vectors on every shape,
/// `recover_vector` equals `x . DB mod 2^kappa` on **all** columns, for random, zero, max and alternating
/// matrices.
pub fn matvec<P: LinearAnswerPir>(p: &P, k: &Knobs) -> Check {
    const PROP: &str = "matvec";
    let space = p.plain_space();
    let mut case = 0;
    for shape in SHAPES {
        for kind in 0..4 {
            let mut rng = k.rng(PROP, case);
            let mut inst = build(p, k, PROP, case, shape, kind, &mut rng)?;
            for x in vectors(space, shape.0, &mut rng, 8) {
                let got = kp_try!(
                    k,
                    PROP,
                    FailureKind::MatVec,
                    case,
                    apply(p, &mut inst, &x, &mut rng)
                );
                let want = naive_product(&x, &inst.matrix);
                kp_ensure!(
                    k,
                    PROP,
                    FailureKind::MatVec,
                    case,
                    got == want,
                    "shape {shape:?} kind {kind}: x.DB differs from the reference ({} vs {} columns)",
                    got.len(),
                    want.len()
                );
            }
            case += 1;
        }
    }
    PASS
}

/// LIN-N2, D18: `setup(db)` equals `setup_matrix(arrange(db))`: same `Public` bytes and same answers.
pub fn setup_law<P: LinearAnswerPir>(p: &P, k: &Knobs) -> Check {
    const PROP: &str = "setup_law";
    let space = p.plain_space();
    let mut rng = k.rng(PROP, 0);
    for (case, n) in [1u64, 7, 64, 100].into_iter().enumerate() {
        let case = u32::try_from(case).unwrap_or(0);
        let src = kp_try!(
            k,
            PROP,
            FailureKind::SetupLaw,
            case,
            random_cells(space, 2, n, &mut rng)
        );
        let plan = kp_try!(
            k,
            PROP,
            FailureKind::SetupLaw,
            case,
            p.plan(&DbShape {
                cells: n,
                width: 2,
                space
            })
        );
        let matrix = kp_try!(
            k,
            PROP,
            FailureKind::SetupLaw,
            case,
            src.clone().into_matrix(plan.arrangement.lanes)
        );
        let seed = k.seed_u64(PROP, case);
        let mut ra = ChaCha20Rng::seed_from_u64(3);
        let mut rb = ChaCha20Rng::seed_from_u64(3);
        let a = kp_try!(
            k,
            PROP,
            FailureKind::SetupLaw,
            case,
            p.setup(src, &mut BuildCtx::new(Seed::from_u64(seed)), &mut ra)
        );
        let b = kp_try!(
            k,
            PROP,
            FailureKind::SetupLaw,
            case,
            p.setup_matrix(matrix, &mut BuildCtx::new(Seed::from_u64(seed)), &mut rb)
        );
        kp_ensure!(
            k,
            PROP,
            FailureKind::SetupLaw,
            case,
            !bytes_differ(&a.public, &b.public),
            "N={n}: Public differs"
        );
        let rows = plan.arrangement.rows;
        let (mut ca, mut cb) = (a.client, b.client);
        for r in [0, rows / 2, rows - 1] {
            let x = QueryVector::Unit(r);
            let (mut r1, mut r2) = (ChaCha20Rng::seed_from_u64(9), ChaCha20Rng::seed_from_u64(9));
            let (qa, sa) = kp_try!(
                k,
                PROP,
                FailureKind::SetupLaw,
                case,
                p.query_vector(&a.public, &mut ca, &x, &mut r1)
            );
            let (qb, sb) = kp_try!(
                k,
                PROP,
                FailureKind::SetupLaw,
                case,
                p.query_vector(&b.public, &mut cb, &x, &mut r2)
            );
            let aa = kp_try!(
                k,
                PROP,
                FailureKind::SetupLaw,
                case,
                p.answer(&a.public, &a.server, &qa)
            );
            let ab = kp_try!(
                k,
                PROP,
                FailureKind::SetupLaw,
                case,
                p.answer(&b.public, &b.server, &qb)
            );
            let ya = kp_try!(
                k,
                PROP,
                FailureKind::SetupLaw,
                case,
                p.recover_vector(&a.public, &mut ca, sa, &aa)
            );
            let yb = kp_try!(
                k,
                PROP,
                FailureKind::SetupLaw,
                case,
                p.recover_vector(&b.public, &mut cb, sb, &ab)
            );
            kp_ensure!(
                k,
                PROP,
                FailureKind::SetupLaw,
                case,
                ya == yb,
                "N={n}: setup(db) and setup_matrix(arrange(db)) answer row {r} differently"
            );
        }
    }
    PASS
}

/// LIN-N3: `Unit(r)` recovers row `r`, and each lane slice equals `recover(query(r * L + mu))`.
pub fn unit_is_row<P: LinearAnswerPir>(p: &P, k: &Knobs) -> Check {
    const PROP: &str = "unit_is_row";
    let mut rng = k.rng(PROP, 0);
    for (case, shape) in [(7u32, 3u32, 2u32), (20, 1, 4), (5, 4, 1)]
        .into_iter()
        .enumerate()
    {
        let case = u32::try_from(case).unwrap_or(0);
        let mut inst = build(p, k, PROP, case, shape, 0, &mut rng)?;
        let w = shape.2 as usize;
        for r in 0..shape.0 {
            let y = kp_try!(
                k,
                PROP,
                FailureKind::UnitRow,
                case,
                apply(p, &mut inst, &QueryVector::Unit(r), &mut rng)
            );
            kp_ensure!(
                k,
                PROP,
                FailureKind::UnitRow,
                case,
                Some(y.as_slice()) == inst.matrix.row(r),
                "Unit({r}) did not recover row {r}"
            );
            for mu in 0..shape.1 {
                let idx = u64::from(r) * u64::from(shape.1) + u64::from(mu);
                let (q, st) = kp_try!(
                    k,
                    PROP,
                    FailureKind::UnitRow,
                    case,
                    p.query(&inst.pp, &mut inst.cp, idx, &mut rng)
                );
                let a = kp_try!(
                    k,
                    PROP,
                    FailureKind::UnitRow,
                    case,
                    p.answer(&inst.pp, &inst.db, &q)
                );
                let cell = kp_try!(
                    k,
                    PROP,
                    FailureKind::UnitRow,
                    case,
                    p.recover(&inst.pp, &mut inst.cp, st, &a)
                );
                kp_ensure!(
                    k,
                    PROP,
                    FailureKind::UnitRow,
                    case,
                    cell == y[mu as usize * w..(mu as usize + 1) * w],
                    "lane {mu} of row {r}: recover(query(r*L+mu)) differs from the slice of the unit answer"
                );
            }
        }
    }
    PASS
}

/// LIN-N4: a coefficient `>= 2^kappa`, a row `>= rho` and a dense vector of the wrong length are errors.
pub fn coefficient_range<P: LinearAnswerPir>(p: &P, k: &Knobs) -> Check {
    const PROP: &str = "coefficient_range";
    let space = p.plain_space();
    let mut rng = k.rng(PROP, 0);
    let mut inst = build(p, k, PROP, 0, (7, 1, 2), 0, &mut rng)?;
    let mut bad: Vec<(&str, QueryVector)> = vec![
        ("row past rho", QueryVector::Sparse(vec![(7, 1)])),
        ("unit row past rho", QueryVector::Unit(7)),
        ("short dense", QueryVector::Dense(vec![1; 6])),
        ("long dense", QueryVector::Dense(vec![1; 8])),
    ];
    if let Ok(over) = u16::try_from(space.modulus()) {
        bad.push((
            "sparse coefficient >= p",
            QueryVector::Sparse(vec![(2, over)]),
        ));
        let mut d = vec![0u16; 7];
        d[3] = over;
        bad.push(("dense coefficient >= p", QueryVector::Dense(d)));
    }
    for (what, x) in bad {
        match no_panic(|| apply(p, &mut inst, &x, &mut rng)) {
            None => {
                return Err(k.fail(
                    FailureKind::CoeffRange,
                    PROP,
                    0,
                    format!("{what}: panicked"),
                ));
            }
            Some(Ok(_)) => {
                return Err(k.fail(
                    FailureKind::CoeffRange,
                    PROP,
                    0,
                    format!("{what}: accepted"),
                ));
            }
            Some(Err(_)) => {}
        }
    }
    PASS
}

/// LIN-N4, D19: unsorted, duplicate and zero sparse entries are rejected.
pub fn sparse_normal_form<P: LinearAnswerPir>(p: &P, k: &Knobs) -> Check {
    const PROP: &str = "sparse_normal_form";
    let mut rng = k.rng(PROP, 0);
    let mut inst = build(p, k, PROP, 0, (7, 1, 2), 0, &mut rng)?;
    for (what, x) in [
        ("unsorted", QueryVector::Sparse(vec![(3, 1), (1, 1)])),
        ("duplicate", QueryVector::Sparse(vec![(2, 1), (2, 1)])),
        ("zero entry", QueryVector::Sparse(vec![(2, 0)])),
    ] {
        match no_panic(|| apply(p, &mut inst, &x, &mut rng)) {
            None => {
                return Err(k.fail(
                    FailureKind::SparseNormalForm,
                    PROP,
                    0,
                    format!("{what}: panicked"),
                ));
            }
            Some(Ok(_)) => {
                return Err(k.fail(
                    FailureKind::SparseNormalForm,
                    PROP,
                    0,
                    format!("{what}: accepted"),
                ));
            }
            Some(Err(_)) => {}
        }
    }
    PASS
}

/// The wire length of a vector query does not depend on `|supp x|`.
pub fn query_len_support_independent<P: LinearAnswerPir>(p: &P, k: &Knobs) -> Check {
    const PROP: &str = "query_len_support_independent";
    let mut rng = k.rng(PROP, 0);
    let mut inst = build(p, k, PROP, 0, (64, 1, 2), 0, &mut rng)?;
    let mut lens = Vec::new();
    for x in [
        QueryVector::Unit(5),
        QueryVector::Sparse(vec![(1, 1), (9, 1), (20, 1), (21, 1), (50, 1)]),
        QueryVector::Dense(vec![1; 64]),
        QueryVector::Dense(vec![0; 64]),
    ] {
        let (q, _) = kp_try!(
            k,
            PROP,
            FailureKind::SupportLeak,
            0,
            p.query_vector(&inst.pp, &mut inst.cp, &x, &mut rng)
        );
        lens.push((q.payload_len(), q.encoded_len()));
    }
    kp_ensure!(
        k,
        PROP,
        FailureKind::SupportLeak,
        0,
        lens.windows(2).all(|w| w[0] == w[1]),
        "query length depends on the support: {lens:?}"
    );
    PASS
}

/// All-zero, all-max and alternating matrices answer correctly and `matrix_shape(pp)` matches the input.
pub fn edge_values<P: LinearAnswerPir>(p: &P, k: &Knobs) -> Check {
    const PROP: &str = "edge_values";
    let mut case = 0;
    for shape in [(7, 3, 2), (1, 1, 1), (16, 2, 3)] {
        for kind in 1..4 {
            let mut rng = k.rng(PROP, case);
            let mut inst = build(p, k, PROP, case, shape, kind, &mut rng)?;
            let got = kp_try!(
                k,
                PROP,
                FailureKind::EdgeValues,
                case,
                p.matrix_shape(&inst.pp)
            );
            kp_ensure!(
                k,
                PROP,
                FailureKind::EdgeValues,
                case,
                (got.rows, got.lanes, got.width) == shape,
                "matrix_shape {got:?} != input {shape:?}"
            );
            let x = QueryVector::Dense(vec![inst.matrix.space().mask(); shape.0 as usize]);
            let y = kp_try!(
                k,
                PROP,
                FailureKind::EdgeValues,
                case,
                apply(p, &mut inst, &x, &mut rng)
            );
            kp_ensure!(
                k,
                PROP,
                FailureKind::EdgeValues,
                case,
                y == naive_product(&x, &inst.matrix),
                "all-max x on kind {kind} differs"
            );
            case += 1;
        }
    }
    PASS
}

/// LIN-N5: `matrix_shape(pp)` equals the plan's arrangement; `log2_correctness_vector` (all `omega` columns) is
/// a probability at least as large as the cell bound; `linear_available()` agrees with the capability flag.
pub fn bound_all_columns<P: LinearAnswerPir>(p: &P, k: &Knobs) -> Check {
    const PROP: &str = "bound_all_columns";
    let mut rng = k.rng(PROP, 0);
    let inst = build(p, k, PROP, 0, (16, 4, 2), 0, &mut rng)?;
    let shape = kp_try!(
        k,
        PROP,
        FailureKind::ColumnBound,
        0,
        p.matrix_shape(&inst.pp)
    );
    let plan = kp_try!(k, PROP, FailureKind::ColumnBound, 0, p.plan_for(&inst.pp));
    kp_ensure!(
        k,
        PROP,
        FailureKind::ColumnBound,
        0,
        shape == plan.arrangement,
        "matrix_shape != plan arrangement"
    );
    let lin = kp_try!(
        k,
        PROP,
        FailureKind::ColumnBound,
        0,
        p.log2_correctness_vector(&inst.pp)
    );
    let cell = kp_try!(
        k,
        PROP,
        FailureKind::ColumnBound,
        0,
        p.log2_correctness(&inst.pp)
    );
    kp_ensure!(
        k,
        PROP,
        FailureKind::ColumnBound,
        0,
        lin.log2() >= cell.log2() - 1e-9,
        "delta_lin {} is below the cell bound {}",
        lin.log2(),
        cell.log2()
    );
    kp_ensure!(
        k,
        PROP,
        FailureKind::ColumnBound,
        0,
        lin.log2() <= 0.0 && cell.log2() <= 0.0,
        "a bound is not a probability: delta_lin {}, cell {}",
        lin.log2(),
        cell.log2()
    );
    let ok = p.linear_available().is_ok();
    let flag = p.info().caps.contains(Caps::LINEAR_ANSWER);
    kp_ensure!(
        k,
        PROP,
        FailureKind::Available,
        0,
        ok == flag,
        "linear_available() is {ok} but Caps::LINEAR_ANSWER is {flag}"
    );
    PASS
}

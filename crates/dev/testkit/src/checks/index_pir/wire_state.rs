//! The wire format, the single-use state and the stateful budget.

use super::*;
use crate::{kp_ensure, kp_try};

/// PIR-I2 and D51: wire identities for `Public`, `Query` and `Answer`, and payload sizes equal to the plan.
pub fn wire<P: IndexPir>(p: &P, k: &Knobs) -> Check {
    const PROP: &str = "wire";
    let space = p.plain_space();
    for (case, n) in [1u64, 7, 64].into_iter().enumerate() {
        let case = u32::try_from(case).unwrap_or(0);
        if !k.case_on(case) {
            continue;
        }
        let mut rng = k.rng(PROP, case);
        let src = kp_try!(
            k,
            PROP,
            FailureKind::Wire,
            case,
            random_cells(space, W, n, &mut rng)
        );
        let mut inst = kp_try!(
            k,
            PROP,
            FailureKind::Wire,
            case,
            setup_inst(p, src, k.seed_u64(PROP, case), 1, &mut rng)
        );
        let plan = kp_try!(k, PROP, FailureKind::Wire, case, p.plan_for(&inst.pp));
        let (q, st) = kp_try!(
            k,
            PROP,
            FailureKind::Wire,
            case,
            p.query(&inst.pp, &mut inst.cp, 0, &mut rng)
        );
        let a = kp_try!(
            k,
            PROP,
            FailureKind::Wire,
            case,
            p.answer(&inst.pp, &inst.db, &q)
        );
        for (what, r) in [
            ("Public", wire_laws(&inst.pp)),
            ("Query", wire_laws(&q)),
            ("Answer", wire_laws(&a)),
        ] {
            if let Err(e) = r {
                return Err(k.fail(FailureKind::Wire, PROP, case, format!("{what}: {e}")));
            }
        }
        for (what, got, want) in [
            ("public", inst.pp.payload_len() as u64, plan.sizes.public),
            ("query", q.payload_len() as u64, plan.sizes.query),
            ("answer", a.payload_len() as u64, plan.sizes.answer),
        ] {
            kp_ensure!(
                k,
                PROP,
                FailureKind::Wire,
                case,
                got == want,
                "payload_len of {what} is {got} but the plan says {want} (N={n})"
            );
        }
        // The state was only needed to finish the query.
        let _ = p.recover(&inst.pp, &mut inst.cp, st, &a);
    }
    PASS
}

/// PIR-I5: two outstanding queries recover correctly in either order (the move of `QueryState` is the
/// compile-fail case CF9).
pub fn state_single_use<P: IndexPir>(p: &P, k: &Knobs) -> Check {
    const PROP: &str = "state_single_use";
    let space = p.plain_space();
    let mut rng = k.rng(PROP, 0);
    let src = kp_try!(
        k,
        PROP,
        FailureKind::Roundtrip,
        0,
        random_cells(space, W, 9, &mut rng)
    );
    let mut inst = kp_try!(
        k,
        PROP,
        FailureKind::Roundtrip,
        0,
        setup_inst(p, src, k.seed_u64(PROP, 0), 1, &mut rng)
    );
    let (qa, sa) = kp_try!(
        k,
        PROP,
        FailureKind::Roundtrip,
        0,
        p.query(&inst.pp, &mut inst.cp, 2, &mut rng)
    );
    let (qb, sb) = kp_try!(
        k,
        PROP,
        FailureKind::Roundtrip,
        0,
        p.query(&inst.pp, &mut inst.cp, 5, &mut rng)
    );
    let ab = kp_try!(
        k,
        PROP,
        FailureKind::Roundtrip,
        0,
        p.answer(&inst.pp, &inst.db, &qb)
    );
    let aa = kp_try!(
        k,
        PROP,
        FailureKind::Roundtrip,
        0,
        p.answer(&inst.pp, &inst.db, &qa)
    );
    let rb = kp_try!(
        k,
        PROP,
        FailureKind::Roundtrip,
        0,
        p.recover(&inst.pp, &mut inst.cp, sb, &ab)
    );
    let ra = kp_try!(
        k,
        PROP,
        FailureKind::Roundtrip,
        0,
        p.recover(&inst.pp, &mut inst.cp, sa, &aa)
    );
    kp_ensure!(
        k,
        PROP,
        FailureKind::Roundtrip,
        0,
        Some(ra.as_slice()) == inst.src.cell(2) && Some(rb.as_slice()) == inst.src.cell(5),
        "outstanding queries recovered out of order gave wrong cells"
    );
    PASS
}

/// Exhausting a client budget gives `Error::Exhausted`, never a wrong cell. Needs `stateful = N` in the knobs
/// and a PIR built with that budget.
pub fn stateful_budget<P: IndexPir>(p: &P, k: &Knobs) -> Check {
    const PROP: &str = "stateful_budget";
    let Some(budget) = k.stateful else {
        k.note_skip(
            PROP,
            "no `stateful = N` option: the PIR has no query budget",
        );
        return PASS;
    };
    let space = p.plain_space();
    let mut rng = k.rng(PROP, 0);
    let src = kp_try!(
        k,
        PROP,
        FailureKind::BudgetWrongCell,
        0,
        random_cells(space, W, 7, &mut rng)
    );
    let mut inst = kp_try!(
        k,
        PROP,
        FailureKind::BudgetWrongCell,
        0,
        setup_inst(p, src, k.seed_u64(PROP, 0), 1, &mut rng)
    );
    for round in 0..budget + 3 {
        let i = round % 7;
        let step = (|| -> Result<Vec<u16>> {
            let (q, st) = p.query(&inst.pp, &mut inst.cp, i, &mut rng)?;
            let a = p.answer(&inst.pp, &inst.db, &q)?;
            p.recover(&inst.pp, &mut inst.cp, st, &a)
        })();
        let case = u32::try_from(round).unwrap_or(u32::MAX);
        match step {
            Ok(cell) => {
                kp_ensure!(
                    k,
                    PROP,
                    FailureKind::BudgetWrongCell,
                    case,
                    Some(cell.as_slice()) == inst.src.cell(i),
                    "query {round} (budget {budget}) returned a wrong cell"
                );
                kp_ensure!(
                    k,
                    PROP,
                    FailureKind::BudgetWrongCell,
                    case,
                    round < budget,
                    "query {round} succeeded after the budget of {budget} was used up"
                );
            }
            Err(e) => {
                kp_ensure!(
                    k,
                    PROP,
                    FailureKind::BudgetWrongCell,
                    case,
                    e.kind() == ErrorKind::Exhausted && round >= budget,
                    "query {round} of budget {budget} failed with {e} instead of Exhausted at the end"
                );
                return PASS;
            }
        }
    }
    Err(k.fail(
        FailureKind::BudgetWrongCell,
        PROP,
        0,
        format!("the budget of {budget} queries was never exhausted"),
    ))
}

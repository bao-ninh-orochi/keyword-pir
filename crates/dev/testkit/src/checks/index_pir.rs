//! `index_pir_conformance!`: the laws of `IndexPir` (04 section 7.1, 08 section 3).
use super::*;
use crate::data::{const_cells, hex};
use crate::{kp_ensure, kp_try};
use keyword_pir_core::rand_core::SeedableRng;

fn dbs_of<R: CryptoRng + ?Sized>(space: PlainSpace, n: u64, rng: &mut R) -> Result<Vec<CellArray>> {
    Ok(vec![
        random_cells(space, W, n, rng)?,
        const_cells(space, W, n, 0)?,
        const_cells(space, W, n, space.mask())?,
    ])
}

/// PIR-I1: `recover(answer(query(i))) == DB[i]` for sampled indices, row boundaries included, on random,
/// all-zero and all-max databases of every size of the profile.
pub fn roundtrip<P: IndexPir>(p: &P, k: &Knobs) -> Check {
    const PROP: &str = "roundtrip";
    let space = p.plain_space();
    let mut case = 0;
    for n in k.pir_sizes() {
        let mut rng = k.rng(PROP, case);
        let dbs = kp_try!(
            k,
            PROP,
            FailureKind::Roundtrip,
            case,
            dbs_of(space, n, &mut rng)
        );
        for src in dbs {
            let mut inst = kp_try!(
                k,
                PROP,
                FailureKind::Roundtrip,
                case,
                setup_inst(p, src, k.seed_u64(PROP, case), 1, &mut rng)
            );
            let lanes = kp_try!(k, PROP, FailureKind::Roundtrip, case, p.plan_for(&inst.pp))
                .arrangement
                .lanes;
            for i in sample_indices(k, n, lanes, &mut rng) {
                let (q, st) = kp_try!(
                    k,
                    PROP,
                    FailureKind::Roundtrip,
                    case,
                    p.query(&inst.pp, &mut inst.cp, i, &mut rng)
                );
                let a = kp_try!(
                    k,
                    PROP,
                    FailureKind::Roundtrip,
                    case,
                    p.answer(&inst.pp, &inst.db, &q)
                );
                let got = kp_try!(
                    k,
                    PROP,
                    FailureKind::Roundtrip,
                    case,
                    p.recover(&inst.pp, &mut inst.cp, st, &a)
                );
                kp_ensure!(
                    k,
                    PROP,
                    FailureKind::Roundtrip,
                    case,
                    Some(got.as_slice()) == inst.src.cell(i),
                    "N={n} index {i}: got {got:?}, want {:?}",
                    inst.src.cell(i)
                );
            }
            case += 1;
        }
    }
    PASS
}

/// PIR-I6: an index at or past the arrangement, `N = 0` and another plaintext space are errors, never panics.
pub fn edge_errors<P: IndexPir>(p: &P, k: &Knobs) -> Check {
    const PROP: &str = "edge_errors";
    let space = p.plain_space();
    let mut rng = k.rng(PROP, 0);
    let src = kp_try!(
        k,
        PROP,
        FailureKind::EdgeError,
        0,
        random_cells(space, W, 7, &mut rng)
    );
    let mut inst = kp_try!(
        k,
        PROP,
        FailureKind::EdgeError,
        0,
        setup_inst(p, src, k.seed_u64(PROP, 0), 1, &mut rng)
    );
    let cells = kp_try!(k, PROP, FailureKind::EdgeError, 0, p.plan_for(&inst.pp))
        .arrangement
        .cells();
    for (case, bad) in [cells, cells + 1, u64::MAX].into_iter().enumerate() {
        let case = u32::try_from(case + 1).unwrap_or(0);
        match no_panic(|| p.query(&inst.pp, &mut inst.cp, bad, &mut rng).map(|_| ())) {
            None => {
                return Err(k.fail(
                    FailureKind::EdgeError,
                    PROP,
                    case,
                    format!("query({bad}) panicked"),
                ));
            }
            Some(Ok(())) => {
                return Err(k.fail(
                    FailureKind::EdgeError,
                    PROP,
                    case,
                    format!("query({bad}) was accepted"),
                ));
            }
            Some(Err(_)) => {}
        }
    }
    // N = 0 and a foreign plaintext space.
    let empty = kp_try!(
        k,
        PROP,
        FailureKind::EdgeError,
        4,
        CellArray::zeros(space, W, 0)
    );
    match no_panic(|| setup_inst(p, empty, 1, 1, &mut rng).map(|_| ())) {
        None => return Err(k.fail(FailureKind::EdgeError, PROP, 4, "setup of N = 0 panicked")),
        Some(Ok(())) => {
            return Err(k.fail(FailureKind::EdgeError, PROP, 4, "setup of N = 0 succeeded"));
        }
        Some(Err(_)) => {}
    }
    let other = kp_try!(
        k,
        PROP,
        FailureKind::EdgeError,
        5,
        PlainSpace::pow2(if space.kappa() == 1 { 2 } else { 1 })
    );
    let foreign = kp_try!(
        k,
        PROP,
        FailureKind::EdgeError,
        5,
        random_cells(other, W, 4, &mut rng)
    );
    match no_panic(|| setup_inst(p, foreign, 1, 1, &mut rng).map(|_| ())) {
        None => {
            return Err(k.fail(
                FailureKind::EdgeError,
                PROP,
                5,
                "setup in another space panicked",
            ));
        }
        Some(Ok(())) => {
            return Err(k.fail(
                FailureKind::EdgeError,
                PROP,
                5,
                "setup in another space succeeded",
            ));
        }
        Some(Err(_)) => {}
    }
    // Malformed server input: garbage that parses as a query must not panic `answer`.
    for junk in [
        vec![0u8; 12],
        vec![0xFF; 40],
        vec![1, 0, 0, 0, 0, 0, 0, 0, 9, 9, 9, 9],
    ] {
        if let Ok(q) = P::Query::from_bytes(&junk) {
            if no_panic(|| p.answer(&inst.pp, &inst.db, &q).map(|_| ())).is_none() {
                return Err(k.fail(
                    FailureKind::EdgeError,
                    PROP,
                    6,
                    "answer on a malformed query panicked",
                ));
            }
        }
    }
    PASS
}

/// PIR-I3 and RULE-S1: setup is a pure function of `(config, db, seed)` for every `threads` and any client
/// randomness; another seed gives another `Public` (unless the PIR is seedless).
pub fn setup_is_pure<P: IndexPir>(p: &P, k: &Knobs) -> Check {
    const PROP: &str = "setup_is_pure";
    let space = p.plain_space();
    for (case, n) in [7u64, 64].into_iter().enumerate() {
        let case = u32::try_from(case).unwrap_or(0);
        let mut rng = k.rng(PROP, case);
        let src = kp_try!(
            k,
            PROP,
            FailureKind::SetupImpure,
            case,
            random_cells(space, W, n, &mut rng)
        );
        let seed = k.seed_u64(PROP, case);
        let mut r1 = ChaCha20Rng::seed_from_u64(1);
        let mut r2 = ChaCha20Rng::seed_from_u64(2);
        let mut a = kp_try!(
            k,
            PROP,
            FailureKind::SetupImpure,
            case,
            setup_inst(p, src.clone(), seed, 1, &mut r1)
        );
        let b = kp_try!(
            k,
            PROP,
            FailureKind::SetupImpure,
            case,
            setup_inst(p, src.clone(), seed, 4, &mut r2)
        );
        kp_ensure!(
            k,
            PROP,
            FailureKind::SetupImpure,
            case,
            !bytes_differ(&a.pp, &b.pp),
            "Public differs for the same (config, db, seed): {} vs {}",
            hex(&a.pp.to_bytes()[..a.pp.to_bytes().len().min(24)]),
            hex(&b.pp.to_bytes()[..b.pp.to_bytes().len().min(24)])
        );
        let cells = kp_try!(k, PROP, FailureKind::SetupImpure, case, p.plan_for(&a.pp))
            .arrangement
            .cells();
        for i in [0, n / 2, n - 1] {
            let i = i.min(cells - 1);
            let mut qr = ChaCha20Rng::seed_from_u64(77);
            let (q, _) = kp_try!(
                k,
                PROP,
                FailureKind::SetupImpure,
                case,
                p.query(&a.pp, &mut a.cp, i, &mut qr)
            );
            let ans_a = kp_try!(
                k,
                PROP,
                FailureKind::SetupImpure,
                case,
                p.answer(&a.pp, &a.db, &q)
            );
            let ans_b = kp_try!(
                k,
                PROP,
                FailureKind::SetupImpure,
                case,
                p.answer(&b.pp, &b.db, &q)
            );
            kp_ensure!(
                k,
                PROP,
                FailureKind::SetupImpure,
                case,
                !bytes_differ(&ans_a, &ans_b),
                "answers differ for the same (config, db, seed) at index {i}"
            );
        }
        if !k.seedless {
            let c = kp_try!(
                k,
                PROP,
                FailureKind::SetupImpure,
                case,
                setup_inst(p, src, seed.wrapping_add(1), 1, &mut r1)
            );
            kp_ensure!(
                k,
                PROP,
                FailureKind::SetupImpure,
                case,
                bytes_differ(&a.pp, &c.pp),
                "another seed gave the same Public (use `seedless` for a PIR without seed-dependent public data)"
            );
        }
    }
    PASS
}

/// RULE-S2: with the same setup, the query is a function of the client `rng` alone, and different randomness
/// gives different query bytes.
pub fn client_secrets_from_rng_only<P: IndexPir>(p: &P, k: &Knobs) -> Check {
    const PROP: &str = "client_secrets_from_rng_only";
    let space = p.plain_space();
    let mut rng = k.rng(PROP, 0);
    let src = kp_try!(
        k,
        PROP,
        FailureKind::SecretFromSeed,
        0,
        random_cells(space, W, 7, &mut rng)
    );
    let seed = k.seed_u64(PROP, 0);
    let mut a = kp_try!(
        k,
        PROP,
        FailureKind::SecretFromSeed,
        0,
        setup_inst(p, src.clone(), seed, 1, &mut rng)
    );
    let mut b = kp_try!(
        k,
        PROP,
        FailureKind::SecretFromSeed,
        0,
        setup_inst(p, src, seed, 1, &mut rng)
    );
    kp_ensure!(
        k,
        PROP,
        FailureKind::SecretFromSeed,
        0,
        !bytes_differ(&a.pp, &b.pp),
        "Public differs between two setups with one seed"
    );
    if k.secret_free {
        return PASS;
    }
    let (mut r1, mut r2) = (
        ChaCha20Rng::seed_from_u64(11),
        ChaCha20Rng::seed_from_u64(12),
    );
    let (q1, _) = kp_try!(
        k,
        PROP,
        FailureKind::SecretFromSeed,
        1,
        p.query(&a.pp, &mut a.cp, 3, &mut r1)
    );
    let (q2, _) = kp_try!(
        k,
        PROP,
        FailureKind::SecretFromSeed,
        1,
        p.query(&a.pp, &mut a.cp, 3, &mut r2)
    );
    kp_ensure!(
        k,
        PROP,
        FailureKind::SecretFromSeed,
        1,
        bytes_differ(&q1, &q2),
        "two client rngs gave identical query bytes: the query is not drawn from the rng"
    );
    let mut r1b = ChaCha20Rng::seed_from_u64(11);
    let (q3, _) = kp_try!(
        k,
        PROP,
        FailureKind::SecretFromSeed,
        2,
        p.query(&b.pp, &mut b.cp, 3, &mut r1b)
    );
    kp_ensure!(
        k,
        PROP,
        FailureKind::SecretFromSeed,
        2,
        !bytes_differ(&q1, &q3),
        "the same rng gave different query bytes"
    );
    PASS
}

/// PIR-I2 and D51: wire identities for `Public`, `Query` and `Answer`, and payload sizes equal to the plan.
pub fn wire<P: IndexPir>(p: &P, k: &Knobs) -> Check {
    const PROP: &str = "wire";
    let space = p.plain_space();
    let mut rng = k.rng(PROP, 0);
    for (case, n) in [1u64, 7, 64].into_iter().enumerate() {
        let case = u32::try_from(case).unwrap_or(0);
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

/// PIR-I3: `answer` is a function of `(pp, db, query)`.
pub fn server_pure<P: IndexPir>(p: &P, k: &Knobs) -> Check {
    const PROP: &str = "server_pure";
    let space = p.plain_space();
    let mut rng = k.rng(PROP, 0);
    let src = kp_try!(
        k,
        PROP,
        FailureKind::ServerImpure,
        0,
        random_cells(space, W, 9, &mut rng)
    );
    let mut inst = kp_try!(
        k,
        PROP,
        FailureKind::ServerImpure,
        0,
        setup_inst(p, src, k.seed_u64(PROP, 0), 1, &mut rng)
    );
    let (q, _) = kp_try!(
        k,
        PROP,
        FailureKind::ServerImpure,
        0,
        p.query(&inst.pp, &mut inst.cp, 4, &mut rng)
    );
    let a1 = kp_try!(
        k,
        PROP,
        FailureKind::ServerImpure,
        0,
        p.answer(&inst.pp, &inst.db, &q)
    );
    let a2 = kp_try!(
        k,
        PROP,
        FailureKind::ServerImpure,
        0,
        p.answer(&inst.pp, &inst.db, &q)
    );
    kp_ensure!(
        k,
        PROP,
        FailureKind::ServerImpure,
        0,
        !bytes_differ(&a1, &a2),
        "two answers to one query differ"
    );
    PASS
}

/// PIR-I7: `|Query(i)|` is the same for every index.
pub fn query_shape_independent<P: IndexPir>(p: &P, k: &Knobs) -> Check {
    const PROP: &str = "query_shape_independent";
    let space = p.plain_space();
    let mut rng = k.rng(PROP, 0);
    let src = kp_try!(
        k,
        PROP,
        FailureKind::QueryShape,
        0,
        random_cells(space, W, 64, &mut rng)
    );
    let mut inst = kp_try!(
        k,
        PROP,
        FailureKind::QueryShape,
        0,
        setup_inst(p, src, k.seed_u64(PROP, 0), 1, &mut rng)
    );
    let mut lens = Vec::new();
    for i in sample_indices(k, 64, 1, &mut rng) {
        let (q, _) = kp_try!(
            k,
            PROP,
            FailureKind::QueryShape,
            0,
            p.query(&inst.pp, &mut inst.cp, i, &mut rng)
        );
        lens.push((q.payload_len(), q.encoded_len()));
    }
    kp_ensure!(
        k,
        PROP,
        FailureKind::QueryShape,
        0,
        lens.windows(2).all(|w| w[0] == w[1]),
        "query lengths depend on the index: {lens:?}"
    );
    PASS
}

/// Exhausting a client budget gives `Error::Exhausted`, never a wrong cell. Needs `stateful = N` in the knobs
/// and a PIR built with that budget.
pub fn stateful_budget<P: IndexPir>(p: &P, k: &Knobs) -> Check {
    const PROP: &str = "stateful_budget";
    let Some(budget) = k.stateful else {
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

/// PIR-I6, PIR-I9: `info`, `plan`, `plan_for`, `sizes`, `log2_correctness` and `client_init` return a `Result`
/// and never panic, on odd shapes and on malformed `Public` values.
pub fn metadata_total<P: IndexPir>(p: &P, k: &Knobs) -> Check {
    const PROP: &str = "metadata_total";
    let space = p.plain_space();
    if no_panic(|| p.info()).is_none() {
        return Err(k.fail(FailureKind::MetadataPanic, PROP, 0, "info() panicked"));
    }
    for (case, (cells, width)) in [
        (0u64, W),
        (1, 0),
        (u64::MAX, W),
        (1 << 40, u32::MAX),
        (7, W),
    ]
    .into_iter()
    .enumerate()
    {
        let case = u32::try_from(case).unwrap_or(0);
        let shape = DbShape {
            cells,
            width,
            space,
        };
        if no_panic(|| p.plan(&shape).map(|_| ())).is_none() {
            return Err(k.fail(
                FailureKind::MetadataPanic,
                PROP,
                case,
                format!("plan({cells} cells, width {width}) panicked"),
            ));
        }
    }
    let mut rng = k.rng(PROP, 0);
    let src = kp_try!(
        k,
        PROP,
        FailureKind::MetadataPanic,
        0,
        random_cells(space, W, 7, &mut rng)
    );
    let inst = kp_try!(
        k,
        PROP,
        FailureKind::MetadataPanic,
        0,
        setup_inst(p, src, k.seed_u64(PROP, 0), 1, &mut rng)
    );
    for (case, pp) in mutants(&inst.pp, 64, &mut rng).into_iter().enumerate() {
        let ok = no_panic(|| {
            let _ = p.plan_for(&pp);
            let _ = p.sizes(&pp);
            let _ = p.log2_correctness(&pp);
            let _ = p.client_init(&pp);
        });
        kp_ensure!(
            k,
            PROP,
            FailureKind::MetadataPanic,
            u32::try_from(case + 10).unwrap_or(0),
            ok.is_some(),
            "a metadata call panicked on a malformed Public (mutant {case})"
        );
    }
    PASS
}

/// PIR-I4 and PIR-I9: `plan(shape_of(db)) == plan_for(pp)` and the arrangement covers `N`.
pub fn plan_matches_pp<P: IndexPir>(p: &P, k: &Knobs) -> Check {
    const PROP: &str = "plan_matches_pp";
    let space = p.plain_space();
    for (case, n) in k.pir_sizes().into_iter().enumerate() {
        let case = u32::try_from(case).unwrap_or(0);
        let mut rng = k.rng(PROP, case);
        let src = kp_try!(
            k,
            PROP,
            FailureKind::PlanMismatch,
            case,
            random_cells(space, W, n, &mut rng)
        );
        let inst = kp_try!(
            k,
            PROP,
            FailureKind::PlanMismatch,
            case,
            setup_inst(p, src, k.seed_u64(PROP, case), 1, &mut rng)
        );
        let want = kp_try!(
            k,
            PROP,
            FailureKind::PlanMismatch,
            case,
            p.plan(&DbShape {
                cells: n,
                width: W,
                space
            })
        );
        let got = kp_try!(
            k,
            PROP,
            FailureKind::PlanMismatch,
            case,
            p.plan_for(&inst.pp)
        );
        kp_ensure!(
            k,
            PROP,
            FailureKind::PlanMismatch,
            case,
            want == got,
            "plan(N={n}) != plan_for(pp): {want:?} vs {got:?}"
        );
        kp_ensure!(
            k,
            PROP,
            FailureKind::PlanMismatch,
            case,
            got.arrangement.cells() >= n,
            "arrangement of {} cells does not cover N={n}",
            got.arrangement.cells()
        );
    }
    PASS
}

/// PIR-I8: a client rebuilt from the serialised `Public` recovers (when `client_init` is supported).
pub fn client_init_ok<P: IndexPir>(p: &P, k: &Knobs) -> Check {
    const PROP: &str = "client_init_ok";
    let space = p.plain_space();
    let mut rng = k.rng(PROP, 0);
    let src = kp_try!(
        k,
        PROP,
        FailureKind::ClientInit,
        0,
        random_cells(space, W, 9, &mut rng)
    );
    let inst = kp_try!(
        k,
        PROP,
        FailureKind::ClientInit,
        0,
        setup_inst(p, src, k.seed_u64(PROP, 0), 1, &mut rng)
    );
    let pp2 = kp_try!(
        k,
        PROP,
        FailureKind::ClientInit,
        0,
        P::Public::from_bytes(&inst.pp.to_bytes())
    );
    let mut cp2 = match p.client_init(&pp2) {
        Ok(c) => c,
        Err(e) if e.kind() == ErrorKind::Unsupported => return PASS,
        Err(e) => {
            return Err(k.fail(
                FailureKind::ClientInit,
                PROP,
                0,
                format!("client_init: {e}"),
            ));
        }
    };
    for i in [0u64, 4, 8] {
        let (q, st) = kp_try!(
            k,
            PROP,
            FailureKind::ClientInit,
            0,
            p.query(&pp2, &mut cp2, i, &mut rng)
        );
        let a = kp_try!(
            k,
            PROP,
            FailureKind::ClientInit,
            0,
            p.answer(&inst.pp, &inst.db, &q)
        );
        let got = kp_try!(
            k,
            PROP,
            FailureKind::ClientInit,
            0,
            p.recover(&pp2, &mut cp2, st, &a)
        );
        kp_ensure!(
            k,
            PROP,
            FailureKind::ClientInit,
            0,
            Some(got.as_slice()) == inst.src.cell(i),
            "a client built by client_init recovered a wrong cell at {i}"
        );
    }
    PASS
}

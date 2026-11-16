//! Round trip and edge errors of `IndexPir`.

use super::*;
use crate::{kp_ensure, kp_try};

/// PIR-I1: `recover(answer(query(i))) == DB[i]` for sampled indices, row boundaries included, on random,
/// all-zero and all-max databases of every size of the profile. Case `3s + j` is database `j` of size `s`, and
/// everything it does comes from that case's seed, so `KWPIR_TESTKIT_SEED` with `KWPIR_TESTKIT_CASE` replays it.
pub fn roundtrip<P: IndexPir>(p: &P, k: &Knobs) -> Check {
    const PROP: &str = "roundtrip";
    let space = p.plain_space();
    let cases = k
        .pir_sizes()
        .into_iter()
        .flat_map(|n| (0..3u32).map(move |kind| (n, kind)));
    for (case, (n, kind)) in (0u32..).zip(cases) {
        if !k.case_on(case) {
            continue;
        }
        let mut rng = k.rng(PROP, case);
        let src = kp_try!(
            k,
            PROP,
            FailureKind::Roundtrip,
            case,
            db_of(space, kind, n, &mut rng)
        );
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
    }
    PASS
}

/// PIR-I6: an index at or past the arrangement, `N = 0`, another plaintext space and malformed queries (a query
/// of another instance, mutants of a valid one) are errors, never panics.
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
    // Malformed server input must not panic `answer` (an error is fine). Raw junk rarely parses as a query, so
    // the malformed queries are built from valid ones: a well-formed query of another instance (another number
    // of rows) and byte-level mutants of a valid query. `reached` counts the mutants that parsed and went to
    // `answer`: a check that never reaches `answer` proves nothing.
    let mut malformed: Vec<(String, P::Query)> = Vec::new();
    for n in [1u64, 64] {
        let foreign = kp_try!(
            k,
            PROP,
            FailureKind::EdgeError,
            7,
            random_cells(space, W, n, &mut rng)
        );
        let mut other = kp_try!(
            k,
            PROP,
            FailureKind::EdgeError,
            7,
            setup_inst(p, foreign, k.seed_u64(PROP, 7), 1, &mut rng)
        );
        let (q, _) = kp_try!(
            k,
            PROP,
            FailureKind::EdgeError,
            7,
            p.query(&other.pp, &mut other.cp, 0, &mut rng)
        );
        malformed.push((format!("a query of another instance (N = {n})"), q));
    }
    let (valid, _) = kp_try!(
        k,
        PROP,
        FailureKind::EdgeError,
        7,
        p.query(&inst.pp, &mut inst.cp, 0, &mut rng)
    );
    let mutated = mutants(&valid, 32, &mut rng);
    let reached = mutated.len();
    malformed.extend(
        mutated
            .into_iter()
            .enumerate()
            .map(|(i, q)| (format!("mutant {i} of a valid query"), q)),
    );
    kp_ensure!(
        k,
        PROP,
        FailureKind::EdgeError,
        7,
        reached > 0,
        "no mutant of a valid query parsed, so the malformed-query half never reached answer"
    );
    for (what, q) in &malformed {
        if no_panic(|| p.answer(&inst.pp, &inst.db, q).map(|_| ())).is_none() {
            return Err(k.fail(
                FailureKind::EdgeError,
                PROP,
                6,
                format!("answer on {what} panicked"),
            ));
        }
    }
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

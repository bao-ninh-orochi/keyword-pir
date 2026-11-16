//! `additive_conformance!`: the laws of `AdditivePir`.
#![allow(clippy::needless_range_loop)] // the loops index several parallel arrays by one position
use super::*;
use crate::data::add_cells;
use crate::{kp_ensure, kp_try};
use keyword_pir_core::rand_core::SeedableRng;

/// Optional hand-sum of two finished answers: the `rlwe_like` hook of the macro.
pub type HandSum<'a, P> = Option<
    &'a dyn Fn(&<P as IndexPir>::Answer, &<P as IndexPir>::Answer) -> <P as IndexPir>::Answer,
>;

const SIZES: [u64; 4] = [7, 12, 5, 9];

/// Build `d` independent instances (own seed, own `Public`); sizes may differ unless the PIR needs equal parts.
fn multi<P: IndexPir>(
    p: &P,
    k: &Knobs,
    prop: &'static str,
    case: u32,
    d: usize,
    rng: &mut ChaCha20Rng,
) -> core::result::Result<Multi<P>, Failure> {
    let space = p.plain_space();
    let base = BuildCtx::new(Seed::from_u64(k.seed_u64(prop, case)));
    let mut m = Multi::<P> {
        pps: Vec::new(),
        cps: Vec::new(),
        dbs: Vec::new(),
        srcs: Vec::new(),
    };
    for j in 0..d {
        let n = if p.requires_equal_parts() {
            SIZES[0]
        } else {
            SIZES[j % SIZES.len()]
        };
        let src = kp_try!(
            k,
            prop,
            FailureKind::AggSum,
            case,
            random_cells(space, 2, n, rng)
        );
        let mut ctx = base.child_indexed(
            keyword_pir_core::seed::labels::PART,
            u32::try_from(j).unwrap_or(0),
        );
        let s = kp_try!(
            k,
            prop,
            FailureKind::AggSum,
            case,
            p.setup(src.clone(), &mut ctx, rng)
        );
        m.pps.push(s.public);
        m.cps.push(s.client);
        m.dbs.push(s.server);
        m.srcs.push(src);
    }
    Ok(m)
}

/// One index per instance, all in the merge slot `target` where the PIR has slots.
fn aligned_indices<P: AdditivePir>(
    p: &P,
    m: &Multi<P>,
    target: u32,
    rng: &mut ChaCha20Rng,
) -> Result<Vec<u64>> {
    let mut out = Vec::new();
    for (pp, src) in m.pps.iter().zip(&m.srcs) {
        let cells = p.plan_for(pp)?.arrangement.cells().min(src.len());
        let mut cands = Vec::new();
        for i in 0..cells {
            if p.merge_slot(pp, i)? == target {
                cands.push(i);
            }
        }
        out.push(if cands.is_empty() {
            0
        } else {
            cands[usize::try_from(below(rng, cands.len() as u64)).unwrap_or(0)]
        });
    }
    Ok(out)
}

fn expected_sum(space: PlainSpace, m: &Multi<impl IndexPir>, idx: &[u64]) -> Vec<u16> {
    let mut acc = vec![0u16; m.srcs[0].width() as usize];
    for (src, &i) in m.srcs.iter().zip(idx) {
        acc = add_cells(space, &acc, src.cell(i).unwrap_or(&[]));
    }
    acc
}

struct Round<P: AdditivePir> {
    answer: P::Answer,
    states: Vec<P::QueryState>,
}

/// Query every instance at `idx` and aggregate the partials in `order`.
fn run_round<P: AdditivePir>(
    p: &P,
    m: &mut Multi<P>,
    idx: &[u64],
    order: &[usize],
    rng: &mut ChaCha20Rng,
) -> Result<Round<P>> {
    let (mut partials, mut states) = (Vec::new(), Vec::new());
    for j in 0..m.pps.len() {
        let (q, st) = p.query(&m.pps[j], &mut m.cps[j], idx[j], rng)?;
        partials.push(Some(p.answer_partial(&m.pps[j], &m.dbs[j], &q)?));
        states.push(st);
    }
    let pps: Vec<&P::Public> = order.iter().map(|&j| &m.pps[j]).collect();
    let ordered: Vec<P::Partial> = order.iter().filter_map(|&j| partials[j].take()).collect();
    let answer = p.aggregate(&pps, ordered)?;
    Ok(Round { answer, states })
}

fn recover_round<P: AdditivePir>(
    p: &P,
    m: &mut Multi<P>,
    r: Round<P>,
    slot: u32,
) -> Result<Vec<u16>> {
    let pps: Vec<&P::Public> = m.pps.iter().collect();
    let mut cps: Vec<&mut P::ClientPriv> = m.cps.iter_mut().collect();
    p.recover_sum(&pps, &mut cps, r.states, &r.answer, slot)
}

/// ADD-A1: `finalize(answer_partial(q))` equals `answer(q)` byte for byte.
pub fn answer_eq_finalize<P: AdditivePir>(p: &P, k: &Knobs) -> Check {
    const PROP: &str = "answer_eq_finalize";
    let mut rng = k.rng(PROP, 0);
    let mut m = multi(p, k, PROP, 0, 1, &mut rng)?;
    let (q, _) = kp_try!(
        k,
        PROP,
        FailureKind::AnswerNeFinalize,
        0,
        p.query(&m.pps[0], &mut m.cps[0], 2, &mut rng)
    );
    let a = kp_try!(
        k,
        PROP,
        FailureKind::AnswerNeFinalize,
        0,
        p.answer(&m.pps[0], &m.dbs[0], &q)
    );
    let part = kp_try!(
        k,
        PROP,
        FailureKind::AnswerNeFinalize,
        0,
        p.answer_partial(&m.pps[0], &m.dbs[0], &q)
    );
    let f = kp_try!(
        k,
        PROP,
        FailureKind::AnswerNeFinalize,
        0,
        p.finalize(&m.pps[0], part)
    );
    kp_ensure!(
        k,
        PROP,
        FailureKind::AnswerNeFinalize,
        0,
        !bytes_differ(&a, &f),
        "finalize(answer_partial(q)) != answer(q)"
    );
    PASS
}

/// Largest number of independent instances of the additive checks.
const D_MAX: usize = 4;

/// ADD-A2: for `d` in `2..=D_MAX` independent instances, `recover_sum(aggregate(partials))` is the sum of the
/// `d` cells mod `2^kappa`.
pub fn agg_sum<P: AdditivePir>(p: &P, k: &Knobs) -> Check {
    const PROP: &str = "agg_sum";
    let space = p.plain_space();
    let mut case = 0;
    for d in 2..=D_MAX {
        for _ in 0..4 {
            let mut rng = k.rng(PROP, case);
            let mut m = multi(p, k, PROP, case, d, &mut rng)?;
            let idx = kp_try!(
                k,
                PROP,
                FailureKind::AggSum,
                case,
                aligned_indices(p, &m, 0, &mut rng)
            );
            let want = expected_sum(space, &m, &idx);
            let order: Vec<usize> = (0..d).collect();
            let r = kp_try!(
                k,
                PROP,
                FailureKind::AggSum,
                case,
                run_round(p, &mut m, &idx, &order, &mut rng)
            );
            let got = kp_try!(
                k,
                PROP,
                FailureKind::AggSum,
                case,
                recover_round(p, &mut m, r, 0)
            );
            kp_ensure!(
                k,
                PROP,
                FailureKind::AggSum,
                case,
                got == want,
                "d={d}: got {got:?}, want {want:?}"
            );
            case += 1;
        }
    }
    PASS
}

/// `aggregate([p])` equals `finalize(p)` byte for byte and `recover_sum` of one instance equals `recover`.
pub fn d_one<P: AdditivePir>(p: &P, k: &Knobs) -> Check {
    const PROP: &str = "d_one";
    let mut rng = k.rng(PROP, 0);
    let mut m = multi(p, k, PROP, 0, 1, &mut rng)?;
    let (q, st) = kp_try!(
        k,
        PROP,
        FailureKind::AggD1,
        0,
        p.query(&m.pps[0], &mut m.cps[0], 3, &mut rng)
    );
    let part1 = kp_try!(
        k,
        PROP,
        FailureKind::AggD1,
        0,
        p.answer_partial(&m.pps[0], &m.dbs[0], &q)
    );
    let part2 = kp_try!(
        k,
        PROP,
        FailureKind::AggD1,
        0,
        p.answer_partial(&m.pps[0], &m.dbs[0], &q)
    );
    let agg = kp_try!(
        k,
        PROP,
        FailureKind::AggD1,
        0,
        p.aggregate(&[&m.pps[0]], vec![part1])
    );
    let fin = kp_try!(k, PROP, FailureKind::AggD1, 0, p.finalize(&m.pps[0], part2));
    kp_ensure!(
        k,
        PROP,
        FailureKind::AggD1,
        0,
        !bytes_differ(&agg, &fin),
        "aggregate of one partial != finalize"
    );
    let slot = kp_try!(k, PROP, FailureKind::AggD1, 0, p.merge_slot(&m.pps[0], 3));
    let via_sum = {
        let pps = [&m.pps[0]];
        let mut cps = [&mut m.cps[0]];
        kp_try!(
            k,
            PROP,
            FailureKind::AggD1,
            0,
            p.recover_sum(&pps, &mut cps, vec![st], &agg, slot)
        )
    };
    let (q2, st2) = kp_try!(
        k,
        PROP,
        FailureKind::AggD1,
        1,
        p.query(&m.pps[0], &mut m.cps[0], 3, &mut rng)
    );
    let a2 = kp_try!(
        k,
        PROP,
        FailureKind::AggD1,
        1,
        p.answer(&m.pps[0], &m.dbs[0], &q2)
    );
    let single = kp_try!(
        k,
        PROP,
        FailureKind::AggD1,
        1,
        p.recover(&m.pps[0], &mut m.cps[0], st2, &a2)
    );
    kp_ensure!(
        k,
        PROP,
        FailureKind::AggD1,
        1,
        via_sum == single,
        "recover_sum of one instance != recover"
    );
    PASS
}

/// Any permutation of the partials gives identical answer bytes.
pub fn order_free<P: AdditivePir>(p: &P, k: &Knobs) -> Check {
    const PROP: &str = "order_free";
    let mut rng = k.rng(PROP, 0);
    let mut m = multi(p, k, PROP, 0, 3, &mut rng)?;
    let idx = kp_try!(
        k,
        PROP,
        FailureKind::OrderDependent,
        0,
        aligned_indices(p, &m, 0, &mut rng)
    );
    let mut first: Option<Vec<u8>> = None;
    for (case, order) in [[0usize, 1, 2], [2, 1, 0], [1, 2, 0], [0, 2, 1]]
        .into_iter()
        .enumerate()
    {
        let case = u32::try_from(case).unwrap_or(0);
        // Same queries every time: reseed the client rng, the answers must not depend on the order.
        let mut qr = ChaCha20Rng::seed_from_u64(5);
        let r = kp_try!(
            k,
            PROP,
            FailureKind::OrderDependent,
            case,
            run_round(p, &mut m, &idx, &order, &mut qr)
        );
        let bytes = r.answer.to_bytes();
        match &first {
            None => first = Some(bytes),
            Some(f) => kp_ensure!(
                k,
                PROP,
                FailureKind::OrderDependent,
                case,
                *f == bytes,
                "aggregate depends on the order {order:?}"
            ),
        }
    }
    PASS
}

/// ADD-A3, ADD-A7: for RLWE-like PIRs the user-supplied hand-sum of finished answers must not recover (the sum
/// is taken before the final switch). The type-level half is the compile-fail case CF10. Without a hook this
/// property has nothing to measure and passes.
pub fn sum_before_finalize<P: AdditivePir>(p: &P, k: &Knobs, hand_sum: HandSum<'_, P>) -> Check {
    const PROP: &str = "sum_before_finalize";
    let Some(hand_sum) = hand_sum else {
        k.note_skip(
            PROP,
            "no `hand_sum` hook: nothing to sum before the final switch",
        );
        return PASS;
    };
    let space = p.plain_space();
    let mut wrong = 0u32;
    let trials = 8;
    for case in 0..trials {
        let mut rng = k.rng(PROP, case);
        let mut m = multi(p, k, PROP, case, 3, &mut rng)?;
        let idx = kp_try!(
            k,
            PROP,
            FailureKind::SumBeforeFinalize,
            case,
            aligned_indices(p, &m, 0, &mut rng)
        );
        let want = expected_sum(space, &m, &idx);
        let (mut answers, mut states) = (Vec::new(), Vec::new());
        for j in 0..3 {
            let (q, st) = kp_try!(
                k,
                PROP,
                FailureKind::SumBeforeFinalize,
                case,
                p.query(&m.pps[j], &mut m.cps[j], idx[j], &mut rng)
            );
            answers.push(kp_try!(
                k,
                PROP,
                FailureKind::SumBeforeFinalize,
                case,
                p.answer(&m.pps[j], &m.dbs[j], &q)
            ));
            states.push(st);
        }
        let mut it = answers.into_iter();
        let mut acc = it
            .next()
            .ok_or_else(|| k.fail(FailureKind::SumBeforeFinalize, PROP, case, "no answers"))?;
        for a in it {
            acc = hand_sum(&acc, &a);
        }
        let pps: Vec<&P::Public> = m.pps.iter().collect();
        let mut cps: Vec<&mut P::ClientPriv> = m.cps.iter_mut().collect();
        match p.recover_sum(&pps, &mut cps, states, &acc, 0) {
            Ok(got) if got == want => {}
            _ => wrong += 1,
        }
    }
    kp_ensure!(
        k,
        PROP,
        FailureKind::SumBeforeFinalize,
        0,
        wrong > 0,
        "summing finished answers recovered correctly in all {trials} trials: the final switch is not lossy, \
         or the hook is wrong"
    );
    PASS
}

/// ADD-A4: `Any` merges any two cells; `SameSlot` (slots are the lanes of the arrangement) merges only the
/// same slot and refuses different slots; `alignment_hint` (pp-free) agrees with `alignment(pp)`;
/// `merge_slot` is the lane; `Caps::SAME_SLOT_MERGE` agrees.
pub fn alignment<P: AdditivePir>(p: &P, k: &Knobs) -> Check {
    const PROP: &str = "alignment";
    let space = p.plain_space();
    let mut rng = k.rng(PROP, 0);
    let mut m = multi(p, k, PROP, 0, 2, &mut rng)?;
    let al = kp_try!(k, PROP, FailureKind::Alignment, 0, p.alignment(&m.pps[0]));
    let plan = kp_try!(k, PROP, FailureKind::Alignment, 0, p.plan_for(&m.pps[0]));
    let lanes = plan.arrangement.lanes;
    let packs = al == Alignment::SameSlot && lanes > 1;
    kp_ensure!(
        k,
        PROP,
        FailureKind::Alignment,
        0,
        !(p.alignment_hint() == AlignmentHint::OneRecordPerAnswer && packs),
        "alignment_hint() says one record per answer but alignment(pp) is SameSlot with {lanes} lanes"
    );
    kp_ensure!(
        k,
        PROP,
        FailureKind::Alignment,
        0,
        p.info().caps.contains(Caps::SAME_SLOT_MERGE) == packs,
        "info().caps SAME_SLOT_MERGE disagrees with alignment(pp) = {al:?} / lanes {lanes}"
    );
    let cells = plan.arrangement.cells().min(m.srcs[0].len());
    for i in 0..cells {
        let want = if al == Alignment::SameSlot {
            plan.arrangement.locate(i).map(|x| x.1).unwrap_or(0)
        } else {
            0
        };
        let got = kp_try!(
            k,
            PROP,
            FailureKind::Alignment,
            0,
            p.merge_slot(&m.pps[0], i)
        );
        kp_ensure!(
            k,
            PROP,
            FailureKind::Alignment,
            0,
            got == want,
            "merge_slot({i}) = {got}, want {want}"
        );
    }
    if packs {
        // Same slot merges; different slots are refused.
        let idx = kp_try!(
            k,
            PROP,
            FailureKind::Alignment,
            1,
            aligned_indices(p, &m, 1, &mut rng)
        );
        let want = expected_sum(space, &m, &idx);
        let r = kp_try!(
            k,
            PROP,
            FailureKind::Alignment,
            1,
            run_round(p, &mut m, &idx, &[0, 1], &mut rng)
        );
        let got = kp_try!(
            k,
            PROP,
            FailureKind::Alignment,
            1,
            recover_round(p, &mut m, r, 1)
        );
        kp_ensure!(
            k,
            PROP,
            FailureKind::Alignment,
            1,
            got == want,
            "same-slot merge gave a wrong sum"
        );
        let mut other = aligned_indices(p, &m, 0, &mut rng)
            .map_err(|e| k.fail(FailureKind::Alignment, PROP, 2, e.to_string()))?;
        other[0] = idx[0];
        let slots: Vec<u32> = (0..2)
            .map(|j| p.merge_slot(&m.pps[j], other[j]).unwrap_or(u32::MAX))
            .collect();
        if slots[0] != slots[1] {
            let r = kp_try!(
                k,
                PROP,
                FailureKind::Alignment,
                2,
                run_round(p, &mut m, &other, &[0, 1], &mut rng)
            );
            let res = recover_round(p, &mut m, r, slots[0]);
            kp_ensure!(
                k,
                PROP,
                FailureKind::Alignment,
                2,
                res.is_err(),
                "probes in different slots {slots:?} were merged without an error"
            );
        }
    } else {
        // `Any`: any two cells merge, whatever their positions.
        let idx: Vec<u64> = (0..2).map(|j| below(&mut rng, m.srcs[j].len())).collect();
        let want = expected_sum(space, &m, &idx);
        let r = kp_try!(
            k,
            PROP,
            FailureKind::Alignment,
            1,
            run_round(p, &mut m, &idx, &[0, 1], &mut rng)
        );
        let got = kp_try!(
            k,
            PROP,
            FailureKind::Alignment,
            1,
            recover_round(p, &mut m, r, 0)
        );
        kp_ensure!(
            k,
            PROP,
            FailureKind::Alignment,
            1,
            got == want,
            "an Any PIR failed to merge arbitrary cells"
        );
    }
    PASS
}

/// ADD-A5: the aggregated answer's payload equals the plan's `sizes.answer`.
pub fn sizes_match<P: AdditivePir>(p: &P, k: &Knobs) -> Check {
    const PROP: &str = "sizes_match";
    let mut rng = k.rng(PROP, 0);
    let mut m = multi(p, k, PROP, 0, 3, &mut rng)?;
    let idx = kp_try!(
        k,
        PROP,
        FailureKind::PlanMismatch,
        0,
        aligned_indices(p, &m, 0, &mut rng)
    );
    let r = kp_try!(
        k,
        PROP,
        FailureKind::PlanMismatch,
        0,
        run_round(p, &mut m, &idx, &[0, 1, 2], &mut rng)
    );
    let plan = kp_try!(k, PROP, FailureKind::PlanMismatch, 0, p.plan_for(&m.pps[0]));
    kp_ensure!(
        k,
        PROP,
        FailureKind::PlanMismatch,
        0,
        r.answer.payload_len() as u64 == plan.sizes.answer,
        "aggregate payload {} != plan answer {}",
        r.answer.payload_len(),
        plan.sizes.answer
    );
    PASS
}

fn close(a: Log2Prob, b: Log2Prob) -> bool {
    (a.log2().is_infinite() && b.log2().is_infinite() && a.log2() == b.log2())
        || (a.log2() - b.log2()).abs() < 1e-9
}

/// ADD-A6, D15, D57: `log2_correctness_sum(pps)` equals the pre-setup `plan_sum(shapes)`, is a probability, is at
/// least the single-instance bound and does not decrease with `d`.
pub fn sum_bound<P: AdditivePir>(p: &P, k: &Knobs) -> Check {
    const PROP: &str = "sum_bound";
    let space = p.plain_space();
    let mut rng = k.rng(PROP, 0);
    let m = multi(p, k, PROP, 0, 4, &mut rng)?;
    let mut prev = Log2Prob::ZERO;
    for d in 1..=4usize {
        let case = u32::try_from(d).unwrap_or(0);
        let pps: Vec<&P::Public> = m.pps[..d].iter().collect();
        let shapes: Vec<DbShape> = m.srcs[..d]
            .iter()
            .map(|s| DbShape {
                cells: s.len(),
                width: s.width(),
                space,
            })
            .collect();
        let built = kp_try!(
            k,
            PROP,
            FailureKind::SumBound,
            case,
            p.log2_correctness_sum(&pps)
        );
        let planned = kp_try!(k, PROP, FailureKind::SumBound, case, p.plan_sum(&shapes));
        kp_ensure!(
            k,
            PROP,
            FailureKind::SumBound,
            case,
            close(built, planned),
            "d={d}: built {} != planned {}",
            built.log2(),
            planned.log2()
        );
        kp_ensure!(
            k,
            PROP,
            FailureKind::SumBound,
            case,
            built.log2() <= 0.0,
            "d={d}: the sum bound {} is not a probability",
            built.log2()
        );
        let single = kp_try!(
            k,
            PROP,
            FailureKind::SumBound,
            case,
            p.log2_correctness(&m.pps[0])
        );
        kp_ensure!(
            k,
            PROP,
            FailureKind::SumBound,
            case,
            built.log2() >= single.log2() - 1e-9,
            "d={d}: sum bound {} below the single bound {}",
            built.log2(),
            single.log2()
        );
        kp_ensure!(
            k,
            PROP,
            FailureKind::SumBound,
            case,
            built.log2() >= prev.log2() - 1e-9,
            "d={d}: sum bound decreased from {} to {}",
            prev.log2(),
            built.log2()
        );
        prev = built;
    }
    PASS
}

/// ADD-A6: `additive_available()` agrees with the capability flag (a PIR that cannot sum answers makes the
/// constructions fail in `new()` with the explanation).
pub fn available<P: AdditivePir>(p: &P, k: &Knobs) -> Check {
    const PROP: &str = "available";
    let ok = p.additive_available().is_ok();
    let flag = p.info().caps.contains(Caps::ADDITIVE);
    kp_ensure!(
        k,
        PROP,
        FailureKind::Available,
        0,
        ok == flag,
        "additive_available() is {ok} but Caps::ADDITIVE is {flag}"
    );
    PASS
}

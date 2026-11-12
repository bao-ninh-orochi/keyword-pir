//! `lane_structure_conformance!`: the laws T1-T4 of 05 section 1.8.
use super::*;
use crate::data::below;
use crate::toys::VecRecords;
use crate::{kp_ensure, kp_try};
use keyword_pir_core::lane::{Insertion, LaneStructure};

/// A digest of a lane: equal digests mean bitwise equal lanes (for T1).
pub type Digest<'a, S> = &'a dyn Fn(&<S as LaneStructure>::Lane) -> Vec<u8>;

const W: u32 = 3;

fn rho_of<S: LaneStructure>(s: &S) -> u32 {
    (2 * s.min_rows()).max(24)
}

fn items<S: LaneStructure>(s: &S, pp: &S::Public, rho: u32, n: usize) -> Vec<S::Item> {
    (0..n)
        .map(|i| s.item(pp, rho, format!("lane-key-{i}").as_bytes()))
        .collect()
}

fn offers(k: &Knobs) -> usize {
    match k.tier {
        crate::Tier::Tiny => 3000,
        crate::Tier::Small => 10_000,
        crate::Tier::Heavy => 20_000,
    }
}

/// T1: a `Rejected` insertion leaves the lane bitwise equal (`digest`), over many offers.
pub fn reject_leaves_lane<S: LaneStructure>(s: &S, digest: Digest<'_, S>, k: &Knobs) -> Check {
    const PROP: &str = "reject_leaves_lane";
    let rho = rho_of(s);
    let pp = s.derive_public(&Seed::from_u64(k.seed_u64(PROP, 0)));
    let mut lane = kp_try!(k, PROP, FailureKind::LaneRejectMutates, 0, s.new_lane(rho));
    let mut rejected = 0u32;
    for (id, it) in items(s, &pp, rho, offers(k)).iter().enumerate() {
        let before = digest(&lane);
        if let Insertion::Rejected { .. } =
            s.try_insert(&mut lane, it, u32::try_from(id).unwrap_or(0))
        {
            rejected += 1;
            kp_ensure!(
                k,
                PROP,
                FailureKind::LaneRejectMutates,
                0,
                digest(&lane) == before,
                "offer {id}: a rejected insertion changed the lane"
            );
        }
    }
    kp_ensure!(
        k,
        PROP,
        FailureKind::LaneRejectMutates,
        0,
        rejected > 0,
        "no offer was rejected: the test did not exercise T1"
    );
    PASS
}

struct Accepted<S: LaneStructure> {
    items: Vec<S::Item>,
    recs: VecRecords,
}

fn fill<S: LaneStructure>(
    s: &S,
    pp: &S::Public,
    rho: u32,
    space: PlainSpace,
    rng: &mut ChaCha20Rng,
    cap: usize,
) -> Result<Accepted<S>> {
    let mut lane = s.new_lane(rho)?;
    let mut acc = Vec::new();
    for (id, it) in items(s, pp, rho, 4 * rho as usize).iter().enumerate() {
        if acc.len() >= cap {
            break;
        }
        if let Insertion::Accepted { .. } =
            s.try_insert(&mut lane, it, u32::try_from(id).unwrap_or(0))
        {
            acc.push(it.clone());
        }
    }
    let data: Vec<u16> = (0..acc.len() * W as usize)
        .map(|_| u16::try_from(below(rng, u64::from(space.modulus()))).unwrap_or(0))
        .collect();
    Ok(Accepted {
        items: acc,
        recs: VecRecords { space, w: W, data },
    })
}

fn satisfies<S: LaneStructure>(s: &S, a: &Accepted<S>, x: &[u16], space: PlainSpace) -> bool {
    let w = W as usize;
    let mask = u64::from(space.mask());
    a.items.iter().enumerate().all(|(i, it)| {
        let mut acc = vec![0u64; w];
        let terms: Vec<(u32, u16)> = match s.query_of(it) {
            QueryVector::Unit(r) => vec![(r, 1)],
            QueryVector::Sparse(v) => v,
            QueryVector::Dense(d) => d
                .iter()
                .enumerate()
                .map(|(r, &c)| (u32::try_from(r).unwrap_or(0), c))
                .collect(),
            _ => return false,
        };
        for (r, c) in terms {
            for (e, a) in acc.iter_mut().enumerate() {
                *a = a.wrapping_add(
                    u64::from(c) * u64::from(x.get(r as usize * w + e).copied().unwrap_or(0)),
                );
            }
        }
        (0..w).all(|e| acc[e] & mask == u64::from(a.recs.data[i * w + e]))
    })
}

/// T2: `solve` satisfies `B . M = Y` for random payloads; another free-row seed gives another `M` (when the lane
/// has free rows) that still satisfies it (Lemma "lift").
pub fn solve_satisfies<S: LaneStructure>(s: &S, k: &Knobs) -> Check {
    const PROP: &str = "solve_satisfies";
    let space = k.space();
    for case in 0..6u32 {
        let mut rng = k.rng(PROP, case);
        let rho = rho_of(s);
        let pp = s.derive_public(&Seed::from_u64(k.seed_u64(PROP, case)));
        let cap = [3usize, 7, 15, 20, 24, 1000][case as usize].min(rho as usize);
        let a = kp_try!(
            k,
            PROP,
            FailureKind::LaneUnsolvable,
            case,
            fill(s, &pp, rho, space, &mut rng, cap)
        );
        let x1 = kp_try!(
            k,
            PROP,
            FailureKind::LaneUnsolvable,
            case,
            s.solve(&pp, rho, &a.items, &a.recs, &Seed::from_u64(1))
        );
        kp_ensure!(
            k,
            PROP,
            FailureKind::LaneUnsolvable,
            case,
            x1.len() == rho as usize * W as usize,
            "solution has {} elements",
            x1.len()
        );
        kp_ensure!(
            k,
            PROP,
            FailureKind::LaneUnsolvable,
            case,
            satisfies(s, &a, &x1, space),
            "case {case}: the solution does not satisfy B.M = Y"
        );
        let x2 = kp_try!(
            k,
            PROP,
            FailureKind::LaneUnsolvable,
            case,
            s.solve(&pp, rho, &a.items, &a.recs, &Seed::from_u64(2))
        );
        kp_ensure!(
            k,
            PROP,
            FailureKind::LaneUnsolvable,
            case,
            satisfies(s, &a, &x2, space),
            "case {case}: the solution with other free rows does not satisfy B.M = Y"
        );
        if a.items.len() < rho as usize {
            kp_ensure!(
                k,
                PROP,
                FailureKind::LaneUnsolvable,
                case,
                x1 != x2,
                "case {case}: other free rows gave the same M although the lane has free rows"
            );
        }
    }
    PASS
}

/// T3: the first offer into an empty lane is accepted; a full lane rejects everything; a rejected item stays
/// rejected after later accepts.
pub fn first_and_full<S: LaneStructure>(s: &S, k: &Knobs) -> Check {
    const PROP: &str = "first_and_full";
    let rho = rho_of(s);
    let pp = s.derive_public(&Seed::from_u64(k.seed_u64(PROP, 0)));
    let its = items(s, &pp, rho, offers(k));
    let mut lane = kp_try!(k, PROP, FailureKind::LaneFirst, 0, s.new_lane(rho));
    kp_ensure!(
        k,
        PROP,
        FailureKind::LaneFirst,
        0,
        matches!(
            s.try_insert(&mut lane, &its[0], 0),
            Insertion::Accepted { .. }
        ),
        "the first offer into an empty lane was rejected"
    );
    let mut rejected: Vec<usize> = Vec::new();
    let mut full_seen = false;
    for (id, it) in its.iter().enumerate().skip(1) {
        let was_full = s.is_full(&lane);
        let r = s.try_insert(&mut lane, it, u32::try_from(id).unwrap_or(0));
        if was_full {
            full_seen = true;
            kp_ensure!(
                k,
                PROP,
                FailureKind::LaneFirst,
                0,
                matches!(r, Insertion::Rejected { .. }),
                "offer {id}: a full lane accepted an item"
            );
        }
        if matches!(r, Insertion::Rejected { .. }) && rejected.len() < 64 {
            rejected.push(id);
        }
    }
    if !full_seen {
        k.note_skip(
            PROP,
            &format!(
                "the lane never filled in {} offers; full-lane half not exercised",
                its.len()
            ),
        );
    }
    for &id in &rejected {
        kp_ensure!(
            k,
            PROP,
            FailureKind::LaneFirst,
            0,
            matches!(
                s.try_insert(&mut lane, &its[id], 0),
                Insertion::Rejected { .. }
            ),
            "item {id} was rejected once and accepted later"
        );
    }
    PASS
}

/// T4: the solution does not depend on the acceptance order beyond the free-row stream (shuffle test).
pub fn order_independent<S: LaneStructure>(s: &S, k: &Knobs) -> Check {
    const PROP: &str = "order_independent";
    let space = k.space();
    let mut rng = k.rng(PROP, 0);
    let rho = rho_of(s);
    let pp = s.derive_public(&Seed::from_u64(k.seed_u64(PROP, 0)));
    let a = kp_try!(
        k,
        PROP,
        FailureKind::LaneOrder,
        0,
        fill(s, &pp, rho, space, &mut rng, 12)
    );
    let seed = Seed::from_u64(5);
    let x = kp_try!(
        k,
        PROP,
        FailureKind::LaneOrder,
        0,
        s.solve(&pp, rho, &a.items, &a.recs, &seed)
    );
    let n = a.items.len();
    let mut perm: Vec<usize> = (0..n).collect();
    for i in (1..n).rev() {
        perm.swap(
            i,
            usize::try_from(below(&mut rng, i as u64 + 1)).unwrap_or(0),
        );
    }
    let w = W as usize;
    let shuffled = Accepted::<S> {
        items: perm.iter().map(|&i| a.items[i].clone()).collect(),
        recs: VecRecords {
            space,
            w: W,
            data: perm
                .iter()
                .flat_map(|&i| a.recs.data[i * w..(i + 1) * w].to_vec())
                .collect(),
        },
    };
    let y = kp_try!(
        k,
        PROP,
        FailureKind::LaneOrder,
        0,
        s.solve(&pp, rho, &shuffled.items, &shuffled.recs, &seed)
    );
    kp_ensure!(
        k,
        PROP,
        FailureKind::LaneOrder,
        0,
        x == y,
        "the solution depends on the order in which items are accepted"
    );
    PASS
}

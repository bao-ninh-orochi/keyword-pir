//! Tests of the ported protocol itself (hint contents, hint refresh, budget, server validation), written against the
//! internals of the crate. The framework laws are in `tests/conformance.rs`.
use crate::client::{Client, NO_EXTRA};
use crate::messages::{Query, Response};
use crate::pack::unpack_cell;
use crate::server::Server;
use crate::utils::xor_bytes;
use crate::{Rms24Pir, Rms24Public};
use keyword_pir_core::{
    BuildCtx, CellArray, DbShape, ErrorKind, IndexPir, PirSetup, PlainSpace, Seed, Wire,
};
use keyword_pir_testkit::data::{random_cells, rng};

type Inst = (Rms24Pir, PirSetup<Rms24Pir>, CellArray);

fn build(pir: Rms24Pir, n: u64, width: u32, seed: u64) -> Inst {
    let mut r = rng(seed);
    let db = random_cells(pir.plain_space(), width, n, &mut r).unwrap();
    let setup = pir
        .setup(db.clone(), &mut BuildCtx::new(Seed::from_u64(seed)), &mut r)
        .unwrap();
    (pir, setup, db)
}

/// The XOR of the entries of the subset of hint `slot`, from the PRF and the server's database (an independent
/// recomputation of what the offline phase and the refresh must have stored).
fn subset_parity(c: &Client, s: &Server, slot: usize) -> Vec<u8> {
    let p = c.params();
    let (b, e) = (p.block_size(), p.entry_size());
    let entries: Vec<&[u8]> = s.stream_database().collect();
    let mut parity = vec![0u8; e];
    for block in 0..p.num_blocks() {
        if c.block_selected(slot, block) {
            let off = c.prf().offset(c.hints.ids[slot], block, b);
            xor_bytes(&mut parity, entries[(block * b + off) as usize]);
        }
    }
    let extra = c.hints.extras[slot];
    if extra != NO_EXTRA {
        xor_bytes(&mut parity, entries[extra as usize]);
    }
    parity
}

fn stored_parity(c: &Client, slot: usize) -> &[u8] {
    let e = c.params().entry_size();
    &c.hints.parities[slot * e..(slot + 1) * e]
}

/// Every unconsumed hint below `next_backup_idx` (regular or promoted) stores the parity of its subset, and every
/// regular hint has `num_blocks / 2` selected blocks.
fn check_hint_invariants(c: &Client, s: &Server) {
    let p = c.params();
    for slot in 0..c.hints.next_backup_idx {
        if c.hints.cutoffs[slot] == 0 {
            continue;
        }
        assert_eq!(
            stored_parity(c, slot),
            subset_parity(c, s, slot).as_slice(),
            "hint {slot}"
        );
        let selected = (0..p.num_blocks())
            .filter(|&k| c.block_selected(slot, k))
            .count();
        assert_eq!(selected, (p.num_blocks() / 2) as usize, "hint {slot}");
        assert_ne!(c.hints.extras[slot], NO_EXTRA, "hint {slot}");
    }
}

#[test]
fn offline_phase_stores_the_subset_parities() {
    let (_, s, _) = build(Rms24Pir::new(8).unwrap(), 64, 3, 1);
    let (c, srv) = (&s.client, &s.server);
    let p = c.params();
    assert_eq!(
        (p.block_size(), p.num_blocks(), p.num_reg_hints()),
        (8, 8, 1424) // 178 * 8
    );
    check_hint_invariants(c, srv);
    // Backup hints: the low half is the parity of the blocks below the cutoff, the high half of the others.
    let entries: Vec<&[u8]> = srv.stream_database().collect();
    for backup in 0..p.num_backup_hints() as usize {
        let slot = p.num_reg_hints() as usize + backup;
        let (mut low, mut high) = (vec![0u8; p.entry_size()], vec![0u8; p.entry_size()]);
        for block in 0..p.num_blocks() {
            let id = c.hints.ids[slot];
            let off = c.prf().offset(id, block, p.block_size());
            let entry = entries[(block * p.block_size() + off) as usize];
            let v = c.prf().select(id, block, p.select_output_bits());
            xor_bytes(
                if v < c.hints.cutoffs[slot] {
                    &mut low
                } else {
                    &mut high
                },
                entry,
            );
        }
        assert_eq!(
            stored_parity(c, slot),
            low.as_slice(),
            "backup {backup} low"
        );
        let e = p.entry_size();
        assert_eq!(
            &c.hints.backup_parities_high[backup * e..(backup + 1) * e],
            high.as_slice()
        );
    }
}

/// Collisions at the cutoff boundary discard a hint and take the next id: the table still holds exactly
/// `num_reg_hints + num_backup_hints` valid hints, ids increase, and some id was skipped.
#[test]
fn boundary_collisions_are_replaced_not_left_invalid() {
    let (_, s, _) = build(Rms24Pir::new(8).unwrap(), 4097, 1, 2);
    let c = &s.client;
    let total = c.params().num_total_hints() as usize;
    assert_eq!(c.hints.ids.len(), total);
    assert!(c.hints.cutoffs.iter().all(|&x| x != 0));
    assert!(c.hints.ids.windows(2).all(|w| w[0] < w[1]));
    let skipped = u64::from(*c.hints.ids.last().unwrap()) + 1 - total as u64;
    assert!(
        skipped > 0,
        "no collision at the boundary in {total} hints: the discard path did not run"
    );
    // about 2^-8 of the hints collide (Params::select_output_bits): the count is of that order
    assert!(skipped < total as u64 / 50, "{skipped} of {total}");
}

/// Query every index repeatedly: each recover is correct and refreshes the consumed hint, and after every query all
/// live hints still store the parity of their subset (the refresh from a backup hint is right, flip included).
#[test]
fn recover_refreshes_hints_and_keeps_them_correct() {
    let (pir, mut s, db) = build(Rms24Pir::new(8).unwrap(), 64, 3, 3);
    let mut r = rng(33);
    let (mut flips_true, mut flips_false) = (0, 0);
    for round in 0..64u64 {
        let i = (round * 7) % 64;
        let (q, st) = pir.query(&s.public, &mut s.client, i, &mut r).unwrap();
        let a = pir.answer(&s.public, &s.server, &q).unwrap();
        let got = pir.recover(&s.public, &mut s.client, st, &a).unwrap();
        assert_eq!(Some(got.as_slice()), db.cell(i), "index {i}");
        check_hint_invariants(&s.client, &s.server);
        let promoted = s.client.hints.next_backup_idx - 1;
        if s.client.hints.flips[promoted] {
            flips_true += 1;
        } else {
            flips_false += 1;
        }
    }
    // both halves of the backup hints get used
    assert!(
        flips_true > 0 && flips_false > 0,
        "{flips_true} {flips_false}"
    );
    // N = 64: B = 8, so Q = ceil(178 * 8 / 2) = 712 (the paper's half of the regular hints)
    assert_eq!(s.client.params().num_backup_hints(), 712);
    assert_eq!(s.client.remaining_queries(), 712 - 64);
}

/// The same index over and over: after the original hints containing it are used up, the promoted hints (whose
/// extra index is that entry) serve it, and the answers stay correct.
#[test]
fn repeated_index_is_served_by_promoted_hints() {
    let (pir, mut s, db) = build(Rms24Pir::new(8).unwrap(), 64, 2, 4);
    let mut r = rng(44);
    let regular = s.client.params().num_reg_hints() as usize;
    let mut used_promoted = false;
    for _ in 0..300 {
        let (q, st) = pir.query(&s.public, &mut s.client, 5, &mut r).unwrap();
        used_promoted |= st.slot() >= regular;
        let a = pir.answer(&s.public, &s.server, &q).unwrap();
        let got = pir.recover(&s.public, &mut s.client, st, &a).unwrap();
        assert_eq!(Some(got.as_slice()), db.cell(5));
    }
    assert!(
        used_promoted,
        "300 queries of one index never reached a promoted hint"
    );
    check_hint_invariants(&s.client, &s.server);
}

#[test]
fn exhaustion_is_an_error_and_never_a_wrong_cell() {
    let pir = Rms24Pir::new(8).unwrap().with_backup_hints(5);
    let (_, mut s, db) = build(pir.clone(), 20, 3, 5);
    let mut r = rng(55);
    for i in 0..5u64 {
        let (q, st) = pir.query(&s.public, &mut s.client, i, &mut r).unwrap();
        let a = pir.answer(&s.public, &s.server, &q).unwrap();
        assert_eq!(
            Some(
                pir.recover(&s.public, &mut s.client, st, &a)
                    .unwrap()
                    .as_slice()
            ),
            db.cell(i)
        );
    }
    assert_eq!(s.client.remaining_queries(), 0);
    for i in 0..3u64 {
        let e = pir.query(&s.public, &mut s.client, i, &mut r).unwrap_err();
        assert_eq!(e.kind(), ErrorKind::Exhausted, "{e}");
    }
}

/// Outstanding queries count against the budget at query time: issuing more than the budget before recovering any
/// is refused, and the earlier ones still recover.
#[test]
fn outstanding_queries_count_against_the_budget() {
    let pir = Rms24Pir::new(8).unwrap().with_backup_hints(3);
    let (_, mut s, db) = build(pir.clone(), 20, 2, 6);
    let mut r = rng(66);
    let mut pending = Vec::new();
    for i in [1u64, 2, 3] {
        pending.push((i, pir.query(&s.public, &mut s.client, i, &mut r).unwrap()));
    }
    let e = pir.query(&s.public, &mut s.client, 4, &mut r).unwrap_err();
    assert_eq!(e.kind(), ErrorKind::Exhausted);
    // recover in reverse order
    for (i, (q, st)) in pending.into_iter().rev() {
        let a = pir.answer(&s.public, &s.server, &q).unwrap();
        let got = pir.recover(&s.public, &mut s.client, st, &a).unwrap();
        assert_eq!(Some(got.as_slice()), db.cell(i));
    }
}

#[test]
fn bad_inputs_are_typed_errors() {
    let (pir, mut s, _) = build(Rms24Pir::new(8).unwrap(), 20, 2, 7);
    let mut r = rng(77);
    // index out of range
    for bad in [20u64, 21, u64::MAX] {
        let e = pir
            .query(&s.public, &mut s.client, bad, &mut r)
            .unwrap_err();
        assert_eq!(e.kind(), ErrorKind::IndexOutOfRange);
    }
    assert_eq!(
        s.client.remaining_queries(),
        u64::from(s.client.params().num_backup_hints())
    );
    // a response of the wrong length
    let (q, st) = pir.query(&s.public, &mut s.client, 3, &mut r).unwrap();
    let short = Response {
        parity_0: vec![0; 1],
        parity_1: vec![0; 2],
    };
    let e = pir
        .recover(&s.public, &mut s.client, st, &short)
        .unwrap_err();
    assert_eq!(e.kind(), ErrorKind::ShapeMismatch);
    // a client, a database or a public of another instance
    let (_, mut other, _) = build(Rms24Pir::new(8).unwrap(), 200, 2, 8);
    let e = pir
        .query(&other.public, &mut s.client, 1, &mut r)
        .unwrap_err();
    assert_eq!(e.kind(), ErrorKind::Mismatch);
    let e = pir.answer(&other.public, &s.server, &q).unwrap_err();
    assert_eq!(e.kind(), ErrorKind::Mismatch);
    let _ = &mut other;
    // another plaintext space
    let wrong = Rms24Pir::new(9).unwrap();
    assert_eq!(
        wrong.plan_for(&s.public).unwrap_err().kind(),
        ErrorKind::Mismatch
    );
}

#[test]
fn server_rejects_malformed_queries() {
    let (pir, mut s, _) = build(Rms24Pir::new(8).unwrap(), 20, 2, 9);
    let mut r = rng(99);
    let (good, _) = pir.query(&s.public, &mut s.client, 2, &mut r).unwrap();
    assert!(pir.answer(&s.public, &s.server, &good).is_ok());
    let nb = s.client.params().num_blocks() as usize;
    let mutate = |f: &dyn Fn(&mut Query)| {
        let mut q = good.clone();
        f(&mut q);
        pir.answer(&s.public, &s.server, &q).unwrap_err().kind()
    };
    assert_eq!(mutate(&|q| q.mask.push(0)), ErrorKind::ShapeMismatch);
    assert_eq!(mutate(&|q| q.mask.clear()), ErrorKind::ShapeMismatch);
    // a bit beyond `num_blocks` (nb = 4 here, so the high nibble of the one mask byte is padding)
    assert_eq!(nb, 4);
    assert_eq!(mutate(&|q| q.mask[0] |= 0x80), ErrorKind::Wire);
    // wrong subset size: all blocks in subset 0
    assert_eq!(mutate(&|q| q.mask[0] = 0x0F), ErrorKind::ShapeMismatch);
    assert_eq!(mutate(&|q| q.mask[0] = 0), ErrorKind::ShapeMismatch);
    assert_eq!(
        mutate(&|q| {
            q.offsets.pop();
        }),
        ErrorKind::ShapeMismatch
    );
    assert_eq!(mutate(&|q| q.offsets.push(0)), ErrorKind::ShapeMismatch);
    assert_eq!(
        mutate(&|q| q.offsets[0] = u16::MAX),
        ErrorKind::ValueOutOfRange
    );
    let b = s.client.params().block_size();
    assert_eq!(
        mutate(&|q| q.offsets[0] = u16::try_from(b).unwrap()),
        ErrorKind::ValueOutOfRange
    );
}

/// The query and the public parameters never carry the PRF key (a window of its words).
#[test]
fn smoke_no_key_in_wire() {
    let (pir, mut s, _) = build(Rms24Pir::new(8).unwrap(), 64, 2, 10);
    let key = *s.client.prf().key();
    let words: Vec<u32> = key
        .chunks_exact(4)
        .map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]]))
        .collect();
    let mut r = rng(101);
    let (q, st) = pir.query(&s.public, &mut s.client, 9, &mut r).unwrap();
    let a = pir.answer(&s.public, &s.server, &q).unwrap();
    let _ = pir.recover(&s.public, &mut s.client, st, &a).unwrap();
    // the search has power: it finds the key once planted
    let mut planted = q.to_bytes();
    planted.extend_from_slice(&key);
    assert!(keyword_pir_testkit::smoke::contains_window(
        &planted, &words, 4
    ));
    for (what, bytes) in [
        ("Public", s.public.to_bytes()),
        ("Query", q.to_bytes()),
        ("Answer", a.to_bytes()),
    ] {
        assert!(
            !keyword_pir_testkit::smoke::contains_window(&bytes, &words, 4),
            "the PRF key occurs in the {what}"
        );
    }
}

/// Plan numbers at the sizes of the README (a pure function of the shape; nothing is built): the default lambda
/// (178) and the spec's 128 and the paper implementation's 80.
#[test]
fn plan_at_one_million_cells() {
    let space = PlainSpace::pow2(8).unwrap();
    // B = 1024, nb = 978 (977 blocks made even); M = lambda * B, Q = M / 2
    let (b, nb) = (1024u64, 978u64);
    for (lambda, width, e) in [
        (Rms24Pir::DEFAULT_LAMBDA, 256u32, 256u64),
        (Rms24Pir::DEFAULT_LAMBDA, 1024, 1024),
        (128, 256, 256),
        (Rms24Pir::PAPER_IMPLEMENTATION_LAMBDA, 256, 256),
    ] {
        let pir = Rms24Pir::new(8).unwrap().with_lambda(lambda);
        let plan = pir
            .plan(&DbShape {
                cells: 1_000_000,
                width,
                space,
            })
            .unwrap();
        let m = u64::from(lambda) * b;
        let q = m / 2;
        assert_eq!(plan.sizes.query, nb.div_ceil(8) + nb); // 123 + 978 = 1101
        assert_eq!(plan.sizes.query, 1101);
        assert_eq!(plan.sizes.answer, 2 * e);
        assert_eq!(plan.sizes.server_resident, nb * b * e);
        assert_eq!(plan.sizes.client_resident, 32 + (m + q) * (e + 17) + q * e);
        assert_eq!(plan.sizes.public, 36);
        assert_eq!(plan.work.cells_processed, nb);
        // exact failure probability vs. the paper's e^(-lambda/2) bound
        let paper = -(f64::from(lambda) / 2.0) / std::f64::consts::LN_2;
        let got = plan.bounds.paper.delta.log2();
        assert!(got <= paper && got > paper - 2.0, "{got} vs {paper}");
        assert_eq!(plan.bounds.paper.delta_lin, plan.bounds.paper.delta);
        assert_eq!(plan.bounds.paper.label, "statistical");
        // the 128-bit claim is made exactly when the failure target is met
        assert_eq!(
            pir.info().security.is_some(),
            lambda >= Rms24Pir::DEFAULT_LAMBDA
        );
        assert_eq!(got <= -128.0, lambda >= Rms24Pir::DEFAULT_LAMBDA);
    }
}

/// The default lambda is the smallest one whose bound reaches 2^-128: the paper's `e^(-lambda/2)` at 178 does, at
/// 177 it does not, and the exact per-query failure of `plan` is below the paper's for every shape, so the claim
/// holds for every `N`, `B`.
#[test]
fn default_lambda_is_the_smallest_that_reaches_the_target() {
    let target = 128.0;
    let paper_bits = |lambda: u32| f64::from(lambda) / 2.0 / std::f64::consts::LN_2;
    assert_eq!(
        f64::from(Rms24Pir::DEFAULT_LAMBDA),
        (2.0 * target * std::f64::consts::LN_2).ceil()
    );
    assert!(paper_bits(Rms24Pir::DEFAULT_LAMBDA) >= target);
    assert!(paper_bits(Rms24Pir::DEFAULT_LAMBDA - 1) < target);
    let space = PlainSpace::pow2(8).unwrap();
    let pir = Rms24Pir::new(8).unwrap();
    for cells in [
        1u64,
        2,
        3,
        7,
        64,
        1000,
        4097,
        65_536,
        1_000_000,
        1 << 24,
        1 << 31,
    ] {
        let plan = pir
            .plan(&DbShape {
                cells,
                width: 1,
                space,
            })
            .unwrap();
        assert!(plan.bounds.paper.delta.log2() <= -target, "N = {cells}");
    }
}

/// `Sizes.client_resident` is what the client holds after the offline phase, and `server_resident` what the
/// server holds.
#[test]
fn planned_residency_matches_the_buffers() {
    for (n, width, kappa) in [(64u64, 3u32, 8u32), (1000, 2, 9), (7, 5, 5)] {
        let (pir, s, _) = build(Rms24Pir::new(kappa).unwrap(), n, width, n);
        let plan = pir.plan_for(&s.public).unwrap();
        assert_eq!(
            plan.sizes.client_resident,
            s.client.resident_bytes(),
            "N = {n}"
        );
        assert_eq!(
            plan.sizes.server_resident,
            s.server.resident_bytes(),
            "N = {n}"
        );
    }
}

/// Cells of every `kappa` survive the packing and the XOR parities (odd widths and `kappa` included).
#[test]
fn round_trip_for_odd_kappa_and_width() {
    for (kappa, width) in [(1u32, 1u32), (1, 9), (5, 3), (9, 3), (13, 2), (16, 4)] {
        let (pir, mut s, db) = build(Rms24Pir::new(kappa).unwrap(), 33, width, 11);
        let mut r = rng(111);
        for i in [0u64, 1, 16, 32] {
            let (q, st) = pir.query(&s.public, &mut s.client, i, &mut r).unwrap();
            let a = pir.answer(&s.public, &s.server, &q).unwrap();
            let got = pir.recover(&s.public, &mut s.client, st, &a).unwrap();
            assert_eq!(
                Some(got.as_slice()),
                db.cell(i),
                "kappa {kappa} width {width} index {i}"
            );
        }
    }
    // unpacking ignores padding bits an answer may carry
    assert_eq!(unpack_cell(&[0xFF, 0xFF], 1, 3), vec![7]);
}

#[test]
fn public_describes_the_instance() {
    let (pir, s, _) = build(Rms24Pir::new(8).unwrap(), 20, 2, 12);
    let back = Rms24Public::from_bytes(&s.public.to_bytes()).unwrap();
    assert_eq!(back, s.public);
    assert_eq!(
        pir.plan_for(&back).unwrap(),
        pir.plan_for(&s.public).unwrap()
    );
    let info = pir.info();
    assert!(info.caps.contains(keyword_pir_core::Caps::STATEFUL_CLIENT));
    // the default lambda reaches the 2^-128 target, so the 128-bit claim is made
    assert_eq!(info.security.map(|c| c.bits), Some(128.0));
    assert!(
        Rms24Pir::new(8)
            .unwrap()
            .with_lambda(128)
            .info()
            .security
            .is_none()
    );
}

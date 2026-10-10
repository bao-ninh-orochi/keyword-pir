//! The alignment rules A1-A3 of Sigma_hom (06 section 4) on a packing mock PIR, and the golden `Misaligned` text.
#![allow(clippy::err_expect)]
mod support;
use keyword_pir_compose::*;
use keyword_pir_core::*;
use keyword_pir_testkit::mock::Flaw;
use keyword_pir_testkit::stats::rate_in;
use keyword_pir_testkit::toys::*;
use keyword_pir_testkit::*;
use support::*;

/// The one text of the alignment error, copied from design 06 section 4 (single line).
const GOLDEN: &str = "Misaligned: the PIR returns several cells per answer record and Sigma_hom sums the d answers slot by slot, so the d probes of a key must share a slot. The adapter does not guarantee it (a key aligns with probability about L^-(d-1) for L cells per record). Use a one-record-per-answer PIR (frodo), or a slot-aligned adapter (hashedslots, deferred).";

#[test]
fn a1_new_rejects_a_packing_pir_with_the_golden_text() {
    let packing = MockPir::new(8).with_lanes(4);
    let e = HomomorphicReduction::new(packing, Interleave::new(ToyBff::default()))
        .err()
        .expect("A1");
    assert_eq!(e.kind(), ErrorKind::Misaligned);
    assert_eq!(e.to_string(), GOLDEN);
    assert_eq!(MISALIGNED_TEXT, GOLDEN);
    assert!(matches!(e, Error::Misaligned { ref slots } if slots.is_empty()));
    // The typed `ibff-hom-s` case: Sigma_hom over a SimplePIR-shaped PIR with a plain Interleave(BFF).
    let simple_like = MockPir::new(9).with_lanes(69);
    let e = HomomorphicReduction::new(simple_like, Interleave::new(ToyBff::new(4, 32)))
        .err()
        .expect("ibff-hom-s");
    assert_eq!(e.to_string(), GOLDEN);
}

#[test]
fn a1_accepts_a_one_record_per_answer_pir() {
    assert!(HomomorphicReduction::new(MockPir::new(8), Interleave::new(ToyBff::default())).is_ok());
}

#[test]
fn a2_setup_checks_the_built_instance() {
    // A PIR whose hint claims one record per answer but whose built instances pack cells: new() passes (A1 trusts
    // the hint), setup() refuses (A2 reads the built pp).
    let liar = MockPir::new(8).with_lanes(4).with_flaw(Flaw::LyingHint);
    let red = HomomorphicReduction::new(liar, Interleave::new(ToyBff::default()))
        .expect("hint says one record");
    let kv = store(100, "a2");
    let e = red
        .setup(&kv, &mut BuildCtx::new(Seed::from_u64(1)), &mut rng(1))
        .err()
        .expect("A2");
    assert_eq!(e.kind(), ErrorKind::Misaligned);
    assert_eq!(e.to_string(), GOLDEN);
}

#[test]
fn a3_query_checks_the_slots_of_each_key() {
    // ClaimSlotAligned lets A1 and A2 pass, so the per-key check A3 is reached on a 4-lane packing mock.
    let red = HomomorphicReduction::new(
        MockPir::new(8).with_lanes(4),
        ClaimSlotAligned::new(Interleave::new(ToyBff::default())),
    )
    .expect("the adapter claims slot alignment");
    let (kv, mut s) = setup(&red, 400, 7);
    let mut r = rng(3);
    let (mut aligned, mut n) = (0u64, 0u64);
    for i in 0..400usize {
        n += 1;
        match ask(&red, &mut s, &SyntheticKv::key(i), &mut r) {
            Ok(v) => {
                aligned += 1;
                assert_eq!(
                    v.as_deref(),
                    Some(&kv.value(i)[..]),
                    "an aligned key recovers"
                );
            }
            Err(Error::Misaligned { slots }) => {
                assert_eq!(slots.len(), 3, "the slots of the d probes are listed");
                assert!(slots.iter().any(|&x| x != slots[0]));
            }
            Err(e) => panic!("unexpected error {e}"),
        }
    }
    // A key aligns with probability about L^-(d-1) = 1/16.
    rate_in("alignment_rate", aligned, n, 1.0 / 32.0, 1.0 / 8.0).unwrap();
}

#[test]
fn unsupported_pirs_fail_new_with_unsupported() {
    let e = HomomorphicReduction::new(
        MockPir::new(8).with_flaw(Flaw::LyingAvailable),
        Interleave::new(ToyBff::default()),
    )
    .err()
    .expect("additive_available is an error");
    assert_eq!(e.kind(), ErrorKind::Unsupported);
}

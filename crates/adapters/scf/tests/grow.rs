//! The opt-in `grow_on_fail` (design 05 section 3.4): after every reseed fails the segment
//! doubles, and the grown table decodes like any other.
mod common;
use common::*;
use keyword_pir_core::*;
use keyword_pir_scf::{MAX_ATTEMPTS, Scf, SegmentRule};

fn ctx(seed: u64) -> BuildCtx {
    BuildCtx::new(Seed::from_u64(seed))
}

/// 256 keys in exactly `4 * 64` slots: load 1.0 cannot be reached with the fixed seed.
fn tight() -> Scf {
    Scf::new(4, 1, 32, SegmentRule::Pow2AtMostLoad(1.0)).unwrap()
}

#[test]
fn without_grow_the_tight_table_is_a_build_error() {
    let kv = store(256, 3);
    match tight().encode(&kv, &codec(32, 3), &mut ctx(3)) {
        Err(Error::Build { what, attempts }) => {
            assert_eq!((what, attempts), ("scf insertion", MAX_ATTEMPTS));
        }
        other => panic!("expected Build, got {:?}", other.map(|_| ())),
    }
}

#[test]
fn grow_doubles_the_segment_and_round_trips_every_key() {
    let a = tight().with_grow(true);
    assert!(a.grow());
    let kv = store(256, 3);
    let c = codec(32, 3);
    let enc = a.encode(&kv, &c, &mut ctx(3)).unwrap();
    assert_eq!(
        enc.public.segment(),
        128,
        "e doubled: 4 * 128 slots for 256 keys"
    );
    assert!(enc.report.attempts > MAX_ATTEMPTS);
    let metric = |name: &str| {
        enc.report
            .metrics
            .iter()
            .find(|(k, _)| *k == name)
            .map(|(_, v)| *v)
    };
    assert_eq!(metric("segment"), Some(128.0));
    assert_eq!(metric("growths"), Some(1.0));
    for i in 0..kv.len() {
        let key = format!("key-{i}").into_bytes();
        assert_eq!(
            lookup(&a, &enc.public, &enc.db, &key),
            Some(value_of(&kv, i))
        );
    }
    let g = a.geometry(&enc.public);
    assert_eq!(g.part_lens, vec![128; 4]);
    for part in enc.db.parts() {
        assert_eq!(part.len(), 128);
    }
    // the wire form of the grown public still decodes
    let mut bytes = Vec::new();
    enc.public.encode_into(&mut bytes);
    let back = <Scf as Adapter>::Public::decode(&mut bytes.as_slice()).unwrap();
    assert_eq!(back, enc.public);
}

#[test]
fn grow_is_off_by_default_and_named_only_when_on() {
    assert!(!tight().grow());
    assert!(!tight().name().contains("grow"));
    assert!(tight().with_grow(true).name().ends_with(",grow=true}"));
}

//! Encode, then fetch the probed cells directly from the relaxed database and decode.
mod common;
use common::*;
use keyword_pir_core::*;
use keyword_pir_scf::{MAX_ATTEMPTS, Scf, ScfPublic, SegmentRule};

fn ctx(seed: u64) -> BuildCtx {
    BuildCtx::new(Seed::from_u64(seed))
}

#[test]
fn present_keys_decode_absent_keys_do_not() {
    for (arity, bucket, load) in [
        (4, 1, 0.9),
        (3, 1, 0.8),
        (4, 2, 0.9),
        (3, 2, 0.9),
        (2, 4, 0.9),
    ] {
        let a = Scf::new(arity, bucket, 32, SegmentRule::Pow2AtMostLoad(load)).unwrap();
        let kv = store(3000, 5);
        let c = codec(32, 5);
        let enc = a.encode(&kv, &c, &mut ctx(1)).unwrap();
        let (pp, db) = (&enc.public, &enc.db);
        for i in 0..kv.len() {
            let key = format!("key-{i}").into_bytes();
            assert_eq!(
                lookup(&a, pp, db, &key),
                Some(value_of(&kv, i)),
                "{} key {i}",
                a.name()
            );
        }
        let hits = (0..3000)
            .filter(|&i| lookup(&a, pp, db, &absent(i)).is_some())
            .count();
        assert_eq!(hits, 0, "{}: absent keys decoded", a.name());
        // geometry, cell width and parts agree with the database (A3)
        let g = a.geometry(pp);
        assert_eq!(g.parts(), arity as usize);
        assert_eq!(g.cell_width, a.cell_width(&c));
        assert_eq!(db.parts().len(), arity as usize);
        for (j, part) in db.parts().iter().enumerate() {
            assert_eq!(part.len(), g.part_lens[j]);
            assert_eq!(part.width(), g.cell_width);
            assert_eq!(a.part_len(pp, u32::try_from(j).unwrap()), part.len());
        }
        assert_eq!(a.part_len(pp, arity), 0);
        assert_eq!(a.codec(pp), c);
        assert!(enc.report.attempts >= 1);
    }
}

#[test]
fn locate_is_total_and_stays_in_the_parts() {
    let a = Scf::new(4, 1, 24, SegmentRule::Pow2AtMostLoad(0.9)).unwrap();
    let kv = store(1000, 3);
    let enc = a.encode(&kv, &codec(24, 3), &mut ctx(2)).unwrap();
    let mut out = vec![Probe::default(); 9];
    for i in 0..500 {
        for key in [format!("key-{i}").into_bytes(), absent(i)] {
            a.locate(&enc.public, &key, &mut out);
            assert_eq!(out.len(), 4);
            for (j, p) in out.iter().enumerate() {
                assert_eq!(p.part as usize, j);
                assert!(p.pos < enc.public.segment());
            }
        }
    }
}

#[test]
fn deterministic_per_seed_and_seed_hygiene() {
    let a = Scf::new(4, 1, 32, SegmentRule::Pow2AtMostLoad(0.9)).unwrap();
    let kv = store(800, 4);
    let c = codec(32, 4);
    let e1 = a.encode(&kv, &c, &mut ctx(7)).unwrap();
    let e2 = a
        .encode(
            &kv,
            &c,
            &mut BuildCtx::new(Seed::from_u64(7)).with_threads(4),
        )
        .unwrap();
    assert_eq!(e1.db, e2.db);
    assert_eq!(e1.public.to_bytes(), e2.public.to_bytes());
    let e3 = a.encode(&kv, &c, &mut ctx(8)).unwrap();
    assert_ne!(e1.public.to_bytes(), e3.public.to_bytes());
    // the master seed never enters Public (R3, A6)
    let master = Seed::from_u64(7);
    let bytes = e1.public.to_bytes();
    assert!(!bytes.windows(32).any(|w| w == master.as_bytes()));
    assert_eq!(bytes.len(), e1.public.encoded_len());
    assert_eq!(bytes.len(), 64);
}

#[test]
fn bad_inputs_are_errors() {
    let a = Scf::new(4, 1, 32, SegmentRule::Pow2AtMostLoad(0.9)).unwrap();
    let c = codec(32, 4);
    // m = 0
    let empty = VecKv::new(4, vec![]).unwrap();
    assert_eq!(
        a.encode(&empty, &c, &mut ctx(1)).err().unwrap().kind(),
        ErrorKind::InvalidParams
    );
    // m = 1 works
    let one = store(1, 4);
    let enc = a.encode(&one, &c, &mut ctx(1)).unwrap();
    assert_eq!(
        lookup(&a, &enc.public, &enc.db, b"key-0"),
        Some(value_of(&one, 0))
    );
    // duplicate key
    let dup = DupKv(store(50, 4), 3);
    assert_eq!(
        a.encode(&dup, &c, &mut ctx(1)).err().unwrap().kind(),
        ErrorKind::InvalidParams
    );
    // wrong value length, wrong fingerprint bits
    assert!(a.encode(&store(10, 5), &c, &mut ctx(1)).is_err());
    assert!(a.encode(&store(10, 4), &codec(33, 4), &mut ctx(1)).is_err());
    // allocation ceiling is checked before allocating
    let mut tiny = BuildCtx::new(Seed::from_u64(1)).with_limits(Limits {
        max_buffer_words: 8,
    });
    assert_eq!(
        a.encode(&store(100, 4), &c, &mut tiny)
            .err()
            .unwrap()
            .kind(),
        ErrorKind::TooLarge
    );
}

#[test]
fn constructor_validation() {
    let r = SegmentRule::Pow2AtMostLoad(0.96);
    assert!(Scf::new(1, 1, 32, r).is_err());
    assert!(Scf::new(9, 1, 32, r).is_err());
    assert!(Scf::new(4, 0, 32, r).is_err());
    assert!(Scf::new(4, 5, 32, r).is_err());
    assert!(Scf::new(4, 1, 0, r).is_err());
    assert!(Scf::new(4, 1, 65, r).is_err());
    assert!(Scf::new(4, 1, 2, r).is_err()); // f must exceed log2(arity * bucket)
    assert!(Scf::new(4, 1, 3, r).is_ok());
    assert!(Scf::new(4, 1, 32, SegmentRule::Pow2AtMostLoad(1.5)).is_err());
    assert!(Scf::new(8, 4, 64, SegmentRule::FromNumItems).is_ok());
    let a = Scf::new(4, 1, 64, r).unwrap();
    assert_eq!(
        a.name(),
        "scf{arity=4,bucket=1,sizing=pow2_load(0.96),f=64}"
    );
    assert_eq!(
        Scf::new(3, 2, 10, SegmentRule::FromNumItems)
            .unwrap()
            .name(),
        "scf{arity=3,bucket=2,sizing=from_num_items,f=10}"
    );
}

#[test]
fn overfull_table_exhausts_the_reseed_budget() {
    // 256 keys in exactly 4 * 64 slots: load 1.0 cannot be reached
    let a = Scf::new(4, 1, 32, SegmentRule::Pow2AtMostLoad(1.0)).unwrap();
    let kv = store(256, 3);
    match a.encode(&kv, &codec(32, 3), &mut ctx(3)) {
        Err(Error::Build { what, attempts }) => {
            assert_eq!((what, attempts), ("scf insertion", MAX_ATTEMPTS));
        }
        other => panic!("expected Build, got {:?}", other.map(|_| ())),
    }
}

#[test]
fn reseeding_recovers_a_failed_attempt() {
    // load 0.9375 in 4 * 16 slots: some seeds fail the first attempt; find one that needs more
    let a = Scf::new(4, 1, 32, SegmentRule::Pow2AtMostLoad(0.95)).unwrap();
    let kv = store(60, 3);
    let c = codec(32, 3);
    let mut multi = 0;
    for seed in 0..200 {
        if let Ok(enc) = a.encode(&kv, &c, &mut ctx(seed)) {
            assert!(enc.report.attempts <= MAX_ATTEMPTS);
            if enc.report.attempts > 1 {
                multi += 1;
                // the successful attempt's database is correct
                for i in 0..60 {
                    let key = format!("key-{i}").into_bytes();
                    assert_eq!(
                        lookup(&a, &enc.public, &enc.db, &key),
                        Some(value_of(&kv, i))
                    );
                }
            }
        }
    }
    assert!(multi > 0, "no seed needed a reseed at load 0.94");
}

#[test]
fn corrupt_public_never_panics_and_never_decodes() {
    let a = Scf::new(4, 1, 32, SegmentRule::Pow2AtMostLoad(0.9)).unwrap();
    let kv = store(600, 4);
    let enc = a.encode(&kv, &codec(32, 4), &mut ctx(5)).unwrap();
    let good = enc.public.to_bytes();
    assert_eq!(ScfPublic::from_bytes(&good).unwrap(), enc.public);
    assert!(ScfPublic::from_bytes(&good[..63]).is_err());
    assert!(ScfPublic::from_bytes(&[good.as_slice(), &[0]].concat()).is_err());
    let mut parsed = 0;
    for byte in 0..good.len() {
        for bit in 0..8 {
            let mut bad = good.clone();
            bad[byte] ^= 1 << bit;
            let Ok(pp) = ScfPublic::from_bytes(&bad) else {
                continue;
            };
            parsed += 1;
            // geometry and locate are total on whatever parsed
            let g = a.geometry(&pp);
            assert_eq!(g.parts(), pp.arity() as usize);
            let mut out = Vec::new();
            for i in 0..50 {
                let key = format!("key-{i}").into_bytes();
                a.locate(&pp, &key, &mut out);
                assert_eq!(out.len(), a.probes());
                let cells: Option<Vec<&[u16]>> = out.iter().map(|p| enc.db.cell(p)).collect();
                // A flip inside the codec's value-length word can leave a self-consistent codec
                // (the width is a ceiling), which no adapter can tell from a real one; every other
                // change (f, kappa, width, arity, bucket, segment, seed) must not decode.
                let value_len_word = (4..8).contains(&byte);
                if let (Some(cells), false) = (cells, value_len_word) {
                    assert_eq!(a.decode(&pp, &key, &cells), None, "byte {byte} bit {bit}");
                }
            }
        }
    }
    assert!(parsed > 0);
    // a huge or non-power-of-two segment is rejected on the wire
    for seg in [0u64, 3, 1 << 31, 1 << 62, u64::MAX] {
        let mut bad = good.clone();
        bad[24..32].copy_from_slice(&seg.to_le_bytes());
        assert!(ScfPublic::from_bytes(&bad).is_err(), "segment {seg}");
    }
}

#[test]
fn decode_rejects_mismatched_configuration_and_ragged_cells() {
    let a = Scf::new(4, 1, 32, SegmentRule::Pow2AtMostLoad(0.9)).unwrap();
    let kv = store(400, 4);
    let enc = a.encode(&kv, &codec(32, 4), &mut ctx(6)).unwrap();
    let key = b"key-5".to_vec();
    assert!(lookup(&a, &enc.public, &enc.db, &key).is_some());
    for other in [
        Scf::new(3, 1, 32, SegmentRule::FromNumItems).unwrap(),
        Scf::new(4, 2, 32, SegmentRule::FromNumItems).unwrap(),
        Scf::new(4, 1, 31, SegmentRule::FromNumItems).unwrap(),
    ] {
        let mut out = Vec::new();
        other.locate(&enc.public, &key, &mut out);
        assert_eq!(out.len(), other.probes());
        assert!(out.iter().all(|p| p.pos == u64::MAX));
        let fake: Vec<Vec<u16>> = (0..other.probes()).map(|_| vec![0; 100]).collect();
        let cells: Vec<&[u16]> = fake.iter().map(Vec::as_slice).collect();
        assert_eq!(other.decode(&enc.public, &key, &cells), None);
    }
    // ragged cells and a wrong count
    let mut out = Vec::new();
    a.locate(&enc.public, &key, &mut out);
    let cells: Vec<&[u16]> = out.iter().map(|p| enc.db.cell(p).unwrap()).collect();
    assert!(a.decode(&enc.public, &key, &cells[..3]).is_none());
    let short: Vec<&[u16]> = cells.iter().map(|c| &c[1..]).collect();
    assert!(a.decode(&enc.public, &key, &short).is_none());
    // a key fetched with another key's cells is not its value
    assert_ne!(
        a.decode(&enc.public, b"key-6", &cells),
        Some(value_of(&kv, 6))
    );
}

#[test]
fn plan_matches_the_built_instance() {
    let c = codec(32, 5);
    for (arity, bucket) in [(4, 1), (3, 2), (4, 2)] {
        let a = Scf::new(arity, bucket, 32, SegmentRule::Pow2AtMostLoad(0.9)).unwrap();
        let kv = store(2000, 5);
        let enc = a.encode(&kv, &c, &mut ctx(9)).unwrap();
        let plan = a.plan(
            StoreShape {
                m: 2000,
                value_bytes: 5,
            },
            &c,
        );
        let g = a.geometry(&enc.public);
        assert_eq!(plan.d as usize, a.probes());
        assert_eq!(plan.parts, g.part_lens);
        assert_eq!(plan.cell_width, g.cell_width);
        assert_eq!(plan.seed_bytes, enc.public.payload_len() as u64);
        assert_eq!(
            (plan.map_bytes, plan.aux_bytes, plan.basis),
            (0, 0, PlanBasis::Model)
        );
        let built_e = (enc.db.total_cells() * u64::from(bucket)) as f64 / 2000.0;
        assert!((plan.expansion - built_e).abs() < 1e-12);
        assert_eq!(plan.bounds, a.bounds(&enc.public));
        assert_eq!(a.candidate_slots(&enc.public), (arity * bucket) as usize);
    }
}

use keyword_pir_core::PickDecode;

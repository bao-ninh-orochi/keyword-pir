//! Encode, then fetch the probed cells directly from the relaxed database and decode.
mod common;
use common::*;
use keyword_pir_core::*;
use keyword_pir_pla::{MAX_ATTEMPTS, PUBLIC_HEADER_BYTES, Pla, PlaPublic, SEGMENT_BYTES};

fn ctx(seed: u64) -> BuildCtx {
    BuildCtx::new(Seed::from_u64(seed))
}

#[test]
fn present_keys_decode_absent_keys_do_not() {
    for (eps, n) in [(4, 3000), (0, 500), (1, 800), (8, 2000), (4, 11), (4, 12)] {
        let a = Pla::new(eps, 32).unwrap();
        let kv = store(n, 5);
        let c = codec(32, 5);
        let enc = a.encode(&kv, &c, &mut ctx(1)).unwrap();
        let (pp, db) = (&enc.public, &enc.db);
        for i in 0..n {
            let key = format!("key-{i}").into_bytes();
            assert_eq!(
                lookup(&a, pp, db, &key),
                Some(value_of(&kv, i)),
                "{} key {i}",
                a.name()
            );
        }
        let hits = (0..2000)
            .filter(|&i| lookup(&a, pp, db, &absent(i)).is_some())
            .count();
        assert_eq!(hits, 0, "{}: absent keys decoded", a.name());
        // geometry (A3), U1 and W1 by hand: one part of n cells, probes a run of d cells
        let g = a.geometry(pp);
        assert_eq!(
            (g.part_lens.clone(), g.cell_width),
            (vec![n as u64], c.width())
        );
        assert_eq!(db.parts().len(), 1);
        assert_eq!(db.parts()[0].len(), n as u64);
        assert_eq!(
            a.window(pp),
            Window {
                segments: n as u64,
                tau: 1,
                d: 2 * eps + 3
            }
        );
        let mut out = Vec::new();
        for i in 0..200 {
            for key in [format!("key-{}", i % n).into_bytes(), absent(i)] {
                a.locate(pp, &key, &mut out);
                assert_eq!(out.len(), (2 * eps + 3) as usize);
                let s = out[0].pos;
                assert!(
                    out.iter()
                        .enumerate()
                        .all(|(k, p)| p.part == 0 && p.pos == s + k as u64)
                );
                assert!(s + u64::from(2 * eps + 3) <= n as u64);
            }
        }
        assert_eq!(a.part_len(pp, 0), n as u64);
        assert_eq!(a.part_len(pp, 1), 0);
        assert_eq!(a.codec(pp), c);
        assert_eq!(a.candidate_slots(pp), (2 * eps + 3) as usize);
    }
}

#[test]
fn fewer_than_d_keys_is_invalid_params() {
    let a = Pla::new(4, 32).unwrap();
    let c = codec(32, 4);
    for n in [0, 1, 10] {
        let e = a.encode(&store(n, 4), &c, &mut ctx(1)).err().unwrap();
        assert_eq!(e.kind(), ErrorKind::InvalidParams, "n = {n}");
    }
    assert!(a.encode(&store(11, 4), &c, &mut ctx(1)).is_ok());
}

#[test]
fn bad_inputs_are_errors() {
    let a = Pla::new(2, 32).unwrap();
    let c = codec(32, 4);
    let dup = DupKv(store(50, 4), 3);
    assert_eq!(
        a.encode(&dup, &c, &mut ctx(1)).err().unwrap().kind(),
        ErrorKind::InvalidParams
    );
    assert!(a.encode(&store(50, 5), &c, &mut ctx(1)).is_err());
    assert!(a.encode(&store(50, 4), &codec(33, 4), &mut ctx(1)).is_err());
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
    // the ceiling is checked before the duplicate-key set is allocated: a store with a repeated key is refused
    // for its size and no phase has run
    let mut tiny = BuildCtx::new(Seed::from_u64(1)).with_limits(Limits {
        max_buffer_words: 8,
    });
    assert_eq!(
        a.encode(&DupKv(store(100, 4), 3), &c, &mut tiny)
            .err()
            .unwrap()
            .kind(),
        ErrorKind::TooLarge
    );
    assert!(tiny.phases().is_empty(), "{:?}", tiny.phases());
    // the set alone can exceed the ceiling while the cells and rows fit: 100 keys take 800 words of set
    let mut tight = BuildCtx::new(Seed::from_u64(1)).with_limits(Limits {
        max_buffer_words: 700,
    });
    let err = a
        .encode(&DupKv(store(100, 4), 3), &c, &mut tight)
        .err()
        .unwrap();
    assert_eq!(err.kind(), ErrorKind::TooLarge, "{err}");
    assert!(tight.phases().is_empty(), "{:?}", tight.phases());
    assert!(Pla::new(4097, 32).is_err());
    assert!(Pla::new(4, 0).is_err());
    assert!(Pla::new(4, 65).is_err());
    assert_eq!(Pla::new(4, 64).unwrap().name(), "pla{eps=4,f=64}");
    assert_eq!(MAX_ATTEMPTS, 16);
}

#[test]
fn deterministic_per_seed_and_seed_hygiene() {
    let a = Pla::new(4, 32).unwrap();
    let kv = store(1500, 4);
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
    let master = Seed::from_u64(7);
    let bytes = e1.public.to_bytes();
    assert!(!bytes.windows(32).any(|w| w == master.as_bytes()));
    assert_eq!(bytes.len(), e1.public.encoded_len());
    // Public bytes: header 60 + 24 per segment (+ the 8-byte count framing on the wire)
    let segs = e1.public.num_segments();
    assert_eq!(
        e1.public.payload_len(),
        PUBLIC_HEADER_BYTES + SEGMENT_BYTES * segs
    );
    assert_eq!(bytes.len(), 68 + 24 * segs);
    assert_eq!(e1.public.map_bytes(), 24 * segs);
    assert_eq!(PlaPublic::from_bytes(&bytes).unwrap(), e1.public);
}

#[test]
fn corrupt_public_never_panics_and_never_decodes() {
    let a = Pla::new(4, 32).unwrap();
    let kv = store(700, 4);
    let enc = a.encode(&kv, &codec(32, 4), &mut ctx(5)).unwrap();
    let good = enc.public.to_bytes();
    assert!(PlaPublic::from_bytes(&good[..good.len() - 1]).is_err());
    assert!(PlaPublic::from_bytes(&[good.as_slice(), &[0]].concat()).is_err());
    let mut parsed = 0;
    for byte in 0..good.len() {
        for bit in 0..8 {
            let mut bad = good.clone();
            bad[byte] ^= 1 << bit;
            let Ok(pp) = PlaPublic::from_bytes(&bad) else {
                continue;
            };
            parsed += 1;
            let g = a.geometry(&pp);
            assert_eq!(g.parts(), 1);
            let mut out = Vec::new();
            for i in 0..20 {
                let key = format!("key-{i}").into_bytes();
                a.locate(&pp, &key, &mut out);
                assert_eq!(out.len(), a.probes());
                let cells: Option<Vec<&[u16]>> = out.iter().map(|p| enc.db.cell(p)).collect();
                // A flip of the codec's value-length word can leave a self-consistent codec
                // (the width is a ceiling); a changed segment slope or intercept merely moves the
                // window. Neither is a wrong value for a present key, so only the fields that
                // change decoding of every key are required to give None.
                let strict = byte < 4 || (8..16).contains(&byte) || (28..60).contains(&byte);
                if let (Some(cells), true) = (cells, strict) {
                    assert_eq!(a.decode(&pp, &key, &cells), None, "byte {byte} bit {bit}");
                }
            }
        }
    }
    assert!(parsed > 0);
    // n below the window, eps beyond the cap, unsorted segments and a lying count are wire errors
    let with = |at: usize, v: &[u8]| {
        let mut bad = good.clone();
        bad[at..at + v.len()].copy_from_slice(v);
        bad
    };
    assert!(PlaPublic::from_bytes(&with(16, &10u64.to_le_bytes())).is_err());
    assert!(PlaPublic::from_bytes(&with(24, &5000u32.to_le_bytes())).is_err());
    assert!(PlaPublic::from_bytes(&with(60, &u64::MAX.to_le_bytes())).is_err());
    assert!(PlaPublic::from_bytes(&with(60, &0u64.to_le_bytes())).is_err());
    // segments swapped
    let mut bad = good.clone();
    let (a0, a1) = (68, 68 + 24);
    let first: Vec<u8> = bad[a0..a0 + 24].to_vec();
    let second: Vec<u8> = bad[a1..a1 + 24].to_vec();
    bad[a0..a0 + 24].copy_from_slice(&second);
    bad[a1..a1 + 24].copy_from_slice(&first);
    assert!(PlaPublic::from_bytes(&bad).is_err());
    // a NaN slope
    let nan = with(68 + 8, &f64::NAN.to_bits().to_le_bytes());
    assert!(PlaPublic::from_bytes(&nan).is_err());
}

#[test]
fn decode_rejects_mismatched_configuration_and_ragged_cells() {
    let a = Pla::new(4, 32).unwrap();
    let kv = store(400, 4);
    let enc = a.encode(&kv, &codec(32, 4), &mut ctx(6)).unwrap();
    let key = b"key-5".to_vec();
    assert_eq!(
        lookup(&a, &enc.public, &enc.db, &key),
        Some(value_of(&kv, 5))
    );
    for other in [Pla::new(3, 32).unwrap(), Pla::new(4, 31).unwrap()] {
        let mut out = Vec::new();
        other.locate(&enc.public, &key, &mut out);
        assert_eq!(out.len(), other.probes());
        assert!(out.iter().all(|p| p.pos == u64::MAX));
        let fake: Vec<Vec<u16>> = (0..other.probes()).map(|_| vec![0; 8]).collect();
        let cells: Vec<&[u16]> = fake.iter().map(Vec::as_slice).collect();
        assert_eq!(other.decode(&enc.public, &key, &cells), None);
    }
    let mut out = Vec::new();
    a.locate(&enc.public, &key, &mut out);
    let cells: Vec<&[u16]> = out.iter().map(|p| enc.db.cell(p).unwrap()).collect();
    assert!(a.decode(&enc.public, &key, &cells[..10]).is_none());
    let short: Vec<&[u16]> = cells.iter().map(|c| &c[1..]).collect();
    assert!(a.decode(&enc.public, &key, &short).is_none());
    assert_ne!(
        a.decode(&enc.public, b"key-6", &cells),
        Some(value_of(&kv, 6))
    );
}

#[test]
fn plan_pins_and_matches_the_built_instance() {
    let c32 = codec(32, 5);
    let a = Pla::new(4, 32).unwrap();
    assert_eq!(a.window_size(), 11);
    let kv = store(5000, 5);
    let enc = a.encode(&kv, &c32, &mut ctx(9)).unwrap();
    let plan = a.plan(
        StoreShape {
            m: 5000,
            value_bytes: 5,
        },
        &c32,
    );
    let g = a.geometry(&enc.public);
    assert_eq!(
        (plan.d, plan.expansion, plan.basis),
        (11, 1.0, PlanBasis::Fitted)
    );
    assert_eq!(plan.parts, g.part_lens);
    assert_eq!(plan.cell_width, g.cell_width);
    assert_eq!(plan.seed_bytes, 60);
    assert_eq!(
        plan.window,
        Some(Window {
            segments: 5000,
            tau: 1,
            d: 11
        })
    );
    assert_eq!(plan.aux_bytes, 0);
    assert_eq!(plan.bounds, a.bounds(&enc.public));
    // the map model is within 10 percent of the learner at this size
    let built = enc.public.map_bytes() as f64;
    assert!(
        (plan.map_bytes as f64 - built).abs() / built < 0.1,
        "{} vs {built}",
        plan.map_bytes
    );
    // the paper point: m = 10^6, eps = 4 -> about 311 kB
    let c = PayloadCodec::new(64, 256, PlainSpace::pow2(9).unwrap()).unwrap();
    let p = Pla::new(4, 64).unwrap().plan(
        StoreShape {
            m: 1_000_000,
            value_bytes: 256,
        },
        &c,
    );
    assert_eq!(p.map_bytes, 12_970 * 24);
    assert_eq!(format!("{:.0}", p.map_bytes as f64 / 1000.0), "311");
    assert_eq!(
        (p.d, p.parts.clone(), p.cell_width),
        (11, vec![1_000_000], 235)
    );
    // map size shrinks ~ 1/eps^2
    let p8 = Pla::new(8, 64).unwrap().plan(
        StoreShape {
            m: 1_000_000,
            value_bytes: 256,
        },
        &c,
    );
    assert!(p8.map_bytes < p.map_bytes / 3);
}

#[test]
fn bounds_at_f64_and_f10() {
    let a = Pla::new(4, 64).unwrap();
    let c = PayloadCodec::new(64, 8, PlainSpace::pow2(9).unwrap()).unwrap();
    let p = a.plan(
        StoreShape {
            m: 1000,
            value_bytes: 8,
        },
        &c,
    );
    assert!((p.bounds.log2_xi.log2() - (11f64.log2() - 64.0)).abs() < 1e-9);
    assert!((p.bounds.log2_delta.log2() - (10f64.log2() - 64.0)).abs() < 1e-9);
    assert_eq!(p.bounds.basis, Basis::Derived);
    let a10 = Pla::new(4, 10).unwrap();
    let p10 = a10.plan(
        StoreShape {
            m: 1000,
            value_bytes: 8,
        },
        &c,
    );
    assert!((p10.bounds.log2_xi.log2().exp2() - 11.0 * 1026.0 / 1_048_576.0).abs() < 1e-12);
}

/// Absent keys decode with probability at most `xi_R` (stat; the testkit's A4 repeats this
/// with Clopper-Pearson). Fixed seed, six standard deviations of slack.
#[test]
fn absent_key_rate_stays_below_the_bound() {
    let a = Pla::new(4, 12).unwrap();
    let c = codec(12, 2);
    let kv = store(4000, 2);
    let enc = a.encode(&kv, &c, &mut ctx(11)).unwrap();
    let xi = a.bounds(&enc.public).log2_xi.log2().exp2();
    let n = 1usize << 16;
    let hits = (0..n)
        .filter(|&i| lookup(&a, &enc.public, &enc.db, &absent(i)).is_some())
        .count();
    let mean = n as f64 * xi;
    assert!(
        hits as f64 <= mean + 6.0 * mean.sqrt(),
        "{hits} hits, bound mean {mean}"
    );
    assert!(hits > 0);
}

/// Zeroing every fingerprint field makes decode return None (K1).
#[test]
fn zeroed_fingerprints_decode_to_none() {
    let a = Pla::new(3, 16).unwrap();
    let c = codec(16, 3);
    let kv = store(300, 3);
    let enc = a.encode(&kv, &c, &mut ctx(4)).unwrap();
    for i in 0..100 {
        let key = format!("key-{i}").into_bytes();
        let mut probes = Vec::new();
        a.locate(&enc.public, &key, &mut probes);
        let mut owned: Vec<Vec<u16>> = probes
            .iter()
            .map(|p| enc.db.cell(p).unwrap().to_vec())
            .collect();
        for cell in &mut owned {
            let mut v = vec![0u8; 3];
            c.value_into(cell, &mut v);
            c.encode(0, &v, cell).unwrap();
        }
        let cells: Vec<&[u16]> = owned.iter().map(Vec::as_slice).collect();
        assert_eq!(a.decode(&enc.public, &key, &cells), None);
    }
}

use keyword_pir_core::{PickDecode, Windowed};

/// Decoding picks the first matching cell of the window (K1): the branch-free selection of F-SEC-06 returns what
/// the first-match branch returned, also when later cells repeat the fingerprint.
#[test]
fn decode_returns_the_first_of_several_matching_cells() {
    let (eps, vb) = (2u32, 4usize);
    let a = Pla::new(eps, 32).unwrap();
    let c = codec(32, vb as u32);
    let kv = store(300, vb);
    let enc = a.encode(&kv, &c, &mut ctx(5)).unwrap();
    let w = c.width() as usize;
    let key = b"key-17".to_vec();
    let mut probes = Vec::new();
    a.locate(&enc.public, &key, &mut probes);
    let cells: Vec<Vec<u16>> = probes
        .iter()
        .map(|p| enc.db.cell(p).unwrap().to_vec())
        .collect();
    assert_eq!(cells.len(), (2 * eps + 3) as usize);
    let own = cells
        .iter()
        .find(|cell| {
            let mut v = vec![0u8; vb];
            c.value_into(cell, &mut v);
            v == value_of(&kv, 17)
        })
        .expect("the key is stored in its window");
    let fp = c.fingerprint(own);
    let decode = |owned: &[Vec<u16>]| {
        let refs: Vec<&[u16]> = owned.iter().map(Vec::as_slice).collect();
        a.decode(&enc.public, &key, &refs)
    };
    assert_eq!(decode(&cells), Some(value_of(&kv, 17)));
    // every cell gets the key's fingerprint and a distinct value: the first cell wins
    let mut all = cells.clone();
    for (i, cell) in all.iter_mut().enumerate() {
        c.encode(fp, &[u8::try_from(i + 1).unwrap(); 4], cell)
            .unwrap();
    }
    assert_eq!(decode(&all), Some(vec![1u8; vb]));
    // only the last cell matches
    let mut last = cells.clone();
    for cell in &mut last {
        c.encode(fp ^ 1, &[9u8; 4], cell).unwrap();
    }
    let l = last.len() - 1;
    c.encode(fp, &[7u8; 4], &mut last[l]).unwrap();
    assert_eq!(decode(&last), Some(vec![7u8; vb]));
    // no cell matches
    c.encode(fp ^ 1, &[9u8; 4], &mut last[l]).unwrap();
    assert_eq!(decode(&last), None);
    // a cell count other than the window size is refused
    assert_eq!(decode(&cells[..cells.len() - 1]), None);
    assert_eq!(all[0].len(), w);
}

/// #122: the cells and rows take half a word per `u16` cell element plus six words per sorted row, the duplicate set
/// eight words per key; each is checked alone (the set is freed before the rows are built). A ceiling of exactly the
/// larger builds; one word less is refused.
#[test]
fn the_ceiling_is_exact_in_words() {
    let a = Pla::new(4, 32).unwrap();
    let c = codec(32, 4);
    let kv = store(100, 4);
    let w = u64::from(c.width());
    let need = ((100 * w).div_ceil(2) + 6 * 100).max(8 * 100);
    let build = |max: u64| {
        a.encode(
            &kv,
            &c,
            &mut ctx(1).with_limits(Limits {
                max_buffer_words: max,
            }),
        )
    };
    assert!(build(need).is_ok());
    assert_eq!(
        build(need - 1).err().map(|e| e.kind()),
        Some(ErrorKind::TooLarge)
    );
}

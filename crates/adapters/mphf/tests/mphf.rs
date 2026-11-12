//! Phase-1 tests of `Mphf`: cells are fetched directly from the encoded `RelaxedDb`, with no PIR and no testkit
//! macros. Every test runs for both algorithms.
use keyword_pir_core::{
    Adapter, BuildCtx, ErrorKind, KvSource, Mergeable, Partite, PayloadCodec, PickDecode,
    PlainSpace, Probe, Seed, StoreShape, SumDecode, UnitWindowed, VecKv, Windowed, Wire,
};
use keyword_pir_mphf::{Mphf, MphfAlgo, MphfPublic};

const ALGOS: [MphfAlgo; 2] = [MphfAlgo::Phast, MphfAlgo::Fmph];

fn needs_all<
    A: Adapter + Partite + Windowed + UnitWindowed + PickDecode + SumDecode + Mergeable,
>() {
}

fn key(i: u64) -> Vec<u8> {
    format!("mphf-key-{i}").into_bytes()
}

fn value(i: u64, len: usize) -> Vec<u8> {
    (0..len)
        .map(|j| (i as u8).wrapping_mul(29).wrapping_add(j as u8))
        .collect()
}

fn store(m: u64, len: usize) -> VecKv {
    VecKv::new(len, (0..m).map(|i| (key(i), value(i, len))).collect()).unwrap()
}

fn codec(f: u32, len: u32, kappa: u32) -> PayloadCodec {
    PayloadCodec::new(f, len, PlainSpace::pow2(kappa).unwrap()).unwrap()
}

fn fetch(a: &Mphf, enc: &keyword_pir_core::Encoded<Mphf>, k: &[u8]) -> Option<Vec<u8>> {
    let mut probes = Vec::new();
    a.locate(&enc.public, k, &mut probes);
    assert_eq!(probes.len(), a.probes());
    let cell = enc.db.cell(&probes[0]).expect("probe inside the database");
    a.decode(&enc.public, k, &[cell])
}

fn build(a: &Mphf, m: u64, len: usize, f: u32, seed: u64) -> keyword_pir_core::Encoded<Mphf> {
    a.encode(
        &store(m, len),
        &codec(f, u32::try_from(len).unwrap(), 9),
        &mut BuildCtx::new(Seed::from_u64(seed)),
    )
    .unwrap()
}

#[test]
fn capabilities_compile() {
    needs_all::<Mphf>();
}

#[test]
fn present_keys_decode_absent_keys_do_not() {
    for algo in ALGOS {
        for (m, len) in [(2000u64, 8usize), (777, 1), (300, 33)] {
            let a = Mphf::new(algo, 64).unwrap();
            let enc = build(&a, m, len, 64, 7);
            let geo = a.geometry(&enc.public);
            assert_eq!(geo.part_lens, vec![m], "expansion is exactly 1");
            assert_eq!(enc.db.total_cells(), m);
            assert_eq!(geo.cell_width, codec(64, len as u32, 9).width());
            // The positions are a bijection onto [m].
            let mut seen = vec![false; m as usize];
            let mut probes = Vec::new();
            for i in 0..m {
                a.locate(&enc.public, &key(i), &mut probes);
                let p = probes[0].pos as usize;
                assert!(
                    !std::mem::replace(&mut seen[p], true),
                    "{algo:?}: collision"
                );
                assert_eq!(fetch(&a, &enc, &key(i)), Some(value(i, len)));
            }
            for i in 0..4000 {
                assert_eq!(fetch(&a, &enc, &key(5_000_000 + i)), None);
            }
        }
    }
}

#[test]
fn tiny_stores() {
    for algo in ALGOS {
        let a = Mphf::new(algo, 64).unwrap();
        for m in [1u64, 2, 3, 4, 7, 16, 31] {
            let enc = build(&a, m, 4, 64, 3);
            for i in 0..m {
                assert_eq!(
                    fetch(&a, &enc, &key(i)),
                    Some(value(i, 4)),
                    "{algo:?} m={m}"
                );
            }
            for i in 0..200 {
                assert_eq!(fetch(&a, &enc, &key(900 + i)), None);
            }
        }
        // An empty store has no function to build.
        let r = a.encode(
            &store(0, 4),
            &codec(64, 4, 9),
            &mut BuildCtx::new(Seed::from_u64(1)),
        );
        assert_eq!(r.err().map(|e| e.kind()), Some(ErrorKind::InvalidParams));
    }
}

#[test]
fn every_built_function_is_accepted_by_a_client() {
    // The server validates what it built, so the wire form of any encodable store decodes (tiny stores include
    // degenerate `ph` structures that the validator would otherwise reject).
    for algo in ALGOS {
        let a = Mphf::new(algo, 64).unwrap();
        for m in 1..=48u64 {
            for seed in 0..3 {
                let enc = build(&a, m, 2, 64, seed);
                let back = MphfPublic::from_bytes(&enc.public.to_bytes())
                    .unwrap_or_else(|e| panic!("{algo:?} m={m} seed={seed}: {e}"));
                assert_eq!(back, enc.public);
            }
        }
    }
}

#[test]
fn many_absent_keys_never_panic() {
    // A small PHast function has few levels; some absent digests fall through every one of them inside `ph`.
    // `locate` must still return a position inside [m].
    for algo in ALGOS {
        let a = Mphf::new(algo, 64).unwrap();
        for m in [5u64, 40, 400] {
            let enc = build(&a, m, 2, 64, 17);
            let mut probes = Vec::new();
            for i in 0..50_000u64 {
                a.locate(&enc.public, &key(10_000_000 + i), &mut probes);
                assert!(probes[0].pos < m);
            }
        }
    }
}

#[test]
fn duplicate_keys_are_rejected() {
    struct Dup;
    impl KvSource for Dup {
        fn len(&self) -> usize {
            4
        }
        fn value_len(&self) -> usize {
            2
        }
        fn key_into(&self, i: usize, out: &mut Vec<u8>) -> keyword_pir_core::Result<()> {
            out.clear();
            let id = if i == 3 { 1 } else { i };
            out.extend_from_slice(format!("k{id}").as_bytes());
            Ok(())
        }
        fn value_into(&self, _i: usize, out: &mut [u8]) -> keyword_pir_core::Result<()> {
            out.fill(7);
            Ok(())
        }
    }
    for algo in ALGOS {
        let a = Mphf::new(algo, 32).unwrap();
        let err = a
            .encode(
                &Dup,
                &codec(32, 2, 9),
                &mut BuildCtx::new(Seed::from_u64(1)),
            )
            .err()
            .expect("duplicate key");
        assert_eq!(err.kind(), ErrorKind::InvalidParams);
    }
}

#[test]
fn invalid_parameters_are_rejected() {
    for f in [0, 65] {
        assert_eq!(
            Mphf::phast(f).err().map(|e| e.kind()),
            Some(ErrorKind::InvalidParams)
        );
    }
    let a = Mphf::phast(32).unwrap();
    let r = a.encode(
        &store(3, 2),
        &codec(64, 2, 9),
        &mut BuildCtx::new(Seed::from_u64(1)),
    );
    assert_eq!(r.err().map(|e| e.kind()), Some(ErrorKind::InvalidParams));
}

#[test]
fn determinism_per_seed_and_thread_independence() {
    for algo in ALGOS {
        let a = Mphf::new(algo, 40).unwrap();
        let kv = store(5000, 6);
        let c = codec(40, 6, 9);
        let go = |seed: u64, threads: usize| {
            let mut ctx = BuildCtx::new(Seed::from_u64(seed)).with_threads(threads);
            let enc = a.encode(&kv, &c, &mut ctx).unwrap();
            (enc.db.parts()[0].as_slice().to_vec(), enc.public.to_bytes())
        };
        let one = go(11, 1);
        assert_eq!(one, go(11, 1), "{algo:?}: same seed, same bytes");
        assert_eq!(one, go(11, 4), "{algo:?}: threads = 1 and 4 agree");
        assert_ne!(one.1, go(12, 1).1, "another seed changes pp");
    }
}

#[test]
fn wire_roundtrip_positions_and_sizes() {
    for algo in ALGOS {
        let a = Mphf::new(algo, 64).unwrap();
        let enc = build(&a, 3000, 4, 64, 2);
        let bytes = enc.public.to_bytes();
        assert_eq!(bytes.len(), enc.public.encoded_len());
        assert_eq!(
            enc.public.payload_len(),
            57 + enc.public.map_bytes(),
            "payload = fixed part + serialized function"
        );
        assert_eq!(enc.public.encoded_len(), enc.public.payload_len() + 8);
        let back = MphfPublic::from_bytes(&bytes).unwrap();
        assert_eq!(back, enc.public);
        assert_eq!(back.algo(), algo);
        assert_eq!(back.m(), 3000);
        // The deserialized function agrees with the built one on members and on absent keys.
        let (mut p1, mut p2) = (Vec::new(), Vec::new());
        for i in (0..3000).chain(100_000..101_000) {
            a.locate(&enc.public, &key(i), &mut p1);
            a.locate(&back, &key(i), &mut p2);
            assert_eq!(p1, p2);
        }
        assert!(MphfPublic::from_bytes(&bytes[..bytes.len() - 1]).is_err());
        assert!(MphfPublic::from_bytes(&[bytes.as_slice(), &[0]].concat()).is_err());
        assert!(!bytes.windows(32).any(|w| w == Seed::from_u64(2).as_bytes()));
    }
}

#[test]
fn corrupt_public_never_panics() {
    // Every single-bit flip of the wire form of a small function, then truncations (ruling D90 (1)): decoding
    // either fails or yields a Public that every adapter method survives.
    let junk: Vec<u16> = (0..64u16).map(|x| x.wrapping_mul(37) % 512).collect();
    for algo in ALGOS {
        let a = Mphf::new(algo, 16).unwrap();
        let enc = build(&a, 64, 3, 16, 5);
        let bytes = enc.public.to_bytes();
        let mut accepted = 0usize;
        for bit in 0..bytes.len() * 8 {
            let mut b = bytes.clone();
            b[bit / 8] ^= 1 << (bit % 8);
            let Ok(pp) = MphfPublic::from_bytes(&b) else {
                continue;
            };
            accepted += 1;
            let geo = a.geometry(&pp);
            let _ = (geo.total_cells(), a.part_len(&pp, 0), a.part_len(&pp, 3));
            let _ = (
                a.bounds(&pp),
                a.window(&pp),
                a.candidate_slots(&pp),
                a.codec(&pp),
            );
            let mut probes: Vec<Probe> = Vec::new();
            for i in 0..40u64 {
                a.locate(&pp, &key(i), &mut probes);
                assert_eq!(probes.len(), 1);
                assert!(probes[0].pos < pp.m().max(1));
            }
            let w = geo.cell_width as usize;
            let cell: Vec<u16> = junk.iter().copied().cycle().take(w.min(1 << 16)).collect();
            let _ = a.decode(&pp, &key(3), &[cell.as_slice()]);
            let _ = a.decode(&pp, &key(3), &[&junk[..2]]);
            let _ = a.decode(&pp, &key(3), &[]);
            let _ = pp.to_bytes();
        }
        assert!(accepted > 0, "{algo:?}: some flips stay self-consistent");
        for n in 0..bytes.len() {
            assert!(MphfPublic::from_bytes(&bytes[..n]).is_err());
        }
        // Lying lengths and counts: a huge m, a huge byte count, an unknown algorithm.
        let mut lie = bytes.clone();
        lie[1 + 8 + 32 + 16..1 + 8 + 32 + 16 + 8].copy_from_slice(&u64::MAX.to_le_bytes());
        assert!(MphfPublic::from_bytes(&lie).is_err());
        let mut lie = bytes.clone();
        lie[0] = 9;
        assert!(MphfPublic::from_bytes(&lie).is_err());
        let mut lie = bytes.clone();
        lie[1..9].copy_from_slice(&0u64.to_le_bytes());
        assert!(MphfPublic::from_bytes(&lie).is_err());
    }
}

#[test]
fn sum_decode_and_merge_laws() {
    let a = Mphf::phast(64).unwrap();
    let enc = build(&a, 300, 4, 64, 9);
    let mut coef = [0u16; 1];
    a.coefficients(&enc.public, b"x", &mut coef);
    assert_eq!(coef, [1]);
    let mut probes = Vec::new();
    for i in 0..300 {
        let k = key(i);
        a.locate(&enc.public, &k, &mut probes);
        let cell = enc.db.cell(&probes[0]).unwrap();
        let mut merged = vec![0u16; cell.len()];
        a.merge(&enc.public, &[cell], &mut merged);
        assert_eq!(merged, cell);
        assert_eq!(
            a.check(&enc.public, &k, &merged),
            a.decode(&enc.public, &k, &[cell])
        );
    }
    assert!(!a.slot_aligned());
    assert_eq!(a.candidate_slots(&enc.public), 1);
    assert_eq!(a.check(&enc.public, &key(0), &[0u16; 2]), None);
}

#[test]
fn zero_fingerprints_decode_to_none() {
    let a = Mphf::phast(64).unwrap();
    let enc = build(&a, 300, 4, 64, 4);
    let c = codec(64, 4, 9);
    let mut probes = Vec::new();
    for i in 0..300 {
        let k = key(i);
        a.locate(&enc.public, &k, &mut probes);
        let mut cell = enc.db.cell(&probes[0]).unwrap().to_vec();
        let mut v = vec![0u8; 4];
        c.value_into(&cell, &mut v);
        c.encode(0, &v, &mut cell).unwrap();
        assert_eq!(a.decode(&enc.public, &k, &[cell.as_slice()]), None);
    }
}

#[test]
fn bounds_match_the_stated_formulas() {
    let a = Mphf::phast(20).unwrap();
    let enc = build(&a, 500, 2, 20, 6);
    let bd = a.bounds(&enc.public);
    assert_eq!(bd.log2_delta.log2(), f64::NEG_INFINITY);
    assert!((bd.log2_xi.log2() + 20.0).abs() < 1e-12);
}

#[test]
fn plan_matches_the_built_sizes() {
    for algo in ALGOS {
        for m in [2_000u64, 20_000] {
            let a = Mphf::new(algo, 64).unwrap();
            let c = codec(64, 8, 9);
            let enc = a
                .encode(&store(m, 8), &c, &mut BuildCtx::new(Seed::from_u64(21)))
                .unwrap();
            let plan = a.plan(StoreShape { m, value_bytes: 8 }, &c);
            let geo = a.geometry(&enc.public);
            assert_eq!((plan.d, plan.expansion), (1, 1.0));
            assert_eq!(plan.parts, geo.part_lens);
            assert_eq!(plan.cell_width, geo.cell_width);
            assert_eq!(plan.aux_bytes, 0);
            assert_eq!(plan.seed_bytes, 57);
            // The seed part is exact; the map part is modelled at 2.12 / 2.16 bits per key plus a header.
            let built = enc.public.map_bytes() as f64;
            let model = plan.map_bytes as f64;
            let bits = 8.0 * built / m as f64;
            eprintln!("{algo:?} m={m}: built {built} B = {bits:.3} bits/key, model {model} B");
            // Finite-size overhead (headers, small levels) lifts the small-m rate above the asymptotic 2.12 / 2.16
            // bits per key (2.76 at m = 2000, 2.24 at 5 * 10^4, 2.117 at 10^6 for PHast).
            assert!(
                built >= 0.9 * model && built <= 1.4 * model + 64.0,
                "{algo:?} m={m}: built {built}, model {model}"
            );
            assert_eq!(
                plan.seed_bytes + enc.public.map_bytes() as u64,
                enc.public.payload_len() as u64
            );
            assert_eq!(a.window(&enc.public), plan.window.unwrap());
        }
    }
}

#[test]
fn bits_per_key_at_test_scale() {
    // PHast about 2.12, FMPHGO about 2.16 (design 05 section 6, measured at 10^6 keys).
    for (algo, lo, hi) in [(MphfAlgo::Phast, 1.9, 2.4), (MphfAlgo::Fmph, 1.9, 2.5)] {
        let a = Mphf::new(algo, 64).unwrap();
        let enc = build(&a, 50_000, 2, 64, 1);
        let bits = 8.0 * enc.public.map_bytes() as f64 / 50_000.0;
        eprintln!(
            "{algo:?}: {bits:.4} bits/key, Public payload {} B",
            enc.public.payload_len()
        );
        assert!(bits > lo && bits < hi, "{algo:?}: {bits} bits/key");
        let metric = enc
            .report
            .metrics
            .iter()
            .find(|(n, _)| *n == "bits_per_key")
            .unwrap()
            .1;
        assert!((metric - bits).abs() < 1e-9);
    }
}

#[test]
fn name_and_accessors() {
    let a = Mphf::phast(64).unwrap();
    assert_eq!(a.name(), "mphf{algo=phast,f=64}");
    assert_eq!(Mphf::fmph(32).unwrap().name(), "mphf{algo=fmph,f=32}");
    assert_eq!(a.probes(), 1);
    assert_eq!(a.fingerprint_bits(), 64);
    assert_eq!(a.algo(), MphfAlgo::Phast);
    assert_eq!(MphfAlgo::default(), MphfAlgo::Phast);
}

/// `decode` takes exactly one cell (`probes() == 1`): two cells are `None`, even when the second is all zero or a
/// copy of the first (F-ADPB-06).
#[test]
fn decode_rejects_a_cell_count_other_than_one() {
    for algo in ALGOS {
        let a = Mphf::new(algo, 32).unwrap();
        let enc = build(&a, 500, 4, 32, 3);
        let k = key(17);
        let mut probes = Vec::new();
        a.locate(&enc.public, &k, &mut probes);
        let cell = enc.db.cell(&probes[0]).unwrap();
        assert_eq!(a.decode(&enc.public, &k, &[cell]), Some(value(17, 4)));
        let zeros = vec![0u16; cell.len()];
        assert_eq!(a.decode(&enc.public, &k, &[cell, cell]), None);
        assert_eq!(a.decode(&enc.public, &k, &[cell, &zeros]), None);
        assert_eq!(a.decode(&enc.public, &k, &[&zeros, cell]), None);
        assert_eq!(a.decode(&enc.public, &k, &[]), None);
    }
}

/// A value length that differs from the codec's is a `ShapeMismatch`, as in Scf, Pla, Bff and Ribbon (F-ADPB-13).
#[test]
fn value_length_mismatch_is_a_shape_mismatch() {
    for algo in ALGOS {
        let a = Mphf::new(algo, 32).unwrap();
        let err = a
            .encode(
                &store(10, 5),
                &codec(32, 4, 9),
                &mut BuildCtx::new(Seed::from_u64(1)),
            )
            .err()
            .unwrap();
        assert_eq!(err.kind(), ErrorKind::ShapeMismatch, "{err}");
    }
}

/// The ceiling is checked before the duplicate-key set is allocated: a store with a repeated key is refused for its
/// size, and no phase has run (F-ADPB-07).
#[test]
fn limits_are_checked_before_the_duplicate_set() {
    struct Dup;
    impl KvSource for Dup {
        fn len(&self) -> usize {
            100
        }
        fn value_len(&self) -> usize {
            1
        }
        fn key_into(&self, i: usize, out: &mut Vec<u8>) -> keyword_pir_core::Result<()> {
            out.clear();
            out.extend_from_slice(format!("k{}", i.min(98)).as_bytes());
            Ok(())
        }
        fn value_into(&self, _i: usize, out: &mut [u8]) -> keyword_pir_core::Result<()> {
            out.fill(7);
            Ok(())
        }
    }
    for algo in ALGOS {
        let a = Mphf::new(algo, 8).unwrap();
        assert_eq!(codec(8, 1, 9).width(), 2);
        // 100 keys of width 2: the cells take 200 elements, the duplicate set about 800 words
        for max in [8u64, 700] {
            let mut ctx = BuildCtx::new(Seed::from_u64(1)).with_limits(keyword_pir_core::Limits {
                max_buffer_words: max,
            });
            let err = a
                .encode(&Dup, &codec(8, 1, 9), &mut ctx)
                .err()
                .expect("refused");
            assert_eq!(err.kind(), ErrorKind::TooLarge, "max {max}: {err}");
            assert!(ctx.phases().is_empty(), "{:?}", ctx.phases());
        }
        // with room, the duplicate is what is reported
        let err = a
            .encode(&Dup, &codec(8, 1, 9), &mut BuildCtx::new(Seed::from_u64(1)))
            .err()
            .unwrap();
        assert_eq!(err.kind(), ErrorKind::InvalidParams);
    }
}

/// #122: the ceiling counts the `m * w` `u16` cells (two per word) plus the duplicate set (eight words per key), in
/// `u32` words. A ceiling of exactly that builds; one word less is refused before any phase runs.
#[test]
fn the_ceiling_is_exact_in_words() {
    for algo in ALGOS {
        let a = Mphf::new(algo, 8).unwrap();
        let c = codec(8, 4, 9);
        let kv = store(100, 4);
        let need = (100 * u64::from(c.width())).div_ceil(2) + 8 * 100;
        let build = |max: u64| {
            let mut ctx = BuildCtx::new(Seed::from_u64(1)).with_limits(keyword_pir_core::Limits {
                max_buffer_words: max,
            });
            let r = a.encode(&kv, &c, &mut ctx);
            (r.map(|_| ()), ctx.phases().len())
        };
        assert!(build(need).0.is_ok(), "{algo:?}");
        let (err, phases) = build(need - 1);
        assert_eq!(err.err().map(|e| e.kind()), Some(ErrorKind::TooLarge));
        assert_eq!(phases, 0, "refused before any phase");
    }
}

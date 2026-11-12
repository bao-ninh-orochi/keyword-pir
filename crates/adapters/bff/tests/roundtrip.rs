//! The BFF adapter end to end without a PIR: encode, locate, fetch the cells directly from the
//! `RelaxedDb`, decode. Present keys decode to their value, absent keys to `None`; the merge of
//! the probed cells equals the record.
use keyword_pir_bff::{Bff, BffGeometry, BffPublic};
use keyword_pir_core::{
    Adapter, BuildCtx, ErrorKind, KvSource, Limits, Mergeable, PayloadCodec, PlainSpace, Probe,
    RelaxedDb, Seed, StoreShape, SumDecode, VecKv, Windowed, Wire,
};

fn kv(m: u64, value_bytes: usize) -> VecKv {
    let pairs = (0..m)
        .map(|i| {
            let value: Vec<u8> = (0..value_bytes)
                .map(|j| u8::try_from((i * 131 + j as u64 * 17 + 5) % 256).unwrap())
                .collect();
            (i.to_le_bytes().to_vec(), value)
        })
        .collect();
    VecKv::new(value_bytes, pairs).unwrap()
}

fn codec(f: u32, value_bytes: usize) -> PayloadCodec {
    PayloadCodec::new(
        f,
        u32::try_from(value_bytes).unwrap(),
        PlainSpace::pow2(9).unwrap(),
    )
    .unwrap()
}

fn fetch<'a>(db: &'a RelaxedDb, probes: &[Probe]) -> Vec<&'a [u16]> {
    probes
        .iter()
        .map(|p| db.cell(p).expect("probe in range"))
        .collect()
}

fn lookup(a: &Bff, pp: &BffPublic, db: &RelaxedDb, key: &[u8]) -> Option<Vec<u8>> {
    let mut probes = Vec::new();
    a.locate(pp, key, &mut probes);
    a.decode(pp, key, &fetch(db, &probes))
}

#[test]
fn every_key_retrieves_its_value_for_both_arities_and_widths() {
    // w = 1 needs f + 8 l <= 9 bits; w = 36 is f = 32, l = 36.
    for arity in [3u32, 4] {
        for &m in &[64u64, 1_000, 20_000] {
            for &(f, vb) in &[(1u32, 1usize), (32, 36)] {
                let a = Bff::new(arity, f).unwrap();
                let c = codec(f, vb);
                let w = c.width();
                assert!(w == 1 || w == 36, "w = {w}");
                let store = kv(m, vb);
                let mut ctx = BuildCtx::new(Seed::from_u64(m * 1000 + u64::from(f)));
                let enc = a.encode(&store, &c, &mut ctx).unwrap();
                assert_eq!(
                    ctx.phases().iter().filter(|p| p.name == "peel").count(),
                    enc.report.attempts as usize
                );
                let mut key = Vec::new();
                for i in 0..store.len() {
                    store.key_into(i, &mut key).unwrap();
                    let got = lookup(&a, &enc.public, &enc.db, &key);
                    assert_eq!(
                        got.as_deref(),
                        store.get(&key),
                        "arity {arity} m {m} w {w} key {i}"
                    );
                }
            }
        }
    }
}

#[test]
fn absent_keys_decode_to_bottom() {
    let a = Bff::new(3, 32).unwrap();
    let c = codec(32, 8);
    let enc = a
        .encode(&kv(500, 8), &c, &mut BuildCtx::new(Seed::from_u64(1)))
        .unwrap();
    for i in 500u64..2_500 {
        assert_eq!(
            lookup(&a, &enc.public, &enc.db, &i.to_le_bytes()),
            None,
            "absent {i}"
        );
    }
}

#[test]
fn merge_of_the_probed_cells_is_the_record_and_check_is_a_fingerprint_compare() {
    let a = Bff::new(4, 24).unwrap();
    let c = codec(24, 8);
    let store = kv(300, 8);
    let enc = a
        .encode(&store, &c, &mut BuildCtx::new(Seed::from_u64(2)))
        .unwrap();
    let mut probes = Vec::new();
    let mut merged = vec![0u16; c.width() as usize];
    for i in 0u64..300 {
        let key = i.to_le_bytes();
        a.locate(&enc.public, &key, &mut probes);
        let cells = fetch(&enc.db, &probes);
        a.merge(&enc.public, &cells, &mut merged);
        assert_eq!(
            a.check(&enc.public, &key, &merged).as_deref(),
            store.get(&key)
        );
        // Every coefficient is 1.
        let mut coef = vec![0u16; 4];
        a.coefficients(&enc.public, &key, &mut coef);
        assert_eq!(coef, [1, 1, 1, 1]);
        // A flipped fingerprint bit is rejected.
        let mut bad = merged.clone();
        bad[0] ^= 1;
        assert_eq!(a.check(&enc.public, &key, &bad), None);
    }
    assert!(!a.slot_aligned());
}

#[test]
fn locate_gives_one_probe_per_consecutive_segment() {
    for arity in [3u32, 4] {
        let a = Bff::new(arity, 32).unwrap();
        let enc = a
            .encode(
                &kv(2_000, 8),
                &codec(32, 8),
                &mut BuildCtx::new(Seed::from_u64(3)),
            )
            .unwrap();
        let w = a.window(&enc.public);
        assert_eq!((w.d, w.tau), (arity, u64::from(enc.public.segment_len)));
        assert_eq!(w.segments, u64::from(enc.public.segment_count + arity - 1));
        assert_eq!(a.geometry(&enc.public).part_lens, vec![w.segments * w.tau]);
        let mut probes = Vec::new();
        for i in 0u64..500 {
            a.locate(&enc.public, &i.to_le_bytes(), &mut probes);
            assert_eq!(probes.len(), arity as usize);
            let segs: Vec<u64> = probes.iter().map(|p| p.pos / w.tau).collect();
            for j in 1..segs.len() {
                assert_eq!(segs[j], segs[j - 1] + 1, "consecutive segments, key {i}");
            }
            assert!(
                probes
                    .iter()
                    .all(|p| p.part == 0 && p.pos < w.segments * w.tau)
            );
        }
    }
}

#[test]
fn public_is_60_bytes_and_stores_the_geometry_not_m() {
    let a = Bff::new(3, 32).unwrap();
    let enc = a
        .encode(
            &kv(1_000, 8),
            &codec(32, 8),
            &mut BuildCtx::new(Seed::from_u64(4)),
        )
        .unwrap();
    let bytes = enc.public.to_bytes();
    assert_eq!(
        (
            bytes.len(),
            enc.public.payload_len(),
            enc.public.encoded_len()
        ),
        (60, 60, 60)
    );
    assert_eq!(BffPublic::from_bytes(&bytes).unwrap(), enc.public);
    assert!(BffPublic::from_bytes(&bytes[..59]).is_err());
    let g = BffGeometry::for_keys(3, 1_000).unwrap();
    assert_eq!(
        (enc.public.segment_len, enc.public.segment_count),
        (g.segment_len(), g.segment_count())
    );
    assert_eq!(enc.public.geometry().unwrap(), g);
}

#[test]
fn a_mismatched_or_malformed_public_decodes_to_none_and_never_panics() {
    let a = Bff::new(3, 32).unwrap();
    let enc = a
        .encode(
            &kv(200, 8),
            &codec(32, 8),
            &mut BuildCtx::new(Seed::from_u64(5)),
        )
        .unwrap();
    let mut probes = Vec::new();
    a.locate(&enc.public, b"k", &mut probes);
    let cells = fetch(&enc.db, &probes);
    for mutate in [
        |p: &mut BffPublic| p.arity = 4,
        |p: &mut BffPublic| p.segment_len = 6,
        |p: &mut BffPublic| p.segment_len = 0,
        |p: &mut BffPublic| p.segment_count = 0,
        |p: &mut BffPublic| p.segment_len = 1 << 31,
    ] {
        let mut bad = enc.public.clone();
        mutate(&mut bad);
        a.locate(&bad, b"k", &mut probes);
        assert_eq!(probes.len(), 3);
        assert_eq!(a.decode(&bad, b"k", &cells), None);
        let _ = a.geometry(&bad);
        let _ = a.window(&bad);
        let _ = a.part_len(&bad, 0);
    }
    assert_eq!(a.decode(&enc.public, b"k", &cells[..2]), None);
    assert_eq!(a.check(&enc.public, b"k", &[0; 2]), None);
}

#[test]
fn encode_is_a_pure_function_of_seed_and_data() {
    let a = Bff::new(3, 32).unwrap();
    let c = codec(32, 8);
    let store = kv(500, 8);
    let run = |seed: u64, threads: usize| {
        a.encode(
            &store,
            &c,
            &mut BuildCtx::new(Seed::from_u64(seed)).with_threads(threads),
        )
        .unwrap()
    };
    let (x, y, z, t) = (run(7, 1), run(7, 1), run(8, 1), run(7, 4));
    assert_eq!(x.db, y.db);
    assert_eq!(x.public, y.public);
    assert_ne!(x.public.seed, z.public.seed);
    assert_eq!(x.db, t.db);
}

#[test]
fn encode_rejects_bad_inputs() {
    let a = Bff::new(3, 32).unwrap();
    let c = codec(32, 8);
    let ctx = || BuildCtx::new(Seed::from_u64(9));
    let empty = VecKv::new(8, vec![]).unwrap();
    assert_eq!(
        a.encode(&empty, &c, &mut ctx()).err().unwrap().kind(),
        ErrorKind::InvalidParams
    );

    struct Dup;
    impl KvSource for Dup {
        fn len(&self) -> usize {
            4
        }
        fn value_len(&self) -> usize {
            8
        }
        fn key_into(&self, i: usize, out: &mut Vec<u8>) -> keyword_pir_core::Result<()> {
            out.clear();
            out.push(if i == 3 { 1 } else { u8::try_from(i).unwrap() });
            Ok(())
        }
        fn value_into(&self, _: usize, out: &mut [u8]) -> keyword_pir_core::Result<()> {
            out.fill(2);
            Ok(())
        }
    }
    let err = a.encode(&Dup, &c, &mut ctx()).err().unwrap();
    assert_eq!(err.kind(), ErrorKind::InvalidParams);
    assert!(
        err.to_string()
            .contains("duplicate key at positions 1 and 3"),
        "{err}"
    );

    let short = codec(32, 4);
    assert_eq!(
        a.encode(&kv(10, 8), &short, &mut ctx())
            .err()
            .unwrap()
            .kind(),
        ErrorKind::ShapeMismatch
    );
    assert_eq!(
        a.encode(&kv(10, 8), &codec(16, 8), &mut ctx())
            .err()
            .unwrap()
            .kind(),
        ErrorKind::InvalidParams
    );
    // Zero attempts is a configuration error at construction, not a build failure.
    let e = Bff::new(3, 32).unwrap().with_max_attempts(0).err().unwrap();
    assert_eq!(e.kind(), ErrorKind::InvalidParams);
    // One attempt is accepted; the first seed builds a small store.
    let one = Bff::new(3, 32).unwrap().with_max_attempts(1).unwrap();
    assert!(one.encode(&kv(300, 8), &c, &mut ctx()).is_ok());
    // The cells are refused before allocating when they would exceed the limits.
    let mut tight = ctx().with_limits(Limits {
        max_buffer_words: 10,
    });
    assert_eq!(
        a.encode(&kv(300, 8), &c, &mut tight).err().unwrap().kind(),
        ErrorKind::TooLarge
    );
    // Bad configuration.
    assert!(Bff::new(5, 32).is_err() && Bff::new(3, 0).is_err() && Bff::new(3, 65).is_err());
}

#[test]
fn plan_matches_the_geometry_formulas() {
    let c = PayloadCodec::new(64, 256, PlainSpace::pow2(9).unwrap()).unwrap();
    let shape = StoreShape {
        m: 1_000_000,
        value_bytes: 256,
    };
    let a3 = Bff::new(3, 64).unwrap().plan(shape, &c);
    assert_eq!((a3.d, a3.parts.clone()), (3, vec![1_130_496]));
    assert!((a3.expansion - 1.1305).abs() < 1e-3);
    let w3 = a3.window.unwrap();
    assert_eq!((w3.segments, w3.tau, w3.d), (138, 8_192, 3));
    let a4 = Bff::new(4, 64).unwrap().plan(shape, &c);
    assert_eq!((a4.d, a4.parts.clone()), (4, vec![1_077_248]));
    assert!((a4.expansion - 1.0772).abs() < 1e-3);
    let w4 = a4.window.unwrap();
    assert_eq!((w4.segments, w4.tau, w4.d), (263, 4_096, 4));
    assert_eq!((a3.seed_bytes, a3.map_bytes, a3.aux_bytes), (60, 0, 0));
    assert_eq!(a3.cell_width, 235);
    // A count beyond what the geometry can address is an unbounded plan, not a wrong one.
    let huge = Bff::new(3, 64).unwrap().plan(
        StoreShape {
            m: 1 << 40,
            value_bytes: 256,
        },
        &c,
    );
    assert!(huge.expansion.is_infinite());
}

#[test]
fn bounds_are_derived_delta_zero_xi_two_to_minus_f() {
    let a = Bff::new(3, 24).unwrap();
    let enc = a
        .encode(
            &kv(100, 8),
            &codec(24, 8),
            &mut BuildCtx::new(Seed::from_u64(10)),
        )
        .unwrap();
    let b = a.bounds(&enc.public);
    assert_eq!(b.log2_delta, keyword_pir_core::Log2Prob::ZERO);
    assert_eq!(b.log2_xi.log2(), -24.0);
}

#[test]
fn reseed_is_reached() {
    // Found by searching `Seed::from_u64(0..2000)` at m = 8, arity 3, w = 1 (f = 1, one value
    // byte, kappa = 9): seed 100 fails to peel on attempt 0 and succeeds on attempt 1. The pin
    // depends on the hash labels (`bff/positions`, `bff/attempt`) and the geometry; if it moves,
    // re-run the search, do not edit the seed to make the test pass.
    let pairs: Vec<(Vec<u8>, Vec<u8>)> = (0..8u64)
        .map(|i| {
            (
                i.to_le_bytes().to_vec(),
                vec![u8::try_from(i * 7 % 200).unwrap()],
            )
        })
        .collect();
    let store = VecKv::new(1, pairs).unwrap();
    let c = codec(1, 1);
    assert_eq!(c.width(), 1);
    let ctx = || BuildCtx::new(Seed::from_u64(100));

    let one = Bff::new(3, 1).unwrap().with_max_attempts(1).unwrap();
    let e = one
        .encode(&store, &c, &mut ctx())
        .err()
        .expect("attempt 0 fails to peel");
    assert_eq!(e.kind(), ErrorKind::Build);
    assert!(
        e.to_string().contains("bff peeling") || e.to_string().contains("after 1 attempts"),
        "{e}"
    );

    let a = Bff::new(3, 1).unwrap();
    let enc = a.encode(&store, &c, &mut ctx()).unwrap();
    assert_eq!(
        enc.report.attempts, 2,
        "the same seed succeeds once reseeding may continue"
    );
    // The winning seed is the attempt-1 seed, and the filter built after a reseed still decodes.
    assert_eq!(
        enc.public.seed,
        *Seed::from_u64(100)
            .derive_indexed("bff/attempt", 1)
            .as_bytes()
    );
    let mut key = Vec::new();
    for i in 0..store.len() {
        store.key_into(i, &mut key).unwrap();
        // f = 1: a present key always decodes to its value.
        assert_eq!(
            lookup(&a, &enc.public, &enc.db, &key).as_deref(),
            store.get(&key),
            "key {i}"
        );
    }
}

#[test]
fn a_public_with_another_fingerprint_width_decodes_and_checks_to_none() {
    let a = Bff::new(3, 32).unwrap();
    let enc = a
        .encode(
            &kv(500, 8),
            &codec(32, 8),
            &mut BuildCtx::new(Seed::from_u64(4)),
        )
        .unwrap();
    let key = 7u64.to_le_bytes();
    assert!(lookup(&a, &enc.public, &enc.db, &key).is_some());
    // f = 31 keeps the cell width (96 bits over 9-bit cells), so only the f check can refuse it.
    let other = codec(31, 8);
    assert_eq!(other.width(), enc.public.codec.width());
    let mut bad = enc.public.clone();
    bad.codec = other;
    assert_eq!(lookup(&a, &bad, &enc.db, &key), None);
    let merged = vec![0u16; bad.codec.width() as usize];
    assert_eq!(a.check(&bad, &key, &merged), None);
}

#[test]
fn check_compares_all_64_fingerprint_bits() {
    // f = 64 is the production width: a flip in the high half must be rejected, not only one in the low 32.
    let kappa = 9u32;
    let a = Bff::new(3, 64).unwrap();
    let c = codec(64, 8);
    let store = kv(200, 8);
    let enc = a
        .encode(&store, &c, &mut BuildCtx::new(Seed::from_u64(4)))
        .unwrap();
    let mut probes = Vec::new();
    let mut merged = vec![0u16; c.width() as usize];
    for i in [0u64, 7, 99, 199] {
        let key = i.to_le_bytes();
        a.locate(&enc.public, &key, &mut probes);
        a.merge(&enc.public, &fetch(&enc.db, &probes), &mut merged);
        assert_eq!(
            a.check(&enc.public, &key, &merged).as_deref(),
            store.get(&key),
            "control, key {i}"
        );
        for bit in [0u32, 31, 32, 40, 63] {
            let mut bad = merged.clone();
            bad[(bit / kappa) as usize] ^= 1 << (bit % kappa);
            assert_eq!(
                a.check(&enc.public, &key, &bad),
                None,
                "fingerprint bit {bit} of key {i}"
            );
        }
    }
}

/// #55: a `pp` of another arity is refused everywhere: `check` returns `None`, and the geometry and
/// part length are empty (as `locate`, `decode` and `window` already were).
#[test]
fn a_public_of_another_arity_is_refused_by_check_geometry_and_part_len() {
    let a = Bff::new(3, 32).unwrap();
    let c = codec(32, 8);
    let store = kv(200, 8);
    let enc = a
        .encode(&store, &c, &mut BuildCtx::new(Seed::from_u64(4)))
        .unwrap();
    let key = 7u64.to_le_bytes();
    let mut probes = Vec::new();
    let mut merged = vec![0u16; c.width() as usize];
    a.locate(&enc.public, &key, &mut probes);
    a.merge(&enc.public, &fetch(&enc.db, &probes), &mut merged);
    assert_eq!(
        a.check(&enc.public, &key, &merged).as_deref(),
        store.get(&key),
        "control"
    );
    assert!(a.geometry(&enc.public).part_lens[0] > 0);

    let mut bad = enc.public.clone();
    bad.arity = 4;
    assert_eq!(a.check(&bad, &key, &merged), None);
    assert_eq!(a.geometry(&bad).part_lens, vec![0]);
    assert_eq!(a.part_len(&bad, 0), 0);
    assert_eq!(a.window(&bad).segments, 0);
}

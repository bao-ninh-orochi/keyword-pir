//! Phase-1 tests of `HashBins`: cells are fetched directly from the encoded `RelaxedDb`, with no PIR and no
//! testkit macros.
use keyword_pir_bins::{BinsPublic, HashBins};
use keyword_pir_core::ct::ct_eq_u64_mask;
use keyword_pir_core::{
    Adapter, BuildCtx, ErrorKind, KvSource, Mergeable, Partite, PayloadCodec, PickDecode,
    PlainSpace, Probe, Seed, StoreShape, SumDecode, UnitWindowed, VecKv, Windowed, Wire,
};

fn needs_all<
    A: Adapter + Partite + Windowed + UnitWindowed + PickDecode + SumDecode + Mergeable,
>() {
}

fn key(i: u64) -> Vec<u8> {
    format!("bins-key-{i}").into_bytes()
}

fn value(i: u64, len: usize) -> Vec<u8> {
    (0..len)
        .map(|j| (i as u8).wrapping_mul(31).wrapping_add(j as u8))
        .collect()
}

fn store(m: u64, len: usize) -> VecKv {
    VecKv::new(len, (0..m).map(|i| (key(i), value(i, len))).collect()).unwrap()
}

fn codec(f: u32, len: u32, kappa: u32) -> PayloadCodec {
    PayloadCodec::new(f, len, PlainSpace::pow2(kappa).unwrap()).unwrap()
}

fn fetch(a: &HashBins, enc: &keyword_pir_core::Encoded<HashBins>, k: &[u8]) -> Option<Vec<u8>> {
    let mut probes = Vec::new();
    a.locate(&enc.public, k, &mut probes);
    assert_eq!(probes.len(), a.probes());
    let cell = enc.db.cell(&probes[0]).expect("probe inside the database");
    a.decode(&enc.public, k, &[cell])
}

#[test]
fn capabilities_compile() {
    needs_all::<HashBins>();
}

#[test]
fn present_keys_decode_and_absent_keys_do_not() {
    for (kappa, len, lam) in [
        (9u32, 8usize, 8.0f64),
        (8, 17, 3.5),
        (9, 1, 1.0),
        (9, 32, 40.0),
    ] {
        let a = HashBins::new(lam, 64).unwrap();
        let kv = store(2000, len);
        let c = codec(64, u32::try_from(len).unwrap(), kappa);
        let enc = a
            .encode(&kv, &c, &mut BuildCtx::new(Seed::from_u64(7)))
            .unwrap();
        let geo = a.geometry(&enc.public);
        assert_eq!(geo.parts(), 1);
        assert_eq!(geo.part_lens[0], a.n_bins(2000));
        assert_eq!(
            geo.cell_width,
            enc.public.b_max() * c.width(),
            "cell = b_max slots"
        );
        assert_eq!(enc.db.parts()[0].width(), geo.cell_width);
        assert_eq!(enc.db.total_cells(), geo.total_cells());
        for i in 0..2000 {
            assert_eq!(fetch(&a, &enc, &key(i)), Some(value(i, len)), "key {i}");
        }
        // f = 64: an absent key is accepted with probability <= b_max 2^-64.
        for i in 0..4000 {
            assert_eq!(fetch(&a, &enc, &key(1_000_000 + i)), None);
        }
    }
}

#[test]
fn small_stores_and_empty_store() {
    let a = HashBins::new(4.0, 64).unwrap();
    for m in [0u64, 1, 2, 3, 5] {
        let kv = store(m, 4);
        let c = codec(64, 4, 9);
        let enc = a
            .encode(&kv, &c, &mut BuildCtx::new(Seed::from_u64(1)))
            .unwrap();
        assert!(enc.public.n_bins() >= 1 && enc.public.b_max() >= 1);
        for i in 0..m {
            assert_eq!(fetch(&a, &enc, &key(i)), Some(value(i, 4)));
        }
        assert_eq!(fetch(&a, &enc, b"absent"), None);
    }
}

#[test]
fn every_bin_is_padded_to_the_maximum_load() {
    let a = HashBins::new(6.0, 64).unwrap();
    let kv = store(1500, 4);
    let c = codec(64, 4, 9);
    let enc = a
        .encode(&kv, &c, &mut BuildCtx::new(Seed::from_u64(3)))
        .unwrap();
    let pp = &enc.public;
    let (w, b) = (c.width() as usize, pp.b_max() as usize);
    // Count occupied slots: non-zero fingerprint (f = 64: a stored fingerprint is zero with probability 2^-64).
    let mut occupied = 0usize;
    let mut max_in_bin = 0usize;
    let arr = &enc.db.parts()[0];
    for p in 0..pp.n_bins() {
        let cell = arr.cell(p).unwrap();
        assert_eq!(cell.len(), w * b);
        let n = cell
            .chunks_exact(w)
            .filter(|s| c.fingerprint(s) != 0)
            .count();
        occupied += n;
        max_in_bin = max_in_bin.max(n);
        // Occupied slots come first, padding last.
        let first_empty = cell
            .chunks_exact(w)
            .position(|s| c.fingerprint(s) == 0)
            .unwrap_or(b);
        assert_eq!(first_empty, n);
    }
    assert_eq!(occupied, 1500);
    assert_eq!(max_in_bin, b, "b_max is the largest load");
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
    let a = HashBins::new(2.0, 32).unwrap();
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

#[test]
fn invalid_parameters_are_rejected() {
    for lam in [0.0, -1.0, f64::NAN, f64::INFINITY, 2.0e9] {
        assert_eq!(
            HashBins::new(lam, 64).err().map(|e| e.kind()),
            Some(ErrorKind::InvalidParams)
        );
    }
    for f in [0, 65] {
        assert_eq!(
            HashBins::new(4.0, f).err().map(|e| e.kind()),
            Some(ErrorKind::InvalidParams)
        );
    }
    // A codec that disagrees with the adapter's f is refused.
    let a = HashBins::new(4.0, 32).unwrap();
    let r = a.encode(
        &store(3, 2),
        &codec(64, 2, 9),
        &mut BuildCtx::new(Seed::from_u64(1)),
    );
    assert_eq!(r.err().map(|e| e.kind()), Some(ErrorKind::InvalidParams));
}

#[test]
fn determinism_per_seed_and_thread_independence() {
    let a = HashBins::new(5.0, 40).unwrap();
    let kv = store(3000, 6);
    let c = codec(40, 6, 9);
    let build = |seed: u64, threads: usize| {
        let mut ctx = BuildCtx::new(Seed::from_u64(seed)).with_threads(threads);
        let enc = a.encode(&kv, &c, &mut ctx).unwrap();
        (enc.db.parts()[0].as_slice().to_vec(), enc.public.to_bytes())
    };
    let one = build(11, 1);
    assert_eq!(one, build(11, 1), "same seed, same bytes");
    assert_eq!(one, build(11, 4), "threads = 1 and threads = 4 agree");
    assert_ne!(one.1, build(12, 1).1, "another seed changes pp");
    assert_ne!(one.0, build(12, 1).0, "another seed changes the cells");
}

#[test]
fn wire_roundtrip_and_sizes() {
    let a = HashBins::new(8.0, 64).unwrap();
    let kv = store(500, 4);
    let c = codec(64, 4, 9);
    let enc = a
        .encode(&kv, &c, &mut BuildCtx::new(Seed::from_u64(2)))
        .unwrap();
    let bytes = enc.public.to_bytes();
    assert_eq!(bytes.len(), 60);
    assert_eq!(enc.public.payload_len(), 60);
    assert_eq!(enc.public.encoded_len(), 60);
    let back = BinsPublic::from_bytes(&bytes).unwrap();
    assert_eq!(back, enc.public);
    assert_eq!(a.codec(&back), c);
    assert!(BinsPublic::from_bytes(&bytes[..59]).is_err());
    assert!(BinsPublic::from_bytes(&[bytes.as_slice(), &[0]].concat()).is_err());
    // The public seed is derived, never the master seed.
    assert!(!bytes.windows(32).any(|w| w == Seed::from_u64(2).as_bytes()));
}

#[test]
fn corrupt_public_never_panics() {
    let a = HashBins::new(4.0, 16).unwrap();
    let kv = store(100, 3);
    let c = codec(16, 3, 9);
    let enc = a
        .encode(&kv, &c, &mut BuildCtx::new(Seed::from_u64(5)))
        .unwrap();
    let bytes = enc.public.to_bytes();
    let probe_key = key(7);
    let junk: Vec<u16> = (0..4096u16).map(|x| x % 512).collect();
    let mut accepted = 0;
    for bit in 0..bytes.len() * 8 {
        let mut b = bytes.clone();
        b[bit / 8] ^= 1 << (bit % 8);
        let Ok(pp) = BinsPublic::from_bytes(&b) else {
            continue;
        };
        accepted += 1;
        let geo = a.geometry(&pp);
        let _ = (geo.total_cells(), a.part_len(&pp, 0), a.part_len(&pp, 9));
        let mut probes = Vec::new();
        a.locate(&pp, &probe_key, &mut probes);
        assert_eq!(probes.len(), 1);
        let _ = (a.bounds(&pp), a.window(&pp), a.candidate_slots(&pp));
        let _ = a.codec(&pp);
        // Decode against cells of the right length, a short cell and an empty list.
        let w = geo.cell_width as usize;
        let cell: Vec<u16> = junk.iter().copied().cycle().take(w.min(1 << 16)).collect();
        let _ = a.decode(&pp, &probe_key, &[cell.as_slice()]);
        let _ = a.decode(&pp, &probe_key, &[&junk[..5]]);
        let _ = a.decode(&pp, &probe_key, &[]);
        let mut coef = [0u16; 1];
        a.coefficients(&pp, &probe_key, &mut coef);
    }
    assert!(accepted > 0, "some flips stay self-consistent (D90)");
    // Truncations never panic either.
    for n in 0..bytes.len() {
        assert!(BinsPublic::from_bytes(&bytes[..n]).is_err());
    }
}

#[test]
fn sum_decode_and_merge_laws() {
    let a = HashBins::new(4.0, 64).unwrap();
    let kv = store(200, 4);
    let c = codec(64, 4, 9);
    let enc = a
        .encode(&kv, &c, &mut BuildCtx::new(Seed::from_u64(9)))
        .unwrap();
    let mut coef = [0u16; 1];
    a.coefficients(&enc.public, b"anything", &mut coef);
    assert_eq!(coef, [1]);
    let mut probes: Vec<Probe> = Vec::new();
    for i in 0..200 {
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
    assert_eq!(a.candidate_slots(&enc.public), enc.public.b_max() as usize);
    // A merged cell of the wrong length is rejected, never misread.
    assert_eq!(a.check(&enc.public, &key(0), &[0u16; 3]), None);
    assert_eq!(ct_eq_u64_mask(5, 5), u64::MAX);
}

#[test]
fn zero_fingerprints_decode_to_none() {
    // pick_decode law K1 by hand: with every fingerprint field zeroed, a key with a non-zero fp is rejected.
    let a = HashBins::new(4.0, 64).unwrap();
    let kv = store(300, 4);
    let c = codec(64, 4, 9);
    let enc = a
        .encode(&kv, &c, &mut BuildCtx::new(Seed::from_u64(4)))
        .unwrap();
    let mut probes = Vec::new();
    for i in 0..300 {
        let k = key(i);
        a.locate(&enc.public, &k, &mut probes);
        let mut cell = enc.db.cell(&probes[0]).unwrap().to_vec();
        for slot in cell.chunks_exact_mut(c.width() as usize) {
            let mut v = vec![0u8; 4];
            c.value_into(slot, &mut v);
            c.encode(0, &v, slot).unwrap();
        }
        assert_eq!(a.decode(&enc.public, &k, &[cell.as_slice()]), None);
    }
}

#[test]
fn bounds_match_the_stated_formulas() {
    let a = HashBins::new(4.0, 20).unwrap();
    let kv = store(1000, 2);
    let enc = a
        .encode(&kv, &codec(20, 2, 9), &mut BuildCtx::new(Seed::from_u64(6)))
        .unwrap();
    let b = f64::from(enc.public.b_max());
    let bd = a.bounds(&enc.public);
    assert!((bd.log2_xi.log2() - (b.log2() - 20.0)).abs() < 1e-12);
    assert!((bd.log2_delta.log2() - ((b - 1.0).log2() - 20.0)).abs() < 1e-12);
}

#[test]
fn plan_matches_the_built_sizes() {
    for (m, lam) in [(1000u64, 4.0f64), (5000, 8.0), (20000, 2.5), (3000, 64.0)] {
        let a = HashBins::new(lam, 64).unwrap();
        let c = codec(64, 8, 9);
        let enc = a
            .encode(&store(m, 8), &c, &mut BuildCtx::new(Seed::from_u64(21)))
            .unwrap();
        let plan = a.plan(StoreShape { m, value_bytes: 8 }, &c);
        let geo = a.geometry(&enc.public);
        assert_eq!(plan.d, 1);
        assert_eq!(plan.parts, geo.part_lens, "n_bins is exact");
        assert_eq!(
            plan.seed_bytes + plan.map_bytes,
            enc.public.payload_len() as u64
        );
        assert_eq!(plan.map_bytes, 0);
        assert_eq!(plan.aux_bytes, 0);
        // b_max is modelled before the build; the median of the maximum is within a couple of slots of one draw.
        let model = i64::from(plan.cell_width / c.width());
        let built = i64::from(enc.public.b_max());
        assert!(
            (model - built).abs() <= 2 + built / 8,
            "m={m} lam={lam}: model b_max {model}, built {built}"
        );
        let w = plan.window.unwrap();
        assert_eq!((w.segments, w.tau, w.d), (geo.part_lens[0], 1, 1));
        assert_eq!(a.window(&enc.public), w);
        assert!(plan.expansion >= 1.0);
        // The model, not the instance, drives the plan bounds; they agree on the order of b_max 2^-f.
        let drift = plan.bounds.log2_xi.log2() - a.bounds(&enc.public).log2_xi.log2();
        assert!(drift.abs() < 1.0, "xi drift {drift}");
    }
}

#[test]
fn model_b_max_grows_like_the_formula() {
    // 1 + sqrt(2 ln n / lam) times lam is the design's rough rule; the Poisson median stays within it.
    let a = HashBins::new(16.0, 64).unwrap();
    let m = 1_000_000u64;
    let n = a.n_bins(m) as f64;
    let rough = 16.0 * (1.0 + (2.0 * n.ln() / 16.0).sqrt());
    let b = f64::from(a.model_b_max(m));
    assert!(b >= 16.0 && b <= rough * 1.05, "b {b} vs rough {rough}");
}

#[test]
fn name_and_accessors() {
    let a = HashBins::new(2.5, 64).unwrap();
    assert_eq!(a.name(), "hashbins{mean_load=2.5,f=64}");
    assert_eq!(a.probes(), 1);
    assert_eq!(a.fingerprint_bits(), 64);
    assert_eq!(a.mean_load(), 2.5);
    assert_eq!(a.cell_width(&codec(64, 8, 9)), codec(64, 8, 9).width());
    assert_eq!(a.n_bins(0), 1);
    assert_eq!(a.n_bins(10), 4);
}

#[test]
fn sum_decode_laws_on_random_bins() {
    // S1/S2/M1 at the built width b_max * w (the testkit macros use the slot width, see conformance.rs).
    let a = HashBins::new(4.0, 8).unwrap();
    let c = codec(8, 2, 9);
    let enc = a
        .encode(&store(300, 2), &c, &mut BuildCtx::new(Seed::from_u64(13)))
        .unwrap();
    let width = a.geometry(&enc.public).cell_width as usize;
    let mask = c.space().mask();
    let mut x = 0x9e37_79b9_7f4a_7c15u64;
    let mut hits = 0;
    for i in 0..300u64 {
        let k = key(i);
        let mut coef = [0u16; 1];
        a.coefficients(&enc.public, &k, &mut coef);
        for round in 0..20 {
            let cell: Vec<u16> = (0..width)
                .map(|_| {
                    x = x
                        .wrapping_mul(6364136223846793005)
                        .wrapping_add(1442695040888963407);
                    ((x >> 33) as u16) & mask
                })
                .collect();
            let merged: Vec<u16> = cell
                .iter()
                .map(|v| coef[0].wrapping_mul(*v) & mask)
                .collect();
            let got = a.decode(&enc.public, &k, &[cell.as_slice()]);
            assert_eq!(
                got,
                a.check(&enc.public, &k, &merged),
                "key {i} round {round}"
            );
            let mut m2 = vec![0u16; width];
            a.merge(&enc.public, &[cell.as_slice()], &mut m2);
            assert_eq!(got, a.check(&enc.public, &k, &m2));
            hits += usize::from(got.is_some());
        }
    }
    // f = 8 and b_max slots: random cells are accepted at a rate near b_max / 256.
    assert!(hits > 0 && hits < 6000 / 4, "hits {hits}");
}

#[test]
fn limits_are_checked_before_any_working_array_is_allocated() {
    let a = HashBins::new(4.0, 16).unwrap();
    let c = codec(16, 4, 9);
    let mut ctx = BuildCtx::new(Seed::from_u64(1)).with_limits(keyword_pir_core::Limits {
        max_buffer_words: 8,
    });
    let err = a.encode(&store(100, 4), &c, &mut ctx).err().unwrap();
    assert_eq!(err.kind(), ErrorKind::TooLarge);
    // The placement phase, which allocates `bins`, `fps`, `seen` and `loads`, never started.
    assert!(ctx.phases().is_empty(), "{:?}", ctx.phases());
}

/// `decode` takes exactly one cell (`probes() == 1`): two cells are `None`, even when the second is all zero or a
/// copy of the first (F-ADPB-06).
#[test]
fn decode_rejects_a_cell_count_other_than_one() {
    let a = HashBins::new(4.0, 32).unwrap();
    let kv = store(500, 4);
    let c = codec(32, 4, 9);
    let enc = a
        .encode(&kv, &c, &mut BuildCtx::new(Seed::from_u64(3)))
        .unwrap();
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

/// A value length that differs from the codec's is a `ShapeMismatch`, as in Scf, Pla, Bff and Ribbon (F-ADPB-13).
#[test]
fn value_length_mismatch_is_a_shape_mismatch() {
    let a = HashBins::new(4.0, 32).unwrap();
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

/// #122: phase 2 counts the `u16` cells (two per word), `bins` and `fps` (four words per key) and the fill counters
/// (one word per bin); phase 1 counts twelve words per key plus one per bin. A ceiling of exactly the larger builds,
/// one word less is refused.
#[test]
fn the_ceiling_is_exact_in_words() {
    let a = HashBins::new(4.0, 16).unwrap();
    let c = codec(16, 4, 9);
    let kv = store(100, 4);
    let e = a
        .encode(&kv, &c, &mut BuildCtx::new(Seed::from_u64(1)))
        .unwrap();
    let n_bins = e.public.n_bins();
    let cells = n_bins * u64::from(e.public.b_max()) * u64::from(c.width());
    let phase1 = 12 * 100 + n_bins;
    let phase2 = cells.div_ceil(2) + 4 * 100 + n_bins;
    let need = phase1.max(phase2);
    let build = |max: u64| {
        a.encode(
            &kv,
            &c,
            &mut BuildCtx::new(Seed::from_u64(1)).with_limits(keyword_pir_core::Limits {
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

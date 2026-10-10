//! `cor:bff-merge` (Corollary: a binary fuse filter is mergeable, so `Sigma_hom` applies to it after
//! interleaving). Three things are checked.
//!
//! 1. The conformance macros of the testkit on `Bff` (arity 3 and 4): `Adapter`, `Windowed`
//!    (W1, W2), `SumDecode` and `Mergeable` (M1).
//! 2. The merge itself: the coordinatewise sum mod `2^kappa` of the `d` probed cells is the record
//!    `fp(k) || v`, every coefficient is 1, and `check` is the fingerprint comparison.
//! 3. The same through `Interleave<Bff>`: merging the cells of the `d` partitions (one probe each)
//!    gives the record, and an absent key is accepted at rate `2^-f`.
use keyword_pir_bff::Bff;
use keyword_pir_compose::Interleave;
use keyword_pir_core::*;
use keyword_pir_testkit::stats::rate_in;
use keyword_pir_testkit::*;

adapter_conformance!(
    bff3,
    Bff::new(3, 64).unwrap(),
    small_f = Bff::new(3, 8).unwrap(),
    mismatch = Bff::new(4, 64).unwrap()
);
adapter_conformance!(
    bff4,
    Bff::new(4, 64).unwrap(),
    small_f = Bff::new(4, 8).unwrap(),
    mismatch = Bff::new(3, 64).unwrap()
);
windowed_conformance!(bff3_windowed, Bff::new(3, 64).unwrap(), sum_decode = true);
windowed_conformance!(bff4_windowed, Bff::new(4, 64).unwrap(), sum_decode = true);
sum_decode_conformance!(
    bff3_sum,
    Bff::new(3, 64).unwrap(),
    small_f = Bff::new(3, 8).unwrap()
);
sum_decode_conformance!(
    bff4_sum,
    Bff::new(4, 64).unwrap(),
    small_f = Bff::new(4, 8).unwrap()
);
mergeable_conformance!(bff3_merge, Bff::new(3, 64).unwrap());
mergeable_conformance!(bff4_merge, Bff::new(4, 64).unwrap());

const VALUE_LEN: usize = 16;

fn encode<A: Adapter>(a: &A, kv: &SyntheticKv, f: u32, seed: u64) -> Encoded<A> {
    let codec = PayloadCodec::new(f, VALUE_LEN as u32, PlainSpace::pow2(9).unwrap()).unwrap();
    a.encode(kv, &codec, &mut BuildCtx::new(Seed::from_u64(seed)))
        .unwrap()
}

fn cells<'a>(db: &'a RelaxedDb, probes: &[Probe]) -> Vec<&'a [u16]> {
    probes.iter().map(|p| db.cell(p).unwrap()).collect()
}

#[test]
fn merge_is_the_sum_of_the_probed_cells_and_equals_the_record() {
    for arity in [3u32, 4] {
        let a = Bff::new(arity, 32).unwrap();
        let kv = SyntheticKv::new(400, VALUE_LEN, "cor-bff-merge");
        let e = encode(&a, &kv, 32, 1);
        let codec = a.codec(&e.public);
        let mask = codec.space().mask();
        let (mut probes, mut merged) = (Vec::new(), vec![0u16; codec.width() as usize]);
        for i in 0..400usize {
            let key = SyntheticKv::key(i);
            a.locate(&e.public, &key, &mut probes);
            let cs = cells(&e.db, &probes);
            assert_eq!(cs.len(), arity as usize);
            a.merge(&e.public, &cs, &mut merged);
            // The merge is the plain coordinatewise sum mod 2^kappa.
            let mut want = vec![0u16; merged.len()];
            for c in &cs {
                for (w, v) in want.iter_mut().zip(*c) {
                    *w = w.wrapping_add(*v) & mask;
                }
            }
            assert_eq!(merged, want, "key {i}");
            // ... and it is the record: fingerprint, then the value.
            let mut value = vec![0u8; VALUE_LEN];
            codec.value_into(&merged, &mut value);
            assert_eq!(value, kv.value(i), "key {i}");
            assert_eq!(
                a.check(&e.public, &key, &merged).as_deref(),
                Some(&value[..])
            );
            // All coefficients are 1 (Def. 5): decode equals check of the merge.
            let mut coef = vec![0u16; arity as usize];
            a.coefficients(&e.public, &key, &mut coef);
            assert!(coef.iter().all(|&c| c == 1));
            assert_eq!(
                a.decode(&e.public, &key, &cs),
                a.check(&e.public, &key, &merged)
            );
        }
    }
}

#[test]
fn check_is_a_fingerprint_comparison() {
    let a = Bff::new(3, 32).unwrap();
    let kv = SyntheticKv::new(100, VALUE_LEN, "cor-bff-check");
    let e = encode(&a, &kv, 32, 2);
    let key = SyntheticKv::key(7);
    let (mut probes, mut merged) = (Vec::new(), vec![0u16; a.codec(&e.public).width() as usize]);
    a.locate(&e.public, &key, &mut probes);
    a.merge(&e.public, &cells(&e.db, &probes), &mut merged);
    assert!(a.check(&e.public, &key, &merged).is_some());
    // Another key's fingerprint does not match this merged cell.
    assert_eq!(a.check(&e.public, &SyntheticKv::key(8), &merged), None);
    // Flipping any fingerprint bit is rejected.
    for bit in 0..32usize {
        let mut bad = merged.clone();
        bad[bit / 9] ^= 1 << (bit % 9);
        assert_eq!(a.check(&e.public, &key, &bad), None, "bit {bit}");
    }
}

#[test]
fn interleaved_partition_cells_merge_to_the_record() {
    // Interleave<Bff> puts probe j in partition j; merging one cell of each partition is the filter's
    // own sum (Prop. interleave + merge), so Sigma_hom can add the d answers.
    for arity in [3u32, 4] {
        let a = Interleave::new(Bff::new(arity, 32).unwrap());
        let kv = SyntheticKv::new(300, VALUE_LEN, "cor-bff-il");
        let e = encode(&a, &kv, 32, 3);
        let codec = a.codec(&e.public);
        let (mut probes, mut merged) = (Vec::new(), vec![0u16; codec.width() as usize]);
        for i in 0..300usize {
            let key = SyntheticKv::key(i);
            a.locate(&e.public, &key, &mut probes);
            assert_eq!(
                probes.iter().map(|p| p.part).collect::<Vec<_>>(),
                (0..arity).collect::<Vec<_>>(),
                "probe j is in partition j"
            );
            let cs = cells(&e.db, &probes);
            a.merge(&e.public, &cs, &mut merged);
            let mut value = vec![0u8; VALUE_LEN];
            codec.value_into(&merged, &mut value);
            assert_eq!(value, kv.value(i), "key {i}");
            assert_eq!(
                a.check(&e.public, &key, &merged).as_deref(),
                Some(&value[..])
            );
        }
    }
}

#[test]
fn absent_keys_pass_check_at_rate_two_to_the_minus_f() {
    // f = 8, 2^15 absent keys: the merged cell of an absent key is arbitrary, so the fingerprint matches with
    // probability 2^-8 (Clopper-Pearson, alpha = 1e-6 per side).
    let f = 8u32;
    let a = Bff::new(3, f).unwrap();
    let kv = SyntheticKv::new(300, VALUE_LEN, "cor-bff-fp");
    let e = encode(&a, &kv, f, 4);
    let n = 1u64 << 15;
    let (mut probes, mut merged) = (Vec::new(), vec![0u16; a.codec(&e.public).width() as usize]);
    let hits = (0..n)
        .filter(|&i| {
            let key = SyntheticKv::absent_key(i);
            a.locate(&e.public, &key, &mut probes);
            a.merge(&e.public, &cells(&e.db, &probes), &mut merged);
            a.check(&e.public, &key, &merged).is_some()
        })
        .count() as u64;
    let p = (-f64::from(f)).exp2();
    rate_in("cor_bff_merge_xi", hits, n, p / 2.0, p * 2.0).unwrap();
    assert_eq!(a.bounds(&e.public).log2_xi.log2(), -f64::from(f));
}

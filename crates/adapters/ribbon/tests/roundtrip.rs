//! The plain Ribbon adapter end to end without a PIR: encode, locate, fetch the cells directly
//! from the `RelaxedDb`, decode. Present keys decode to their value, absent keys to `None`.
use keyword_pir_core::{
    Adapter, BuildCtx, ErrorKind, KvSource, Limits, PayloadCodec, PlainSpace, Probe, RelaxedDb,
    Seed, StoreShape, SumDecode, UnitWindowed, VecKv, Windowed, Wire,
};
use keyword_pir_ribbon::word::BandWord;
use keyword_pir_ribbon::{Ribbon, RibbonPublic};

const F: u32 = 32;
const VALUE_BYTES: usize = 8;

fn kv(m: u64) -> VecKv {
    let pairs = (0..m)
        .map(|i| {
            let key = i.to_le_bytes().to_vec();
            let value: Vec<u8> = (0..VALUE_BYTES)
                .map(|j| u8::try_from((i * 31 + j as u64 * 7 + 3) % 256).unwrap())
                .collect();
            (key, value)
        })
        .collect();
    VecKv::new(VALUE_BYTES, pairs).unwrap()
}

fn codec(f: u32) -> PayloadCodec {
    PayloadCodec::new(
        f,
        u32::try_from(VALUE_BYTES).unwrap(),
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

fn lookup<W: BandWord>(
    a: &Ribbon<W>,
    pp: &RibbonPublic,
    db: &RelaxedDb,
    key: &[u8],
) -> Option<Vec<u8>> {
    let mut probes = Vec::new();
    a.locate(pp, key, &mut probes);
    a.decode(pp, key, &fetch(db, &probes))
}

fn round_trip<W: BandWord>(a: &Ribbon<W>, m: u64, seed: u64) {
    let store = kv(m);
    let c = codec(a.fingerprint_bits());
    let mut ctx = BuildCtx::new(Seed::from_u64(seed));
    let enc = a.encode(&store, &c, &mut ctx).unwrap();
    assert_eq!(enc.public.codec, c);
    assert_eq!((enc.public.beta, a.probes()), (W::BITS, W::BITS as usize));
    assert_eq!(
        a.geometry(&enc.public).part_lens,
        vec![u64::from(enc.public.rho)]
    );
    assert_eq!(enc.db.total_cells(), u64::from(enc.public.rho));
    assert!(enc.report.attempts >= 1);
    let phases: Vec<_> = ctx.phases().iter().map(|p| p.name).collect();
    assert_eq!(phases, ["fit", "place", "solve"]);

    let mut key = Vec::new();
    for i in 0..store.len() {
        store.key_into(i, &mut key).unwrap();
        let want = store.get(&key).unwrap();
        assert_eq!(
            lookup(a, &enc.public, &enc.db, &key).as_deref(),
            Some(want),
            "key {i}"
        );
    }
    // Absent keys decode to bottom (f = 32: a false positive has probability 2^-32 per key).
    for i in m..m + 2_000 {
        assert_eq!(
            lookup(a, &enc.public, &enc.db, &i.to_le_bytes()),
            None,
            "absent {i}"
        );
    }
}

#[test]
fn ribbon_u128_round_trips_present_and_absent_keys() {
    round_trip(&Ribbon::<u128>::new(F).unwrap(), 600, 1);
}

#[test]
fn ribbon_u64_round_trips() {
    round_trip(&Ribbon::<u64>::new(F).unwrap(), 400, 2);
}

#[test]
fn narrow_bands_need_an_explicit_load() {
    assert_eq!(
        Ribbon::<u32>::new(F).unwrap_err().kind(),
        ErrorKind::InvalidParams
    );
    let a = Ribbon::<u32>::with_load(F, 0.8).unwrap();
    round_trip(&a, 300, 3);
    assert_eq!(Ribbon::<u128>::new(F).unwrap().load(), 1.0 / 1.037);
    assert!(Ribbon::<u128>::with_load(F, 0.0).is_err());
    assert!(Ribbon::<u128>::with_load(F, 1.5).is_err());
    assert!(Ribbon::<u128>::new(0).is_err() && Ribbon::<u128>::new(65).is_err());
}

#[test]
fn locate_is_total_and_lists_the_whole_band_window() {
    let a = Ribbon::<u128>::new(F).unwrap();
    let c = codec(F);
    let mut ctx = BuildCtx::new(Seed::from_u64(4));
    let enc = a.encode(&kv(300), &c, &mut ctx).unwrap();
    let rho = u64::from(enc.public.rho);
    let mut probes = Vec::new();
    for i in 0u64..500 {
        a.locate(&enc.public, &i.to_le_bytes(), &mut probes);
        assert_eq!(probes.len(), 128);
        let s = probes[0].pos;
        for (j, p) in probes.iter().enumerate() {
            assert_eq!((p.part, p.pos), (0, s + j as u64));
        }
        assert!(s + 128 <= rho, "the whole window lies inside the array");
    }
    // The window is the (S, tau, d) of the trait, and sum-decode coefficients are the band bits.
    let w = a.window(&enc.public);
    assert_eq!((w.segments, w.tau, w.d), (rho, 1, 128));
    fn needs_unit<A: UnitWindowed>() {}
    needs_unit::<Ribbon<u128>>();
    let mut coef = vec![9u16; 128];
    a.coefficients(&enc.public, b"some key", &mut coef);
    assert!(
        coef.iter().all(|&c| c <= 1) && coef[0] == 1,
        "c_0 = 1 and 0/1 entries"
    );
    assert!(
        coef.iter().filter(|&&c| c == 1).count() > 30,
        "about half the bits are set"
    );
}

#[test]
fn encode_is_a_pure_function_of_seed_and_data() {
    let a = Ribbon::<u64>::new(F).unwrap();
    let c = codec(F);
    let store = kv(200);
    let run = |seed: u64| {
        a.encode(&store, &c, &mut BuildCtx::new(Seed::from_u64(seed)))
            .unwrap()
    };
    let (x, y, z) = (run(5), run(5), run(6));
    assert_eq!(x.db, y.db);
    assert_eq!(x.public, y.public);
    assert_ne!(x.public, z.public);
    // Thread count does not matter either.
    let t = a
        .encode(
            &store,
            &c,
            &mut BuildCtx::new(Seed::from_u64(5)).with_threads(4),
        )
        .unwrap();
    assert_eq!(x.db, t.db);
}

#[test]
fn public_is_88_bytes_and_round_trips() {
    let a = Ribbon::<u128>::new(F).unwrap();
    let enc = a
        .encode(&kv(100), &codec(F), &mut BuildCtx::new(Seed::from_u64(7)))
        .unwrap();
    let bytes = enc.public.to_bytes();
    assert_eq!((bytes.len(), enc.public.payload_len()), (88, 88));
    assert_eq!(RibbonPublic::from_bytes(&bytes).unwrap(), enc.public);
    assert!(RibbonPublic::from_bytes(&bytes[..87]).is_err());
}

#[test]
fn a_mismatched_or_malformed_public_decodes_to_none_and_never_panics() {
    let a = Ribbon::<u128>::new(F).unwrap();
    let enc = a
        .encode(&kv(100), &codec(F), &mut BuildCtx::new(Seed::from_u64(8)))
        .unwrap();
    let mut probes = Vec::new();
    a.locate(&enc.public, b"k", &mut probes);
    let cells = fetch(&enc.db, &probes);
    // R1: another beta in pp.
    let mut bad = enc.public.clone();
    bad.beta = 64;
    assert_eq!(a.decode(&bad, b"k", &cells), None);
    // Wrong number of cells.
    assert_eq!(a.decode(&enc.public, b"k", &cells[..127]), None);
    // A degenerate rho: locate still lists beta probes, geometry reports the claimed size.
    let mut tiny = enc.public.clone();
    tiny.rho = 0;
    a.locate(&tiny, b"k", &mut probes);
    assert_eq!(probes.len(), 128);
    assert_eq!(a.geometry(&tiny).part_lens, vec![0]);
    assert_eq!(a.check(&tiny, b"k", &[0; 3]), None);
}

#[test]
fn encode_rejects_bad_inputs() {
    let a = Ribbon::<u128>::new(F).unwrap();
    let c = codec(F);
    let new_ctx = || BuildCtx::new(Seed::from_u64(9));
    // Empty store.
    let empty = VecKv::new(VALUE_BYTES, vec![]).unwrap();
    assert_eq!(
        a.encode(&empty, &c, &mut new_ctx()).err().unwrap().kind(),
        ErrorKind::InvalidParams
    );
    // Duplicate keys cannot be built through VecKv, so use a source that repeats one.
    struct Dup;
    impl KvSource for Dup {
        fn len(&self) -> usize {
            3
        }
        fn value_len(&self) -> usize {
            VALUE_BYTES
        }
        fn key_into(&self, i: usize, out: &mut Vec<u8>) -> keyword_pir_core::Result<()> {
            out.clear();
            out.push(if i == 2 { 0 } else { u8::try_from(i).unwrap() });
            Ok(())
        }
        fn value_into(&self, _: usize, out: &mut [u8]) -> keyword_pir_core::Result<()> {
            out.fill(1);
            Ok(())
        }
    }
    let err = a.encode(&Dup, &c, &mut new_ctx()).err().unwrap();
    assert_eq!(err.kind(), ErrorKind::InvalidParams);
    assert!(
        err.to_string()
            .contains("duplicate key at positions 0 and 2"),
        "{err}"
    );
    // Wrong value length and wrong fingerprint width.
    let short = PayloadCodec::new(F, 4, PlainSpace::pow2(9).unwrap()).unwrap();
    assert_eq!(
        a.encode(&kv(10), &short, &mut new_ctx())
            .err()
            .unwrap()
            .kind(),
        ErrorKind::ShapeMismatch
    );
    assert_eq!(
        a.encode(&kv(10), &codec(16), &mut new_ctx())
            .err()
            .unwrap()
            .kind(),
        ErrorKind::InvalidParams
    );
    // No attempts allowed is a configuration error at construction, not a build failure.
    assert_eq!(
        Ribbon::<u128>::new(F)
            .unwrap()
            .with_max_attempts(0)
            .err()
            .unwrap()
            .kind(),
        ErrorKind::InvalidParams
    );
    // The solve is refused before allocating when it would exceed the limits.
    let mut tight = new_ctx().with_limits(Limits {
        max_buffer_words: 100,
    });
    assert_eq!(
        a.encode(&kv(300), &c, &mut tight).err().unwrap().kind(),
        ErrorKind::TooLarge
    );
}

#[test]
fn expansion_is_near_the_paper_value_and_plan_matches_the_model() {
    let a = Ribbon::<u128>::new(64).unwrap();
    let c = PayloadCodec::new(64, 8, PlainSpace::pow2(9).unwrap()).unwrap();
    let enc = a
        .encode(&kv(4_000), &c, &mut BuildCtx::new(Seed::from_u64(10)))
        .unwrap();
    let e = f64::from(enc.public.rho) / 4_000.0;
    assert!((1.0..1.12).contains(&e), "expansion {e}");

    // The analytic plan at m = 10^6: e = 1.037, d = beta, seeds 88 bytes.
    let plan = a.plan(
        StoreShape {
            m: 1_000_000,
            value_bytes: 8,
        },
        &c,
    );
    assert_eq!(plan.d, 128);
    assert!(
        (plan.parts[0] as i64 - 1_037_000).abs() <= 2,
        "{:?}",
        plan.parts
    );
    assert!((plan.expansion - 1.037).abs() < 1e-6);
    assert_eq!(
        (plan.seed_bytes, plan.map_bytes, plan.aux_bytes),
        (88, 0, 0)
    );
    assert_eq!(plan.cell_width, c.width());
    // Below beta/load the array is clamped to beta cells.
    let tiny = a.plan(
        StoreShape {
            m: 10,
            value_bytes: 8,
        },
        &c,
    );
    assert_eq!(tiny.parts, vec![128]);
}

#[test]
fn bounds_are_derived_delta_zero_xi_two_to_minus_f() {
    let a = Ribbon::<u128>::new(F).unwrap();
    let enc = a
        .encode(&kv(100), &codec(F), &mut BuildCtx::new(Seed::from_u64(11)))
        .unwrap();
    let b = a.bounds(&enc.public);
    assert_eq!(b.log2_delta, keyword_pir_core::Log2Prob::ZERO);
    assert_eq!(b.log2_xi.log2(), -f64::from(F));
}

#[test]
fn ribbon_is_not_mergeable() {
    // D26: the coefficients are not all 1, so `Ribbon` is `SumDecode` + `UnitWindowed` only.
    fn is_sum<A: SumDecode>() {}
    is_sum::<Ribbon<u128>>();
    let a = Ribbon::<u128>::new(F).unwrap();
    let enc = a
        .encode(&kv(100), &codec(F), &mut BuildCtx::new(Seed::from_u64(12)))
        .unwrap();
    let mut coef = vec![0u16; 128];
    let ones = (0..50u64)
        .filter(|i| {
            a.coefficients(&enc.public, &i.to_le_bytes(), &mut coef);
            coef.iter().any(|&c| c == 0)
        })
        .count();
    assert!(ones > 40, "coefficients are key dependent, not all 1");
}

#[test]
fn a_public_with_another_fingerprint_width_decodes_and_checks_to_none() {
    let a = Ribbon::<u128>::new(F).unwrap();
    let store = kv(100);
    let enc = a
        .encode(&store, &codec(F), &mut BuildCtx::new(Seed::from_u64(9)))
        .unwrap();
    let key = 7u64.to_le_bytes();
    assert!(lookup(&a, &enc.public, &enc.db, &key).is_some());
    // f = 31 keeps the cell width (96 bits over 9-bit cells), so only the f check can refuse it.
    let other = codec(F - 1);
    assert_eq!(other.width(), enc.public.codec.width());
    let mut bad = enc.public.clone();
    bad.codec = other;
    assert_eq!(lookup(&a, &bad, &enc.db, &key), None);
    let merged = vec![0u16; bad.codec.width() as usize];
    assert_eq!(a.check(&bad, &key, &merged), None);
}

/// #55: the window reports the type's own band width, and the empty window for a `pp` of another
/// width, never the untrusted `pp.beta`.
#[test]
fn window_reports_the_types_band_width_not_the_publics() {
    let a = Ribbon::<u128>::new(F).unwrap();
    let enc = a
        .encode(&kv(100), &codec(F), &mut BuildCtx::new(Seed::from_u64(8)))
        .unwrap();
    let good = a.window(&enc.public);
    assert_eq!(
        (good.segments, good.tau, good.d),
        (u64::from(enc.public.rho), 1, 128)
    );
    let mut bad = enc.public.clone();
    bad.beta = 64;
    let w = a.window(&bad);
    assert_eq!((w.segments, w.d), (0, 128));
    assert_eq!(w.d as usize, a.probes());
}

/// #56: the limit is checked at the largest `rho` the fit can reach, before the fit allocates
/// anything: no phase has run when the error comes back.
#[test]
fn an_absurd_load_is_refused_before_the_fit_allocates() {
    let c = codec(F);
    let mut ctx = BuildCtx::new(Seed::from_u64(1));
    let e = Ribbon::<u128>::with_load(F, 1e-9)
        .unwrap()
        .encode(&kv(10), &c, &mut ctx)
        .err()
        .expect("rho saturates at u32::MAX");
    assert_eq!(e.kind(), ErrorKind::TooLarge);
    assert!(ctx.phases().is_empty(), "{:?}", ctx.phases());

    let mut ctx = BuildCtx::new(Seed::from_u64(1));
    let e = Ribbon::<keyword_pir_ribbon::U256>::with_load(F, 1e-9)
        .unwrap()
        .encode(&kv(10), &c, &mut ctx)
        .err()
        .expect("rho saturates at u32::MAX");
    assert_eq!(e.kind(), ErrorKind::TooLarge);
    assert!(ctx.phases().is_empty());

    // A small ceiling: the model refuses before any phase, not after the fit.
    let mut tight = BuildCtx::new(Seed::from_u64(1)).with_limits(Limits {
        max_buffer_words: 100,
    });
    let a = Ribbon::<u128>::new(F).unwrap();
    assert_eq!(
        a.encode(&kv(300), &c, &mut tight).err().unwrap().kind(),
        ErrorKind::TooLarge
    );
    assert!(tight.phases().is_empty());
}

/// A band word of `B` bits backed by a `U256` (every method total), for widths the crate does not
/// support.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Odd<const B: u32>(keyword_pir_ribbon::U256);

impl<const B: u32> BandWord for Odd<B> {
    const BITS: u32 = B;
    const ZERO: Self = Odd(keyword_pir_ribbon::U256([0; 4]));
    fn from_le_bytes(bytes: &[u8]) -> Self {
        Odd(<keyword_pir_ribbon::U256 as BandWord>::from_le_bytes(bytes))
    }
    fn is_zero(self) -> bool {
        self.0.is_zero()
    }
    fn xor(self, rhs: Self) -> Self {
        Odd(self.0.xor(rhs.0))
    }
    fn trailing_zeros(self) -> u32 {
        self.0.trailing_zeros().min(B)
    }
    fn shr(self, n: u32) -> Self {
        Odd(self.0.shr(n))
    }
    fn bit(self, j: u32) -> bool {
        self.0.bit(j)
    }
    fn clear_lowest_set_bit(self) -> Self {
        Odd(self.0.clear_lowest_set_bit())
    }
    fn count_ones(self) -> u32 {
        self.0.count_ones()
    }
}

/// #244: a `BandWord` of an unsupported width is refused by `with_load` (typed error), and the band
/// hash is total for it (no slice out of range for a width above 256 bits).
#[test]
fn an_unsupported_band_width_is_refused_and_the_band_hash_never_panics() {
    for load in [0.5, 1.0] {
        for e in [
            Ribbon::<Odd<3>>::with_load(F, load).err(),
            Ribbon::<Odd<100>>::with_load(F, load).err(),
            Ribbon::<Odd<512>>::with_load(F, load).err(),
        ] {
            assert_eq!(
                e.expect("unsupported width").kind(),
                ErrorKind::InvalidParams
            );
        }
        assert!(Ribbon::<u64>::with_load(F, load).is_ok());
    }
    let pp = keyword_pir_ribbon::RibbonLanesPublic {
        beta: 512,
        band_seed: [7; 32],
    };
    for rho in [0u32, 5, 600, 10_000] {
        let b = keyword_pir_ribbon::RibbonLanes::<Odd<512>>::new().band(&pp, rho, b"key");
        assert!(b.coeffs().bit(0));
    }
    let b = keyword_pir_ribbon::RibbonLanes::<Odd<3>>::new().band(&pp, 10, b"key");
    assert!(b.coeffs().bit(0));
}

/// #58 (1): the reseeded path (`attempt >= 1`: the `NoFeasibleRho => continue` arm and the
/// attempt-1 seeds) is reached. Found by searching `Seed::from_u64(0..400)` at m = 64,
/// `Ribbon::<u32>::with_load(32, 1.0)`, one value byte, kappa = 9: seed 119 exhausts the fit's
/// retries on attempt 0 and succeeds on attempt 1. The pin depends on the hash labels and the fit;
/// if it moves, re-run the search, do not edit the seed to make the test pass.
#[test]
fn ribbon_reseed_is_reached() {
    let pairs: Vec<(Vec<u8>, Vec<u8>)> = (0..64u64)
        .map(|i| {
            (
                i.to_le_bytes().to_vec(),
                vec![u8::try_from(i * 7 % 200).unwrap()],
            )
        })
        .collect();
    let store = VecKv::new(1, pairs).unwrap();
    let c = PayloadCodec::new(32, 1, PlainSpace::pow2(9).unwrap()).unwrap();
    let ctx = || BuildCtx::new(Seed::from_u64(119));

    let one = Ribbon::<u32>::with_load(32, 1.0)
        .unwrap()
        .with_max_attempts(1)
        .unwrap();
    let e = one
        .encode(&store, &c, &mut ctx())
        .err()
        .expect("attempt 0 exhausts the fit");
    assert_eq!(e.kind(), ErrorKind::Build);

    let a = Ribbon::<u32>::with_load(32, 1.0).unwrap();
    let enc = a.encode(&store, &c, &mut ctx()).unwrap();
    assert_eq!(enc.report.attempts, 2);
    // The winning seeds are the attempt-1 seeds, and the array built after a reseed still decodes.
    let aseed = Seed::from_u64(119).derive_indexed("ribbon/attempt", 1);
    assert_eq!(
        enc.public.band_seed,
        *aseed.derive("ribbon/band").as_bytes()
    );
    assert_eq!(
        enc.public.fp_seed,
        *aseed.derive("ribbon/fingerprint").as_bytes()
    );
    let mut key = Vec::new();
    for i in 0..store.len() {
        store.key_into(i, &mut key).unwrap();
        assert_eq!(
            lookup(&a, &enc.public, &enc.db, &key).as_deref(),
            store.get(&key),
            "key {i}"
        );
    }
}

/// #58 (2): at f = 64 (the production width) a flip in any bit of the fingerprint, high half
/// included, is rejected by `check`, not only a flip in the low 32 bits.
#[test]
fn check_compares_all_64_fingerprint_bits() {
    let kappa = 9u32;
    let a = Ribbon::<u128>::new(64).unwrap();
    let c = codec(64);
    let store = kv(200);
    let enc = a
        .encode(&store, &c, &mut BuildCtx::new(Seed::from_u64(4)))
        .unwrap();
    let w = c.width() as usize;
    let mask = c.space().mask();
    let mut probes = Vec::new();
    let mut coef = vec![0u16; 128];
    for i in [0u64, 7, 99, 199] {
        let key = i.to_le_bytes();
        a.locate(&enc.public, &key, &mut probes);
        let cells = fetch(&enc.db, &probes);
        a.coefficients(&enc.public, &key, &mut coef);
        let mut merged = vec![0u16; w];
        for (cell, &k) in cells.iter().zip(&coef) {
            for (m, &x) in merged.iter_mut().zip(*cell) {
                *m = m.wrapping_add(k.wrapping_mul(x)) & mask;
            }
        }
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

//! Proposition 1 (`prop:interleave`): `Interleave` keeps the expansion and the errors, the probes of a key lie
//! one in each partition, and the coefficients are permuted with the cells.
use keyword_pir_compose::*;
use keyword_pir_core::*;
use keyword_pir_testkit::toys::*;
use keyword_pir_testkit::*;
use proptest::prelude::*;

/// The proptest config of this crate's tests: a fixed ChaCha seed and no persistence file, so every run (and every
/// CI run) draws the same cases and a failure reproduces (`docs/testing.md`). Change the seed only on purpose.
fn fixed(cases: u32) -> ProptestConfig {
    ProptestConfig {
        cases,
        rng_algorithm: proptest::test_runner::RngAlgorithm::ChaCha,
        rng_seed: proptest::test_runner::RngSeed::Fixed(0x6b77_7069_7231),
        failure_persistence: None,
        ..ProptestConfig::default()
    }
}

#[test]
fn pi_grid_is_a_bijection_onto_the_parts() {
    for d in [2u32, 3, 4] {
        for tau in [1u64, 2, 5] {
            for s in u64::from(d)..=u64::from(3 * d + 2) {
                let map = InterleaveMap::new(s, tau, d).unwrap();
                let mut seen = std::collections::HashSet::new();
                for i in 0..s * tau {
                    let (j, y) = map.forward(i).unwrap();
                    assert!(y < map.part_len(j), "d={d} tau={tau} S={s} i={i}");
                    assert!(seen.insert((j, y)), "forward is not injective");
                    assert_eq!(map.inverse(j, y), Some(i), "inverse(forward(i)) != i");
                    assert_eq!(map.part_of(i), Some(j));
                }
                let total: u64 = (0..d).map(|j| map.part_len(j)).sum();
                assert_eq!(total, s * tau, "N unchanged");
                assert_eq!(seen.len() as u64, total, "forward is onto the parts");
                for j in 0..d {
                    assert_eq!(
                        map.part_len(j),
                        (s - u64::from(j)).div_ceil(u64::from(d)) * tau
                    );
                }
                assert_eq!(map.forward(s * tau), None);
            }
        }
    }
}

#[test]
fn worked_case_d_does_not_divide_s() {
    // Section 2.1 of the design: BFF arity 4, m = 10^6: tau = 4096, S = 263, parts of 66, 66, 66, 65 segments.
    let map = InterleaveMap::new(263, 4096, 4).unwrap();
    let lens: Vec<u64> = (0..4).map(|j| map.part_len(j)).collect();
    assert_eq!(lens, [270_336, 270_336, 270_336, 266_240]);
    assert_eq!(lens.iter().sum::<u64>(), 1_077_248);
}

#[test]
fn scatter_puts_cell_i_at_forward_i() {
    let space = PlainSpace::pow2(12).unwrap();
    for (s, tau, d) in [(7u64, 3u64, 3u32), (9, 1, 4), (5, 5, 2)] {
        let map = InterleaveMap::new(s, tau, d).unwrap();
        let n = s * tau;
        let src = CellArray::new(
            space,
            2,
            (0..n * 2).map(|x| u16::try_from(x).unwrap()).collect(),
        )
        .unwrap();
        let parts = map.scatter(src.clone()).unwrap();
        for i in 0..n {
            let (j, y) = map.forward(i).unwrap();
            assert_eq!(parts[j as usize].cell(y), src.cell(i));
        }
    }
    assert!(
        InterleaveMap::new(1, 4, 2).is_none()
            && InterleaveMap::new(4, 0, 2).is_none()
            && InterleaveMap::new(4, 4, 0).is_none()
    );
}

proptest! {
    #![proptest_config(fixed(256))]
    #[test]
    fn pi_is_a_bijection_for_random_windows(d in 1u32..9, extra in 0u64..40, tau in 1u64..9) {
        let s = u64::from(d) + extra;
        let map = InterleaveMap::new(s, tau, d).unwrap();
        for i in 0..s * tau {
            let (j, y) = map.forward(i).unwrap();
            prop_assert!(y < map.part_len(j));
            prop_assert_eq!(map.inverse(j, y), Some(i));
        }
    }
}

fn cells_equal_inner<A: Windowed + Clone>(a: &A) {
    let k = Knobs::new("prop_interleave/encode", Tier::Tiny);
    let kv = SyntheticKv::new(150, 16, "encode");
    let codec = PayloadCodec::new(a.fingerprint_bits(), 16, k.space()).unwrap();
    let inner = a
        .encode(&kv, &codec, &mut BuildCtx::new(Seed::from_u64(3)))
        .unwrap();
    let il = Interleave::new(a.clone());
    let enc = il
        .encode(&kv, &codec, &mut BuildCtx::new(Seed::from_u64(3)))
        .unwrap();
    // Same Public bytes (pi is derived from window(pp)); same cells at forward(i); same expansion and errors.
    assert_eq!(enc.public.to_bytes(), inner.public.to_bytes());
    let win = a.window(&inner.public);
    let map = InterleaveMap::of_window(&win).unwrap();
    let src = &inner.db.parts()[0];
    for i in 0..src.len() {
        let (j, y) = map.forward(i).unwrap();
        assert_eq!(enc.db.parts()[j as usize].cell(y), src.cell(i));
    }
    assert_eq!(enc.db.total_cells(), inner.db.total_cells());
    assert_eq!(il.bounds(&enc.public), a.bounds(&inner.public));
    let shape = StoreShape {
        m: 150,
        value_bytes: 16,
    };
    let (pi, pa) = (il.plan(shape, &codec), a.plan(shape, &codec));
    assert_eq!(pi.parts.iter().sum::<u64>(), pa.parts.iter().sum::<u64>());
    assert_eq!(pi.parts.len(), a.probes());
    assert_eq!((pi.expansion, pi.bounds), (pa.expansion, pa.bounds));
    let built: Vec<u64> = enc.db.parts().iter().map(CellArray::len).collect();
    assert_eq!(
        pi.parts, built,
        "the plan sizes the parts exactly from the window"
    );
}

#[test]
fn encode_holds_the_inner_cells_at_pi() {
    cells_equal_inner(&ToyBff::new(3, 32));
    cells_equal_inner(&ToyBff::new(4, 32));
    cells_equal_inner(&ToyRibbon::new(32));
    cells_equal_inner(&ToyUnitPick::new(4, 32));
}

#[test]
fn differential_decode_matches_the_inner_adapter() {
    // `compiler_conformance!` runs the same differential on 300 keys; here with fresh seeds per adapter.
    let k = Knobs::new("prop_interleave/diff", Tier::Tiny);
    keyword_pir_testkit::checks::compiler::decodes_like_inner(
        &Interleave::new(ToyBff::new(3, 32)),
        &ToyBff::new(3, 32),
        &k,
    )
    .unwrap();
    keyword_pir_testkit::checks::compiler::decodes_like_inner(
        &Interleave::new(ToyRibbon::new(32)),
        &ToyRibbon::new(32),
        &k,
    )
    .unwrap();
}

// Interleave<ToyRibbon> stays under sum_decode_conformance! permanently: the non-uniform coefficients of the
// toy Ribbon expose a missing permutation of the coefficients (D43a, P3).
sum_decode_conformance!(
    il_ribbon_sum,
    Interleave::new(ToyRibbon::new(32)),
    small_f = Interleave::new(ToyRibbon::new(8)),
    mergeable = false
);
sum_decode_conformance!(
    il_bff_sum,
    Interleave::new(ToyBff::new(3, 32)),
    small_f = Interleave::new(ToyBff::new(3, 8))
);
partite_conformance!(il_ribbon_partite, Interleave::new(ToyRibbon::new(32)));
partite_conformance!(il_bff_partite, Interleave::new(ToyBff::new(3, 32)));

// Capability pass-through, checked at compile time (the negative half is CF1, CF2, CF6).
fn is_partite<T: Partite>() {}
fn is_sum<T: SumDecode>() {}
fn is_merge<T: Mergeable>() {}
fn is_pick<T: PickDecode>() {}

#[test]
fn capabilities_pass_through() {
    is_partite::<Interleave<ToyBff>>();
    is_partite::<Interleave<ToyRibbon>>();
    is_partite::<Interleave<ToyUnitPick>>();
    is_sum::<Interleave<ToyBff>>();
    is_sum::<Interleave<ToyRibbon>>();
    is_merge::<Interleave<ToyBff>>();
    is_pick::<Interleave<ToyUnitPick>>();
    // The Ribbon has non-unit coefficients, which is why Interleave<ToyRibbon> is not Mergeable.
    let k = Knobs::new("prop_interleave/caps", Tier::Tiny);
    keyword_pir_testkit::checks::capability::not_mergeable_has_nonunit(
        &Interleave::new(ToyRibbon::new(32)),
        &k,
    )
    .unwrap();
}

#[test]
fn a_malformed_public_gives_out_of_range_probes_instead_of_a_panic() {
    let a = Interleave::new(ToyBff::new(3, 32));
    let k = Knobs::new("prop_interleave/malformed", Tier::Tiny);
    let kv = SyntheticKv::new(50, 16, "mal");
    let codec = PayloadCodec::new(32, 16, k.space()).unwrap();
    let mut enc = a
        .encode(&kv, &codec, &mut BuildCtx::new(Seed::from_u64(1)))
        .unwrap();
    enc.public.d = 0;
    let mut probes = Vec::new();
    a.locate(&enc.public, b"key-1", &mut probes);
    assert_eq!(probes.len(), 3);
    assert!(probes.iter().all(|p| p.part == u32::MAX));
    assert!(a.geometry(&enc.public).part_lens.is_empty());
    assert_eq!(a.decode(&enc.public, b"key-1", &[&[0u16][..]; 3]), None);
}

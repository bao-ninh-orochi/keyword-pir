//! Property tests: arbitrary key sets round-trip through the adapter.
mod common;
use common::*;
use keyword_pir_core::*;
use keyword_pir_pla::Pla;
use proptest::collection::btree_set;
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

proptest! {
    #![proptest_config(fixed(24))]

    /// Every present key decodes to its value and a longer, hence absent, key does not,
    /// across key sets, `eps`, value sizes and seeds.
    #[test]
    fn arbitrary_key_sets_round_trip(
        keys in btree_set(proptest::collection::vec(any::<u8>(), 1..24), 13..120),
        eps in 0u32..6,
        value_bytes in 1u32..24,
        seed in any::<u64>(),
    ) {
        let d = (2 * eps + 3) as usize;
        prop_assume!(keys.len() >= d);
        let pairs: Vec<(Vec<u8>, Vec<u8>)> = keys
            .into_iter()
            .enumerate()
            .map(|(i, k)| {
                let v = (0..value_bytes).map(|j| (i as u32 * 7 + j) as u8).collect();
                (k, v)
            })
            .collect();
        let kv = VecKv::new(value_bytes as usize, pairs.clone()).unwrap();
        let a = Pla::new(eps, 40).unwrap();
        let c = codec(40, value_bytes);
        let enc = a.encode(&kv, &c, &mut BuildCtx::new(Seed::from_u64(seed))).unwrap();
        for (k, v) in &pairs {
            prop_assert_eq!(lookup(&a, &enc.public, &enc.db, k), Some(v.clone()));
        }
        let absent_key = vec![0xA5u8; 25];
        prop_assert_eq!(lookup(&a, &enc.public, &enc.db, &absent_key), None);
    }
}

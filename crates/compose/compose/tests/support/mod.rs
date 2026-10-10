//! Helpers shared by the compose claim tests.
#![allow(dead_code)]
use keyword_pir_core::rand_core::SeedableRng;
use keyword_pir_core::*;
use keyword_pir_testkit::SyntheticKv;
use rand_chacha::ChaCha20Rng;

pub fn rng(seed: u64) -> ChaCha20Rng {
    ChaCha20Rng::seed_from_u64(seed)
}

pub fn store(m: usize, tag: &str) -> SyntheticKv {
    SyntheticKv::new(m, 16, tag)
}

/// Set up a keyword PIR on `m` pairs with a fixed seed.
pub fn setup<K: KeywordPir>(k: &K, m: usize, seed: u64) -> (SyntheticKv, KeywordSetup<K>) {
    let kv = store(m, "claims");
    let mut ctx = BuildCtx::new(Seed::from_u64(seed));
    let s = k
        .setup(&kv, &mut ctx, &mut rng(seed ^ 0x55))
        .expect("setup");
    (kv, s)
}

/// One full keyword query: `Some(value)` or `None`.
pub fn ask<K: KeywordPir>(
    k: &K,
    s: &mut KeywordSetup<K>,
    key: &[u8],
    rng: &mut ChaCha20Rng,
) -> Result<Option<Vec<u8>>> {
    let (q, st) = k.query(&s.public, &mut s.client, key, rng)?;
    let a = k.answer(&s.public, &s.server, &q)?;
    k.recover(&s.public, &mut s.client, st, &a)
}

/// `log2(x)` of a linear probability, `-inf` for 0.
pub fn lg(x: f64) -> f64 {
    if x <= 0.0 {
        f64::NEG_INFINITY
    } else {
        x.min(1.0).log2()
    }
}

/// True if two log2 probabilities agree to 1e-9 (infinities must be equal).
pub fn same(a: f64, b: f64) -> bool {
    (a.is_infinite() && b.is_infinite() && a == b) || (a - b).abs() < 1e-9
}

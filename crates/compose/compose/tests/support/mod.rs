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

/// True above the Tiny tier. The 8-bit toy Ribbon band places only a few hundred keys in one lane (every
/// insertion has a constant chance of being dependent), so the lane tests that were sized for Tiny stores
/// widen the band and the row counts from Small on.
pub fn above_tiny() -> bool {
    keyword_pir_testkit::Tier::from_env() > keyword_pir_testkit::Tier::Tiny
}

/// The toy Ribbon lane structure at the width the tier needs: 8 bits at Tiny, 32 bits above.
pub fn lane() -> keyword_pir_testkit::toys::ToyRibbonLane {
    let l = keyword_pir_testkit::toys::ToyRibbonLane::new();
    if above_tiny() { l.with_beta(32) } else { l }
}

/// Rows of the single-lane placement: 400 at Tiny, one and a half rows per key of the tier's store above.
pub fn single_rho() -> u32 {
    if above_tiny() {
        let m =
            keyword_pir_testkit::Knobs::new("support", keyword_pir_testkit::Tier::Heavy).store_m();
        u32::try_from(m * 3 / 2).unwrap_or(u32::MAX)
    } else {
        400
    }
}

/// Rows of `WholeRows` with `RowShape::Explicit { stride: 16 }` over a `ToyRibbon` of the tier's store:
/// 25 at Tiny, enough to cover `1.7 m + 32 + 16` cells above.
pub fn explicit_rows() -> u32 {
    if above_tiny() {
        let m =
            keyword_pir_testkit::Knobs::new("support", keyword_pir_testkit::Tier::Heavy).store_m();
        u32::try_from((m * 17 / 10 + 64) / 16 + 1).unwrap_or(u32::MAX)
    } else {
        25
    }
}

//! The paper point m = 10^6, eps = 4 (D46): window 11, a map of about 311 kB.
mod common;
use common::*;
use keyword_pir_core::*;
use keyword_pir_pla::Pla;

/// Build at the paper scale with 4-byte values and check the segment count against the
/// KPIR-index baseline (12 959 segments, 311 016 B, xxh3 keys) and an independent model of
/// the learner (mean 12 970, sigma 45). The build itself verifies every key's error <= eps + 1.
#[test]
fn build_at_the_paper_point() {
    let a = Pla::new(4, 64).unwrap();
    let c = PayloadCodec::new(64, 4, PlainSpace::pow2(9).unwrap()).unwrap();
    let kv = store(1_000_000, 4);
    let enc = a
        .encode(&kv, &c, &mut BuildCtx::new(Seed::from_u64(1)))
        .unwrap();
    let segs = enc.public.num_segments();
    println!(
        "segments {segs} map_bytes {} attempts {}",
        enc.public.map_bytes(),
        enc.report.attempts
    );
    assert!((12_700..=13_300).contains(&segs), "{segs} segments");
    assert_eq!(enc.public.map_bytes(), 24 * segs);
    assert_eq!(enc.public.cells(), 1_000_000);
    for i in (0..1_000_000).step_by(997) {
        let key = format!("key-{i}").into_bytes();
        assert_eq!(
            lookup(&a, &enc.public, &enc.db, &key),
            Some(value_of(&kv, i))
        );
    }
}

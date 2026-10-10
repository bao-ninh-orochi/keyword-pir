//! Build success at the paper load and the false-positive rate against the claimed bound.
mod common;
use common::*;
use keyword_pir_core::*;
use keyword_pir_scf::{Scf, SegmentRule};

/// At load 0.9537 (the paper point) with arity 4 and bucket 1, builds at the test scale
/// succeed at the first attempt for every fixed seed tried (port map 2.5, measured 100/100
/// at segment 2^10 and 2^12), so the reseed loop is a rare safety net.
#[test]
fn build_success_at_the_paper_load() {
    let a = Scf::new(4, 1, 12, SegmentRule::Pow2AtMostLoad(0.96)).unwrap();
    let c = codec(12, 2);
    let m = 3906; // 4 * 2^10 * 0.9537
    assert_eq!(a.segment_for(m).unwrap(), 1 << 10);
    let kv = store(usize::try_from(m).unwrap(), 2);
    let (mut first, mut ok) = (0, 0);
    for s in 0..40 {
        if let Ok(e) = a.encode(&kv, &c, &mut BuildCtx::new(Seed::from_u64(s))) {
            ok += 1;
            first += usize::from(e.report.attempts == 1);
        }
    }
    assert_eq!((first, ok), (40, 40));
}

/// Absent keys decode with probability at most `xi_R` (stat; the testkit's A4 repeats this
/// with Clopper-Pearson). Fixed seed, six standard deviations of slack.
#[test]
fn absent_key_rate_stays_below_the_bound() {
    let a = Scf::new(4, 1, 10, SegmentRule::Pow2AtMostLoad(0.96)).unwrap();
    let c = codec(10, 2);
    let kv = store(3906, 2);
    let enc = a
        .encode(&kv, &c, &mut BuildCtx::new(Seed::from_u64(11)))
        .unwrap();
    let xi = a.bounds(&enc.public).log2_xi.log2().exp2();
    // d * b * (2^f + 2) / 4^f with f = 10, d * b = 4
    assert!((xi - 4.0 * 1026.0 / 1_048_576.0).abs() < 1e-12);
    let n = 1usize << 16;
    let hits = (0..n)
        .filter(|&i| lookup(&a, &enc.public, &enc.db, &absent(i)).is_some())
        .count();
    let mean = n as f64 * xi;
    assert!(
        hits as f64 <= mean + 6.0 * mean.sqrt(),
        "{hits} hits, bound mean {mean}"
    );
    assert!(hits > 0, "a 10-bit fingerprint must collide sometimes");
}

/// Zeroing every fingerprint field makes decode return None (K1).
#[test]
fn zeroed_fingerprints_decode_to_none() {
    let a = Scf::new(4, 2, 16, SegmentRule::Pow2AtMostLoad(0.9)).unwrap();
    let c = codec(16, 3);
    let kv = store(500, 3);
    let enc = a
        .encode(&kv, &c, &mut BuildCtx::new(Seed::from_u64(4)))
        .unwrap();
    let w = c.width() as usize;
    for i in 0..100 {
        let key = format!("key-{i}").into_bytes();
        let mut probes = Vec::new();
        a.locate(&enc.public, &key, &mut probes);
        let mut owned: Vec<Vec<u16>> = probes
            .iter()
            .map(|p| enc.db.cell(p).unwrap().to_vec())
            .collect();
        for cell in &mut owned {
            for slot in cell.chunks_exact_mut(w) {
                let mut v = vec![0u8; 3];
                c.value_into(slot, &mut v);
                c.encode(0, &v, slot).unwrap();
            }
        }
        let cells: Vec<&[u16]> = owned.iter().map(Vec::as_slice).collect();
        assert_eq!(a.decode(&enc.public, &key, &cells), None);
    }
}

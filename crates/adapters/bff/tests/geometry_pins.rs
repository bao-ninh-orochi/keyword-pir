// PORTED-FROM: LanePIR crates/lanepir-bff/tests/bff.rs @ 13b6a5a4cc3f17970893baf998638be9bd0509ad (Apache-2.0)
// Changed: only the geometry table, the expansion claim and the one-slot-per-consecutive-segment check are carried here (against the u64 `for_keys` and the open `bff/positions` label); retrieval, reseed, duplicate and exhaustion tests run through the adapter in `tests/roundtrip.rs`; the arity-4 plan figures are added.

//! Acceptance tests for the Binary Fuse Filter geometry (Graf-Lemire, arXiv:2201.01174,
//! Table 1) and the per-key position map.
//!
//! The pinned numeric table was produced by running the formulas and checked in as a regression
//! pin; the `m = 10^6` rows are independently documented (ChalametPIR's `db_size` at arity 3) and
//! match. A Python port of the formulas (prep S2) reproduces the whole table.
use keyword_pir_bff::{BffGeometry, positions};
use keyword_pir_hash::master_from_u64;

#[test]
fn geometry_matches_published_table() {
    // (m, (segment_len, segment_count, array_len))
    let arity3: [(u64, (u32, u32, u32)); 6] = [
        (1_000, (128, 9, 1_408)),
        (10_000, (512, 23, 12_800)),
        (100_000, (2_048, 56, 118_784)),
        (1_000_000, (8_192, 136, 1_130_496)),
        (10_000_000, (32_768, 342, 11_272_192)),
        (1 << 20, (8_192, 142, 1_179_648)),
    ];
    let arity4: [(u64, (u32, u32, u32)); 6] = [
        (1_000, (32, 40, 1_376)),
        (10_000, (256, 45, 12_288)),
        (100_000, (1_024, 107, 112_640)),
        (1_000_000, (4_096, 260, 1_077_248)),
        (10_000_000, (16_384, 654, 10_764_288)),
        (1 << 20, (4_096, 273, 1_130_496)),
    ];
    for (m, expected) in arity3 {
        let g = BffGeometry::for_keys(3, m).unwrap();
        assert_eq!(
            (g.segment_len(), g.segment_count(), g.array_len()),
            expected,
            "arity 3, m = {m}"
        );
    }
    for (m, expected) in arity4 {
        let g = BffGeometry::for_keys(4, m).unwrap();
        assert_eq!(
            (g.segment_len(), g.segment_count(), g.array_len()),
            expected,
            "arity 4, m = {m}"
        );
    }
}

#[test]
fn window_view_at_m_1e6() {
    // S = segment_count + arity - 1, tau = segment_len, d = arity, N = S * tau.
    let g3 = BffGeometry::for_keys(3, 1_000_000).unwrap();
    assert_eq!((g3.num_blocks(), g3.segment_len()), (138, 8_192));
    let g4 = BffGeometry::for_keys(4, 1_000_000).unwrap();
    assert_eq!((g4.num_blocks(), g4.segment_len()), (263, 4_096));
}

#[test]
fn expansion_matches_formula() {
    // 1.1305 at arity 3 and 1.0772 at arity 4 for m = 10^6 (tolerance 1e-3); m = 2^20 gives
    // exactly 1.125 at arity 3 (the size-factor floor).
    let m = 1_000_000u32;
    let g3 = BffGeometry::for_keys(3, u64::from(m)).unwrap();
    let e3 = f64::from(g3.array_len()) / f64::from(m);
    assert!((e3 - 1.1305).abs() < 1e-3, "arity 3 expansion {e3}");
    let g4 = BffGeometry::for_keys(4, u64::from(m)).unwrap();
    let e4 = f64::from(g4.array_len()) / f64::from(m);
    assert!((e4 - 1.0772).abs() < 1e-3, "arity 4 expansion {e4}");
    let g = BffGeometry::for_keys(3, 1 << 20).unwrap();
    assert_eq!(f64::from(g.array_len()) / f64::from(1u32 << 20), 1.125);
}

#[test]
fn positions_one_per_consecutive_segment() {
    for arity in [3u32, 4] {
        let geometry = BffGeometry::for_keys(arity, 5_000).unwrap();
        let seed = master_from_u64(123);
        for i in 0u64..2_000 {
            let pos = positions(&geometry, &seed, &i.to_le_bytes());
            for j in 0..arity {
                let slot = pos.slots[j as usize];
                assert_eq!(
                    slot / geometry.segment_len(),
                    pos.start_segment + j,
                    "key {i}, slot {j}"
                );
                assert!(slot < geometry.array_len(), "slot out of range for key {i}");
            }
            // One slot per consecutive segment also means the slots are pairwise distinct.
            let mut seen = pos.slots[..arity as usize].to_vec();
            seen.sort_unstable();
            seen.dedup();
            assert_eq!(seen.len(), arity as usize, "key {i}: slots collided");
        }
    }
}

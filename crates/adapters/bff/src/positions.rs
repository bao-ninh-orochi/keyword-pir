// PORTED-FROM: LanePIR crates/lanepir-bff/src/positions.rs @ 13b6a5a4cc3f17970893baf998638be9bd0509ad (Apache-2.0)
// Changed: the closed `Domain::BffPositions` becomes the open XOF label `bff/positions` (D77); the module docs are shortened; the slot derivation and the unit tests are unchanged, and a known-answer test against the hash crate's vectors is added.

//! A key's `arity` slots in `arity` consecutive segments (Graf-Lemire: "a key hashes to one cell
//! in each of `alpha` consecutive segments").
//!
//! One XOF per (attempt seed, key): `h0` is exactly uniform over the `segment_count * segment_len`
//! cells a starting segment may range over, `start_segment = h0 / segment_len`, and slot `j` takes
//! a fresh masked word from the same stream, `(start_segment + j) * segment_len + (word & (len - 1))`.
//!
//! # Invariants
//!
//! - `slots[j]` lies inside segment `start_segment + j`, so slots are strictly increasing and
//!   pairwise distinct (window condition W1).
//! - [`positions()`] is a pure function of `(geometry, seed, key)`: it never reads record contents.
use keyword_pir_hash::{Seed32, Xof};

use crate::geometry::BffGeometry;

/// The XOF domain of a key's slots.
pub const POSITIONS_LABEL: &str = "bff/positions";

/// A key's `arity` slot positions. Only `slots[..geometry.arity()]` is meaningful; the remaining
/// entries (arity is 3 or 4, never more than 4) are 0 filler.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BffPositions {
    /// The first of the `arity` consecutive segments this key touches; `slots[j]` lies in segment
    /// `start_segment + j`.
    pub start_segment: u32,
    /// The `arity` cell indices.
    pub slots: [u32; 4],
}

/// Computes a key's slot positions under `geometry`, keyed by `seed`, the seed of one build
/// attempt (a built filter stores the one that succeeded).
///
/// Opens one [`Xof`] over `("bff/positions", seed, 0, key)`. Never panics: the geometry's type
/// guarantees a non-empty range.
pub fn positions(geometry: &BffGeometry, seed: &Seed32, key: &[u8]) -> BffPositions {
    let mut xof = Xof::new(POSITIONS_LABEL, seed, 0, key);

    let range = u64::from(geometry.segment_count()) * u64::from(geometry.segment_len());
    debug_assert!(
        range >= 1,
        "a geometry has segment_count * segment_len >= 1"
    );
    // `below` only errors on an empty range, which the geometry's invariants rule out; `unwrap_or`
    // keeps that unreachable case infallible without a panic.
    let h0 = xof.below(range).unwrap_or(0);
    let start_segment = u32::try_from(h0 / u64::from(geometry.segment_len())).unwrap_or(0);

    let mask = geometry.segment_len() - 1;
    let mut slots = [0u32; 4];
    slots[0] = u32::try_from(h0).unwrap_or(0);
    for j in 1..geometry.arity() {
        let within_segment = u32::try_from(xof.next_u64() & u64::from(mask)).unwrap_or(0);
        slots[j as usize] = (start_segment + j) * geometry.segment_len() + within_segment;
    }

    BffPositions {
        start_segment,
        slots,
    }
}

#[cfg(test)]
mod tests {
    //! The acceptance-level check (one slot per consecutive segment over many keys, both arities)
    //! lives in `tests/geometry_pins.rs`. These unit tests pin the low-level mechanics.
    use super::*;

    #[test]
    fn is_deterministic_given_the_same_geometry_seed_and_key() {
        let geometry = BffGeometry::for_keys(3, 1_000).unwrap();
        let seed = [7u8; 32];
        let a = positions(&geometry, &seed, b"a key");
        let b = positions(&geometry, &seed, b"a key");
        assert_eq!(a, b);
    }

    #[test]
    fn different_keys_can_give_different_positions() {
        let geometry = BffGeometry::for_keys(3, 1_000).unwrap();
        let seed = [7u8; 32];
        let a = positions(&geometry, &seed, b"key one");
        let b = positions(&geometry, &seed, b"key two");
        assert_ne!(a, b, "two different keys produced identical positions");
    }

    #[test]
    fn every_slot_lies_inside_its_own_consecutive_segment() {
        for arity in [3u32, 4] {
            let geometry = BffGeometry::for_keys(arity, 20_000).unwrap();
            for i in 0u64..500 {
                let seed = [0x11u8; 32];
                let pos = positions(&geometry, &seed, &i.to_le_bytes());
                for j in 0..arity {
                    let slot = pos.slots[j as usize];
                    assert_eq!(slot / geometry.segment_len(), pos.start_segment + j);
                    assert!(slot < geometry.array_len());
                }
            }
        }
    }

    /// The hash crate's known answers (`kats.json`, `bff_positions_info`): seed 00..1f, arity 3,
    /// segment length 8192, 136 segments (the m = 10^6 geometry).
    #[test]
    fn slots_match_the_hash_crate_known_answers() {
        let mut seed = [0u8; 32];
        for (i, b) in seed.iter_mut().enumerate() {
            *b = u8::try_from(i).unwrap();
        }
        let g = BffGeometry::from_parts(3, 8192, 136).unwrap();
        let cases: [(&[u8], [u32; 3]); 3] = [
            (b"", [205_638, 219_987, 225_236]),
            (b"key", [1_099_261, 1_109_668, 1_115_530]),
            (&42u64.to_le_bytes(), [1_045_675, 1_052_552, 1_057_662]),
        ];
        for (key, slots) in cases {
            let p = positions(&g, &seed, key);
            assert_eq!(&p.slots[..3], &slots, "key {key:?}");
        }
    }
}

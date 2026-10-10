// PORTED-FROM: LanePIR crates/lanepir-bff/src/build.rs @ 13b6a5a4cc3f17970893baf998638be9bd0509ad (Apache-2.0)
// Changed: cells and records are `u16` with `wrapping_sub` and the `PlainSpace` mask (D5), so the `u32` accumulators and the plaintext-bit parameter disappear; one attempt is a free function over caller-supplied attempt seed and records (the adapter owns the reseeding loop, the attempt-seed labels and the phases); keys are `Vec<Vec<u8>>` filled from a `KvSource`; the duplicate check reports core-compatible `BffError`s; the peeling algorithm and the back-assignment are unchanged.

//! Peeling construction (Algorithm 1 of Graf-Lemire, condensed): repeatedly remove a key that is
//! currently the sole occupant of some cell, recording it and that cell, until every key is
//! removed or no such key remains; then walk the record in reverse, giving each recorded cell a
//! value that makes its key's equation hold.
//!
//! The "currently the sole occupant" test is a per-cell key count and an XOR of key indices, so a
//! cell with count 1 names its sole remaining key directly, with no per-cell set.
//!
//! # Invariants
//!
//! - Duplicate keys are detected once, up front: two identical keys share every slot under every
//!   seed, so no amount of reseeding ever peels them.
//! - Back-assignment writes each cell exactly once, walking peeled keys in the reverse of the order
//!   they were peeled in.
use keyword_pir_hash::Seed32;

use crate::error::BffError;
use crate::geometry::BffGeometry;
use crate::positions::{BffPositions, positions};

/// Sorts key indices by byte content and looks for adjacent equal keys.
pub(crate) fn check_duplicates(keys: &[Vec<u8>]) -> Result<(), BffError> {
    let mut order: Vec<usize> = (0..keys.len()).collect();
    order.sort_by(|&a, &b| keys[a].cmp(&keys[b]));
    for pair in order.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        if keys[a] == keys[b] {
            return Err(BffError::DuplicateKey {
                first: a.min(b),
                second: a.max(b),
            });
        }
    }
    Ok(())
}

/// One construction attempt: computes every key's positions under `attempt_seed`, peels, and on
/// full success back-assigns the `w`-wide rows in reverse peel order. `records` holds the `m * w`
/// payloads (each element below `mask + 1`). Returns the `array_len * w` cells, or `None` (never a
/// partial result) if peeling stalls before every key is placed, so the caller reseeds.
pub(crate) fn try_peel(
    geometry: &BffGeometry,
    keys: &[Vec<u8>],
    attempt_seed: &Seed32,
    records: &[u16],
    w: usize,
    mask: u16,
) -> Option<Vec<u16>> {
    let m = keys.len();
    let array_len = geometry.array_len() as usize;
    let arity = geometry.arity() as usize;

    let key_positions: Vec<BffPositions> = keys
        .iter()
        .map(|k| positions(geometry, attempt_seed, k))
        .collect();

    // `count[s]`: not-yet-peeled keys still touching cell `s`; `xor_key[s]`: the XOR of their
    // indices. Whenever `count[s] == 1`, `xor_key[s]` names the sole remaining key.
    let mut count = vec![0u32; array_len];
    let mut xor_key = vec![0u32; array_len];
    for (k, pos) in key_positions.iter().enumerate() {
        let k32 = u32::try_from(k).ok()?;
        for &slot in &pos.slots[..arity] {
            count[slot as usize] += 1;
            xor_key[slot as usize] ^= k32;
        }
    }

    let mut queue: Vec<u32> = (0..array_len)
        .filter(|&s| count[s] == 1)
        .map(|s| u32::try_from(s).unwrap_or(0))
        .collect();
    // `(key, slot)` in peel order. A queued cell can go stale before it is popped (its count drops
    // to 0), so the `count != 1` check below is not a redundant guard.
    let mut peel_order: Vec<(u32, u32)> = Vec::with_capacity(m);

    while let Some(slot) = queue.pop() {
        if count[slot as usize] != 1 {
            continue;
        }
        let k = xor_key[slot as usize];
        peel_order.push((k, slot));
        for &s in &key_positions[k as usize].slots[..arity] {
            count[s as usize] -= 1;
            xor_key[s as usize] ^= k;
            if count[s as usize] == 1 {
                queue.push(s);
            }
        }
    }

    if peel_order.len() != m {
        return None;
    }
    Some(back_assign(
        &peel_order,
        &key_positions,
        arity,
        records,
        w,
        mask,
        array_len,
    ))
}

/// Fills the cell array from a successful peel: walking `peel_order` in reverse, each key's
/// assigned cell is set to its record minus the current contents of its other `arity - 1` cells,
/// modulo `2^kappa`. When key `k` (peeled at forward position `t`) is processed, every other cell
/// in its position list either stays zero forever or belongs to a key peeled after `t` (processed
/// earlier in this reverse walk), so reading those cells already gives their final value.
fn back_assign(
    peel_order: &[(u32, u32)],
    key_positions: &[BffPositions],
    arity: usize,
    records: &[u16],
    w: usize,
    mask: u16,
    array_len: usize,
) -> Vec<u16> {
    let mut cells = vec![0u16; array_len * w];
    let mut acc = vec![0u16; w];

    for &(k, slot) in peel_order.iter().rev() {
        let record = &records[k as usize * w..(k as usize + 1) * w];
        let pos = &key_positions[k as usize];

        acc.copy_from_slice(record);
        for &other in &pos.slots[..arity] {
            if other == slot {
                continue;
            }
            let other_row = &cells[other as usize * w..other as usize * w + w];
            for (a, &c) in acc.iter_mut().zip(other_row) {
                *a = a.wrapping_sub(c);
            }
        }
        for v in &mut acc {
            *v &= mask;
        }
        cells[slot as usize * w..slot as usize * w + w].copy_from_slice(&acc);
    }
    cells
}

#[cfg(test)]
mod tests {
    //! Acceptance-level construction tests (retrieval, reseed, duplicate rejection, exhaustion)
    //! live in `tests/`, through the adapter. These unit tests pin `check_duplicates` and the peel
    //! on a tiny instance.
    use super::*;

    fn keys(ks: &[&[u8]]) -> Vec<Vec<u8>> {
        ks.iter().map(|k| k.to_vec()).collect()
    }

    #[test]
    fn check_duplicates_finds_a_repeated_key_regardless_of_position() {
        let err = check_duplicates(&keys(&[b"a", b"b", b"c", b"b"])).unwrap_err();
        assert_eq!(
            err,
            BffError::DuplicateKey {
                first: 1,
                second: 3
            }
        );
    }

    #[test]
    fn check_duplicates_accepts_all_distinct_keys() {
        assert!(check_duplicates(&keys(&[b"a", b"b", b"c", b"d"])).is_ok());
    }

    #[test]
    fn check_duplicates_accepts_the_empty_key_set() {
        assert!(check_duplicates(&[]).is_ok());
    }

    #[test]
    fn a_peeled_instance_satisfies_every_equation() {
        let m = 200usize;
        let geometry = BffGeometry::for_keys(3, m as u64).unwrap();
        let ks: Vec<Vec<u8>> = (0..m as u64).map(|i| i.to_le_bytes().to_vec()).collect();
        let w = 3usize;
        let mask = 511u16;
        let records: Vec<u16> = (0..m * w)
            .map(|i| u16::try_from((i * 37 + 5) % 512).unwrap())
            .collect();
        let cells = (0u8..50)
            .find_map(|s| try_peel(&geometry, &ks, &[s; 32], &records, w, mask).map(|c| (s, c)))
            .expect("some seed peels 200 keys");
        let (seed, cells) = cells;
        for (i, k) in ks.iter().enumerate() {
            let pos = positions(&geometry, &[seed; 32], k);
            for e in 0..w {
                let sum = pos.slots[..3]
                    .iter()
                    .fold(0u16, |a, &s| a.wrapping_add(cells[s as usize * w + e]))
                    & mask;
                assert_eq!(sum, records[i * w + e], "key {i} element {e}");
            }
        }
    }
}

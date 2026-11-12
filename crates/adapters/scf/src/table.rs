//! The segmented d-ary cuckoo table: insertion with kicks and exact rollback.
//!
//! Rewritten after RisePIR's `CuckooKVStore::insert` (4-ary, `store.rs`). Differences: the
//! kick walk draws from a caller-supplied seeded generator (the source used a thread-local
//! one, which breaks the determinism law S1); a slot holds the whole payload
//! `fp || value` as the `PayloadCodec` writes it, so the table is already the cell array;
//! rollback replays the kick swaps in reverse (a swap is its own inverse), so no payload is
//! stored for it.
use crate::hash::{MAX_ARITY, locals_from};
use keyword_pir_core::rand_core::Rng;

/// `fp` of an empty slot.
const EMPTY: u64 = 0;

/// The table. Bucket `g = j * segment + local` holds slots `g * bucket .. (g + 1) * bucket`;
/// slot `s` holds payload cells `(s % per_part) * w .. (s % per_part + 1) * w` of segment
/// vector `s / per_part`, where `per_part = segment * bucket`. The payload cells are kept as
/// one vector per segment so that they become the parts of the database without a copy.
pub(crate) struct Table {
    arity: usize,
    bucket: usize,
    segment: u32,
    w: usize,
    fps: Vec<u64>,
    cells: Vec<Vec<u16>>,
    /// Kicks performed by successful and failed insertions since the last `reset`.
    pub(crate) kicks: u64,
}

/// A uniform draw in `[0, n)`; the modulo bias is below `2^-56` for `n <= 8`.
fn below(rng: &mut impl Rng, n: usize) -> usize {
    let n = u64::try_from(n.max(1)).unwrap_or(1);
    usize::try_from(rng.next_u64() % n).unwrap_or(0)
}

impl Table {
    /// An empty table. The caller has checked `arity * segment * bucket * w` against the
    /// allocation limits.
    pub(crate) fn new(arity: usize, bucket: usize, segment: u32, w: usize) -> Self {
        let slots = arity * usize::try_from(segment).unwrap_or(0) * bucket;
        Table {
            arity,
            bucket,
            segment,
            w,
            fps: vec![EMPTY; slots],
            cells: (0..arity)
                .map(|_| vec![0; usize::try_from(segment).unwrap_or(0) * bucket * w])
                .collect(),
            kicks: 0,
        }
    }

    /// Empty the table, keeping the allocation.
    pub(crate) fn reset(&mut self) {
        self.fps.fill(EMPTY);
        for part in &mut self.cells {
            part.fill(0);
        }
        self.kicks = 0;
    }

    /// The payload cells: one vector per segment, `segment` buckets of `bucket * w` elements each.
    pub(crate) fn into_parts(self) -> Vec<Vec<u16>> {
        self.cells
    }

    fn global(&self, position: usize, local: u32) -> usize {
        position * usize::try_from(self.segment).unwrap_or(0) + usize::try_from(local).unwrap_or(0)
    }

    /// The payload cells of `slot`.
    fn payload_mut(&mut self, slot: usize) -> &mut [u16] {
        let per_part = usize::try_from(self.segment).unwrap_or(0) * self.bucket;
        let local = slot % per_part;
        &mut self.cells[slot / per_part][local * self.w..(local + 1) * self.w]
    }

    /// The payload cells of `slot`, read-only.
    #[cfg(test)]
    fn payload(&self, slot: usize) -> &[u16] {
        let per_part = usize::try_from(self.segment).unwrap_or(0) * self.bucket;
        let local = slot % per_part;
        &self.cells[slot / per_part][local * self.w..(local + 1) * self.w]
    }

    /// Put `(fp, payload)` into the first empty slot of bucket `g`.
    fn try_place(&mut self, g: usize, fp: u64, payload: &[u16]) -> bool {
        for s in 0..self.bucket {
            let slot = g * self.bucket + s;
            if self.fps[slot] == EMPTY {
                self.fps[slot] = fp;
                self.payload_mut(slot).copy_from_slice(payload);
                return true;
            }
        }
        false
    }

    /// Exchange the in-flight item with the occupant of `slot`.
    fn swap(&mut self, slot: usize, fp: &mut u64, payload: &mut [u16]) {
        std::mem::swap(&mut self.fps[slot], fp);
        self.payload_mut(slot).swap_with_slice(payload);
    }

    /// Insert `(fp, payload)` whose segment-local candidates are `cand`. On `false` (the kick
    /// budget ran out) the table is exactly as before the call. Candidates are tried in
    /// segment order; when all are full a random walk of at most `max_kicks` evictions starts
    /// at a random candidate.
    pub(crate) fn insert(
        &mut self,
        fp: u64,
        payload: &[u16],
        cand: &[u32; MAX_ARITY],
        max_kicks: u32,
        rng: &mut impl Rng,
    ) -> bool {
        for (j, &local) in cand.iter().take(self.arity).enumerate() {
            let g = self.global(j, local);
            if self.try_place(g, fp, payload) {
                return true;
            }
        }
        let mut cur_fp = fp;
        let mut cur_payload = payload.to_vec();
        let mut cur_pos = below(rng, self.arity);
        let mut cur_local = cand[cur_pos];
        let mut chain: Vec<usize> = Vec::new();
        for _ in 0..max_kicks {
            let slot = self.global(cur_pos, cur_local) * self.bucket + below(rng, self.bucket);
            self.swap(slot, &mut cur_fp, &mut cur_payload);
            chain.push(slot);
            self.kicks += 1;
            // The evicted item is in flight; its other candidates follow from `cur_local`.
            let all = locals_from(cur_pos, cur_local, cur_fp, self.segment, self.arity);
            for (p, &local) in all.iter().take(self.arity).enumerate() {
                if p != cur_pos {
                    let g = self.global(p, local);
                    if self.try_place(g, cur_fp, &cur_payload) {
                        return true;
                    }
                }
            }
            // All full: continue from a uniformly chosen other candidate.
            let mut next = below(rng, self.arity - 1);
            if next >= cur_pos {
                next += 1;
            }
            cur_pos = next;
            cur_local = all[next];
        }
        // Roll back: the swaps undone in reverse order restore the table and the new item.
        for &slot in chain.iter().rev() {
            self.swap(slot, &mut cur_fp, &mut cur_payload);
        }
        false
    }

    /// Occupied slots.
    #[cfg(test)]
    pub(crate) fn occupied(&self) -> usize {
        self.fps.iter().filter(|&&f| f != EMPTY).count()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hash::KeyHasher;
    use keyword_pir_core::rand_core::SeedableRng;
    use rand_chacha::ChaCha20Rng;

    fn fb(bits: u32) -> keyword_pir_hash::FingerprintBits {
        keyword_pir_hash::FingerprintBits::new(bits).unwrap()
    }

    const W: usize = 3;

    struct Item {
        fp: u64,
        cand: [u32; MAX_ARITY],
        payload: Vec<u16>,
    }

    fn item(h: &KeyHasher, i: u32, arity: usize) -> Item {
        let (fp, cand) = h.candidates(&i.to_le_bytes(), arity);
        let mut payload: Vec<u16> = (0..W)
            .map(|k| u16::try_from((i as usize * 31 + k * 7) % 512).unwrap())
            .collect();
        payload[0] = u16::try_from(fp & 511).unwrap();
        Item { fp, cand, payload }
    }

    fn holds(t: &Table, it: &Item) -> bool {
        (0..t.arity).any(|j| {
            let g = t.global(j, it.cand[j]);
            (0..t.bucket).any(|s| {
                let slot = g * t.bucket + s;
                t.fps[slot] == it.fp && t.payload(slot) == &it.payload[..]
            })
        })
    }

    #[test]
    fn kicking_under_load_4ary() {
        // load 0.9 at arity 4, bucket 1: kicks are needed and every key fits
        let (arity, bucket, segment) = (4, 1, 256u32);
        let h = KeyHasher::new(&[1; 32], fb(20), segment);
        let mut rng = ChaCha20Rng::from_seed([9; 32]);
        let mut t = Table::new(arity, bucket, segment, W);
        let items: Vec<Item> = (0..920).map(|i| item(&h, i, arity)).collect();
        for it in &items {
            assert!(t.insert(it.fp, &it.payload, &it.cand, 500, &mut rng));
        }
        assert!(t.kicks > 0);
        assert_eq!(t.occupied(), 920);
        assert!(items.iter().all(|it| holds(&t, it)));
    }

    #[test]
    fn rollback_restores_table_and_arity_3_with_buckets() {
        for (arity, bucket, segment, n) in [(4, 1, 4u32, 40), (3, 2, 8, 80), (2, 1, 2, 10)] {
            let h = KeyHasher::new(&[2; 32], fb(20), segment);
            let mut rng = ChaCha20Rng::from_seed([3; 32]);
            let mut t = Table::new(arity, bucket, segment, W);
            let (mut stored, mut failures) = (Vec::new(), 0);
            for i in 0..n {
                let it = item(&h, i, arity);
                let before = (t.fps.clone(), t.cells.clone());
                if t.insert(it.fp, &it.payload, &it.cand, 50, &mut rng) {
                    stored.push(it);
                } else {
                    failures += 1;
                    assert_eq!((&t.fps, &t.cells), (&before.0, &before.1), "no rollback");
                }
            }
            // the table cannot hold more than its slots, so the overfull fill must have failed
            assert!(failures > 0 && stored.len() <= arity * bucket * segment as usize);
            assert!(stored.iter().all(|it| holds(&t, it)));
        }
    }

    #[test]
    fn zero_kicks_disables_kicking_and_failed_then_successful_insert() {
        let h = KeyHasher::new(&[4; 32], fb(20), 1);
        let mut rng = ChaCha20Rng::from_seed([5; 32]);
        let mut t = Table::new(4, 1, 1, W);
        let items: Vec<Item> = (0..6).map(|i| item(&h, i, 4)).collect();
        // segment 1: every key has the same four buckets, so exactly 4 fit
        let ok: Vec<bool> = items
            .iter()
            .map(|it| t.insert(it.fp, &it.payload, &it.cand, 0, &mut rng))
            .collect();
        assert_eq!(ok, [true, true, true, true, false, false]);
        assert_eq!(t.kicks, 0);
        // with a budget the fifth still fails (table full) but leaves the table unchanged
        let before = (t.fps.clone(), t.cells.clone());
        assert!(!t.insert(items[4].fp, &items[4].payload, &items[4].cand, 20, &mut rng));
        assert_eq!((&t.fps, &t.cells), (&before.0, &before.1));
        t.reset();
        assert_eq!(t.occupied(), 0);
        assert!(t.insert(items[4].fp, &items[4].payload, &items[4].cand, 0, &mut rng));
    }

    #[test]
    fn deterministic_for_a_seed() {
        let run = |s: u8| {
            let h = KeyHasher::new(&[6; 32], fb(20), 64);
            let mut rng = ChaCha20Rng::from_seed([s; 32]);
            let mut t = Table::new(4, 1, 64, W);
            for i in 0..240 {
                let it = item(&h, i, 4);
                t.insert(it.fp, &it.payload, &it.cand, 500, &mut rng);
            }
            t.into_parts()
        };
        assert_eq!(run(1), run(1));
        assert_ne!(run(1), run(2));
    }
}

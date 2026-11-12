// PORTED-FROM: RisePIR crates/segmented-cuckoo/src/hash.rs @ fcfb2b540c1cfa92c2de5ec818db3aa9fc817395 (Apache-2.0)
// Changed: only the segmented d-ary slice is kept (the standard schemes, `xor3`/`xor4` and the separate 2/3/4-ary copies are dropped). The three XOR-offset multipliers are verbatim; four more odd 64-bit constants (splitmix64 and wyhash) extend the chain to arity 8. `hash_and_i1` (xxh3_128) is replaced by `KeyHasher`, two seeded SHAKE128 reads under the labels `scf/positions` and `scf/fingerprint`. Candidate lists are computed in segment-local `u32` coordinates; the caller adds `j * segment` in `u64` (an 8-ary table has more than 2^32 buckets). `extract_fingerprint` is verbatim. The source tests for the kept functions are carried and generalised over the arity.

//! Hashing of the segmented d-ary cuckoo table.
//!
//! A key has a fingerprint `fp` (never 0, which marks an empty slot) and a primary
//! index `i1` inside segment 0. The other candidates are a XOR chain in segment-local
//! coordinates, `i_{j+1} = i_j ^ h_j(fp)`, one candidate per segment. Because the chain
//! depends on `fp` only, any one candidate and `fp` recover all of them (partial-key
//! cuckoo hashing); the kick walk of the encoder relies on this.
//!
//! The item hash is seeded SHAKE128 (domain-separated by `keyword-pir-hash`), so
//! hash-flooding is answered by reseeding. The XOR offsets stay the multiply-shift
//! mixers of the source: they act on the fingerprint, which is already pseudorandom.
use keyword_pir_hash::{FingerprintBits, Seed32, derive_seed, fingerprint_with, hash_u64};

/// Largest supported arity `d`.
pub const MAX_ARITY: usize = 8;

/// Hash domain of the primary index.
pub(crate) const LABEL_POSITIONS: &str = "scf/positions";
/// Seed-derivation label of the fingerprint seed.
pub(crate) const LABEL_FINGERPRINT: &str = "scf/fingerprint";

/// Multipliers of the XOR offsets `h_1 .. h_7`. The first three are RisePIR's (MurmurHash3
/// fmix64 and `2^64 / phi`); the rest extend the chain to arity 8.
const MULTIPLIERS: [u64; MAX_ARITY - 1] = [
    0xff51afd7ed558ccd,
    0xc4ceb9fe1a85ec53,
    0x9e3779b97f4a7c15,
    0xbf58476d1ce4e5b9,
    0x94d049bb133111eb,
    0xa0761d6478bd642f,
    0xe7037ed1a0b428db,
];

/// XOR offset `h_{j+1}(fp)` in `[0, range)` (`j` in `0..MAX_ARITY - 1`): the high 32 bits of
/// the wrapping 64-bit product `fp * MULTIPLIERS[j]`, masked. `range` must be a power of two.
#[inline]
pub(crate) fn offset(j: usize, fp: u64, range: u32) -> u32 {
    let m = MULTIPLIERS.get(j).copied().unwrap_or(1);
    u32::try_from(fp.wrapping_mul(m) >> 32).unwrap_or(0) & range.wrapping_sub(1)
}

/// A non-zero fingerprint from 64 hash bits: the low `fingerprint_bits` bits, with 0 mapped
/// to 1 (0 marks an empty slot).
#[inline]
pub const fn extract_fingerprint(h: u64, fingerprint_bits: u32) -> u64 {
    let mask = if fingerprint_bits >= 64 {
        u64::MAX
    } else {
        (1u64 << fingerprint_bits) - 1
    };
    let mut fingerprint = h & mask;
    if fingerprint == 0 {
        fingerprint = 1;
    }
    fingerprint
}

/// Candidate buckets of a key, in segment-local coordinates (entry `j` is in segment `j`).
/// Entries at and beyond `arity` are 0.
pub(crate) fn locals(i1: u32, fp: u64, segment: u32, arity: usize) -> [u32; MAX_ARITY] {
    let mut out = [0u32; MAX_ARITY];
    let mut cur = i1;
    for (j, slot) in out.iter_mut().enumerate().take(arity) {
        if j > 0 {
            cur ^= offset(j - 1, fp, segment);
        }
        *slot = cur;
    }
    out
}

/// All candidates from one: the candidate in segment `position` is `local`. Walks the chain
/// back to `i1`, then rebuilds it forward.
pub(crate) fn locals_from(
    position: usize,
    local: u32,
    fp: u64,
    segment: u32,
    arity: usize,
) -> [u32; MAX_ARITY] {
    let mut i1 = local;
    for j in (1..=position.min(MAX_ARITY - 1)).rev() {
        i1 ^= offset(j - 1, fp, segment);
    }
    locals(i1, fp, segment, arity)
}

/// The seeded item hash of one table: fingerprint and primary index.
#[derive(Clone, Debug)]
pub(crate) struct KeyHasher {
    pos_seed: Seed32,
    fp_seed: Seed32,
    f: FingerprintBits,
    segment: u32,
}

impl KeyHasher {
    /// `seed` is the public per-attempt seed; the fingerprint seed is derived from it.
    pub(crate) fn new(seed: &Seed32, fingerprint_bits: FingerprintBits, segment: u32) -> Self {
        KeyHasher {
            pos_seed: *seed,
            fp_seed: derive_seed(seed, LABEL_FINGERPRINT),
            f: fingerprint_bits,
            segment,
        }
    }

    /// `(fp, i1)`: `fp` in `[1, 2^f - 1]`, `i1` in `[0, segment)`. The two use disjoint XOF
    /// domains, so they are independent.
    pub(crate) fn digest(&self, key: &[u8]) -> (u64, u32) {
        let raw = fingerprint_with(&self.fp_seed, key, self.f);
        let fp = extract_fingerprint(raw, self.f.get());
        let i1 = u32::try_from(
            hash_u64(LABEL_POSITIONS, &self.pos_seed, 0, key)
                & u64::from(self.segment.saturating_sub(1)),
        )
        .unwrap_or(0);
        (fp, i1)
    }

    /// Fingerprint and the `arity` local candidates.
    pub(crate) fn candidates(&self, key: &[u8], arity: usize) -> (u64, [u32; MAX_ARITY]) {
        let (fp, i1) = self.digest(key);
        (fp, locals(i1, fp, self.segment, arity))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fb(bits: u32) -> keyword_pir_hash::FingerprintBits {
        keyword_pir_hash::FingerprintBits::new(bits).unwrap()
    }

    const SEED: Seed32 = [7u8; 32];

    #[test]
    fn index_ranges_every_arity() {
        for arity in 2..=MAX_ARITY {
            let seg = 64u32;
            let h = KeyHasher::new(&SEED, fb(12), seg);
            for i in 0u32..1000 {
                let (fp, idx) = h.candidates(&i.to_le_bytes(), arity);
                assert_ne!(fp, 0);
                assert!(idx.iter().take(arity).all(|&x| x < seg));
                assert!(idx.iter().skip(arity).all(|&x| x == 0));
            }
        }
    }

    #[test]
    fn all_indices_round_trip_every_arity() {
        for arity in 2..=MAX_ARITY {
            let seg = 128u32;
            let h = KeyHasher::new(&SEED, fb(16), seg);
            for i in 0u32..1000 {
                let (fp, idx) = h.candidates(&i.to_le_bytes(), arity);
                for (pos, &cur) in idx.iter().take(arity).enumerate() {
                    assert_eq!(
                        locals_from(pos, cur, fp, seg, arity),
                        idx,
                        "i={i} pos={pos}"
                    );
                }
            }
        }
    }

    #[test]
    fn segment_of_one_is_degenerate_but_valid() {
        let h = KeyHasher::new(&SEED, fb(8), 1);
        let (fp, idx) = h.candidates(b"k", 4);
        assert!(fp >= 1);
        assert_eq!(idx, [0; MAX_ARITY]);
        assert_eq!(locals_from(3, 0, fp, 1, 4), idx);
    }

    #[test]
    fn offsets_differ() {
        let range = 256u32;
        let mut same = 0;
        for fp in 1u64..1000 {
            let o: Vec<u32> = (0..MAX_ARITY - 1).map(|j| offset(j, fp, range)).collect();
            if o[0] == o[1] || o[1] == o[2] || o[0] == o[2] {
                same += 1;
            }
        }
        assert!(same < 100, "too many offset collisions: {same}/999");
    }

    /// Fingerprints that differ only above bit 31 must map to different offsets: the high 32
    /// bits of the product feed the result (the low 32 bits of `a * C` depend only on the low
    /// 32 bits of `a`). Deterministic.
    #[test]
    fn offsets_spread_high_bit_only_differences() {
        let range = 1u32 << 20;
        let n = 200u64;
        for j in 0..MAX_ARITY - 1 {
            let mut same = 0u64;
            for i in 0..n {
                let a = i.wrapping_mul(0x9E37_79B9_7F4A_7C15) & 0xFFFF_FFFF;
                let b = a | (1u64 << 40);
                if offset(j, a, range) == offset(j, b, range) {
                    same += 1;
                }
            }
            assert!(same < n / 2, "offset {j}: {same}/{n} collided");
        }
    }

    #[test]
    fn extract_fingerprint_never_zero() {
        let h_zero_low: u64 = 0xDEAD_BEEF_0000_0000;
        assert_eq!(extract_fingerprint(h_zero_low, 12), 1);
        assert_eq!(extract_fingerprint(h_zero_low, 32), 1);
        assert_eq!(extract_fingerprint(0, 64), 1);
    }

    #[test]
    fn extract_fingerprint_masks_correctly() {
        let h: u64 = 0x0000_0000_FFFF_FFFF;
        assert_eq!(extract_fingerprint(h, 8), 0xFF);
        assert_eq!(extract_fingerprint(h, 12), 0xFFF);
        assert_eq!(extract_fingerprint(h, 32), 0xFFFF_FFFF);
        for f in 33u32..=64 {
            let expected = if f == 64 { u64::MAX } else { (1u64 << f) - 1 };
            assert_eq!(extract_fingerprint(u64::MAX, f), expected, "f={f}");
        }
    }

    #[test]
    fn digest_is_seeded_and_fingerprints_stay_in_range() {
        let a = KeyHasher::new(&[1u8; 32], fb(10), 1024);
        let b = KeyHasher::new(&[2u8; 32], fb(10), 1024);
        let mut differ = 0;
        for i in 0u32..500 {
            let k = i.to_le_bytes();
            let (fa, ia) = a.digest(&k);
            let (fb, ib) = b.digest(&k);
            assert!((1..1024).contains(&fa) && ia < 1024);
            if (fa, ia) != (fb, ib) {
                differ += 1;
            }
        }
        assert!(differ > 490);
    }
}

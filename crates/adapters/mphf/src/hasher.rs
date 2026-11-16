//! The seeded hash family handed to `ph`.
//!
//! `ph` hashes a key together with a per-level seed. Its default family (with default features off) is the standard
//! library's `DefaultHasher`, whose algorithm and byte order are not part of any stability promise; a serialized
//! MPHF would then depend on the compiler and the platform. The keys here are 64-bit digests that are already
//! uniform, so a fixed splitmix64-style mixer is enough, and it makes the serialized form independent of both.
use keyword_pir_core::num::u64_of;
use ph::BuildSeededHasher;
use std::hash::Hasher;

/// The splitmix64 finalizer.
#[inline]
fn mix(mut z: u64) -> u64 {
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

/// `BuildSeededHasher` for 64-bit digests: `h(x, seed) = mix(mix(seed ^ C) ^ x)`.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct DigestBuild;

/// The hasher of [`DigestBuild`].
pub(crate) struct DigestHasher(u64);

impl Hasher for DigestHasher {
    #[inline]
    fn finish(&self) -> u64 {
        self.0
    }

    fn write(&mut self, bytes: &[u8]) {
        for chunk in bytes.chunks(8) {
            let mut b = [0u8; 8];
            if let Some(dst) = b.get_mut(..chunk.len()) {
                dst.copy_from_slice(chunk);
            }
            self.write_u64(u64::from_le_bytes(b));
        }
        self.write_u64(u64_of(bytes.len()));
    }

    #[inline]
    fn write_u64(&mut self, x: u64) {
        self.0 = mix(self.0 ^ x);
    }
}

impl BuildSeededHasher for DigestBuild {
    type Hasher = DigestHasher;

    #[inline]
    fn build_hasher(&self, seed: u64) -> DigestHasher {
        DigestHasher(mix(seed ^ 0x9e37_79b9_7f4a_7c15))
    }
}

// PORTED-FROM: LanePIR crates/lanepir-hash/src/derive.rs @ 13b6a5a4cc3f17970893baf998638be9bd0509ad (Apache-2.0)
// Changed: rewritten around the open label registry (D77): `HashSeeds`, `BandDigest`, `band`, `public_lane` and `labels` removed (they move to the ribbon and compose crates); `derive_seed` takes `&str` and uses domain `"seed"`; `derive_seed_indexed` uses domain `"seed/indexed"`; `master_from_u64` key is `keyword-pir/master-u64`; `fingerprint` takes a bare seed and uses domain `"fingerprint"`; `hash_u64` and `hash_below` added; `FingerprintBits`, `fingerprint_with` and `hash_below_nonzero` add infallible entry points (same draws, same values) and `fingerprint` and `hash_below` wrap them.

//! Keyed derivations built on [`crate::xof::Xof`]: child-seed derivation,
//! fingerprints, and one-shot hash-to-integer helpers.
//!
//! This crate generates no randomness: every seed a derivation consumes is
//! caller-supplied. Adapters derive their own sub-seeds with
//! [`derive_seed`] and [`derive_seed_indexed`] under labels they own
//! (convention `"<plugin>/<role>"`); nothing here lists them.

use crate::error::HashError;
use crate::xof::{Seed32, Xof};
use std::num::NonZeroU64;

/// Domain of [`derive_seed`] and [`master_from_u64`].
const DOMAIN_SEED: &str = "seed";
/// Domain of [`derive_seed_indexed`], distinct from [`DOMAIN_SEED`] so that
/// `derive_seed(m, l)` never equals `derive_seed_indexed(m, l, 0)`.
const DOMAIN_SEED_INDEXED: &str = "seed/indexed";
/// Reserved domain of [`fingerprint`].
const DOMAIN_FINGERPRINT: &str = "fingerprint";
/// Key of [`master_from_u64`].
const MASTER_U64_KEY: &[u8] = b"keyword-pir/master-u64";

fn first_32(xof: &mut Xof) -> Seed32 {
    let mut out = [0u8; 32];
    xof.read(&mut out);
    out
}

/// A fingerprint width `f` in `1..=64`: fingerprints are drawn into a `u64`.
///
/// The invalid widths are unrepresentable, so [`fingerprint_with`] cannot fail; validate once, where the width
/// enters (an adapter's constructor, a payload codec), with [`FingerprintBits::new`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct FingerprintBits(u8);

impl FingerprintBits {
    /// The widest fingerprint, 64 bits.
    pub const MAX: FingerprintBits = FingerprintBits(64);

    /// `bits` as a fingerprint width.
    ///
    /// # Errors
    ///
    /// [`HashError::FingerprintBitsOutOfRange`] if `bits` is not in `1..=64`.
    pub fn new(bits: u32) -> Result<Self, HashError> {
        match u8::try_from(bits) {
            Ok(b) if (1..=64).contains(&b) => Ok(FingerprintBits(b)),
            _ => Err(HashError::FingerprintBitsOutOfRange { got: bits }),
        }
    }

    /// The width in bits, in `1..=64`.
    #[must_use]
    pub const fn get(self) -> u32 {
        self.0 as u32
    }
}

/// A key's fingerprint `fp(k) ∈ {0,1}^f`: the first `u64` of the stream in
/// the reserved domain `"fingerprint"`, masked to the low `f` bits.
///
/// Adapters pass an adapter-derived seed (for example
/// `ctx.seed().derive("<adapter>/fingerprint")`), so the fingerprint is an
/// independent random oracle from every placement hash.
#[must_use]
pub fn fingerprint_with(seed: &Seed32, key: &[u8], bits: FingerprintBits) -> u64 {
    let raw = Xof::new_reserved(DOMAIN_FINGERPRINT, seed, 0, key).next_u64();
    let mask = if bits.get() == 64 {
        u64::MAX
    } else {
        (1u64 << bits.get()) - 1
    };
    raw & mask
}

/// [`fingerprint_with`] for a width that has not been validated yet.
///
/// # Errors
///
/// [`HashError::FingerprintBitsOutOfRange`] if `bits ∉ 1..=64`.
pub fn fingerprint(seed: &Seed32, key: &[u8], bits: u32) -> Result<u64, HashError> {
    Ok(fingerprint_with(seed, key, FingerprintBits::new(bits)?))
}

/// Derives a child seed from `master` under `label`: the first 32 bytes of
/// the stream in domain `"seed"` keyed by `master`, with index 0 and key
/// `label`.
#[must_use]
pub fn derive_seed(master: &Seed32, label: &str) -> Seed32 {
    first_32(&mut Xof::new_reserved(
        DOMAIN_SEED,
        master,
        0,
        label.as_bytes(),
    ))
}

/// Derives an indexed child seed from `master` under `label` and `index`:
/// the first 32 bytes of the stream in domain `"seed/indexed"` keyed by
/// `master`, with the given index and key `label`. Used wherever one label
/// needs more than one derived seed (build attempts, partitions).
#[must_use]
pub fn derive_seed_indexed(master: &Seed32, label: &str, index: u64) -> Seed32 {
    first_32(&mut Xof::new_reserved(
        DOMAIN_SEED_INDEXED,
        master,
        index,
        label.as_bytes(),
    ))
}

/// Turns a `u64` configuration seed into a 256-bit master seed: the first
/// 32 bytes of the stream in domain `"seed"` keyed by the all-zero seed,
/// with index `seed` and key `b"keyword-pir/master-u64"`.
#[must_use]
pub fn master_from_u64(seed: u64) -> Seed32 {
    first_32(&mut Xof::new_reserved(
        DOMAIN_SEED,
        &[0u8; 32],
        seed,
        MASTER_U64_KEY,
    ))
}

/// The first `u64` of the stream `Xof::new(domain, seed, index, key)`.
/// `domain` must not be one of [`crate::RESERVED_DOMAINS`] (`debug_assert!`, see [`Xof::new`]).
#[must_use]
pub fn hash_u64(domain: &str, seed: &Seed32, index: u64, key: &[u8]) -> u64 {
    Xof::new(domain, seed, index, key).next_u64()
}

/// A value exactly uniform on `[0, n)` from the stream
/// `Xof::new(domain, seed, index, key)`, by [`Xof::below_nonzero`]: the range is non-empty by type, so this
/// cannot fail. `domain` must not be one of [`crate::RESERVED_DOMAINS`] (`debug_assert!`, see [`Xof::new`]).
#[must_use]
pub fn hash_below_nonzero(
    domain: &str,
    seed: &Seed32,
    index: u64,
    key: &[u8],
    n: NonZeroU64,
) -> u64 {
    Xof::new(domain, seed, index, key).below_nonzero(n)
}

/// [`hash_below_nonzero`] for a range that may be empty.
///
/// A value exactly uniform on `[0, n)` from the stream
/// `Xof::new(domain, seed, index, key)`, by [`Xof::below`]. `domain` must not be one
/// of [`crate::RESERVED_DOMAINS`] (`debug_assert!`, see [`Xof::new`]).
///
/// # Errors
///
/// [`HashError::EmptyRange`] if `n == 0`.
pub fn hash_below(
    domain: &str,
    seed: &Seed32,
    index: u64,
    key: &[u8],
    n: u64,
) -> Result<u64, HashError> {
    Xof::new(domain, seed, index, key).below(n)
}

#[cfg(test)]
mod tests {
    //! The infallible entry points are the checked ones with the error case removed: same stream, same values.
    use super::*;

    #[test]
    fn fingerprint_bits_accepts_exactly_1_to_64() {
        assert!(FingerprintBits::new(0).is_err());
        for bits in [65, 255, 256, 257, u32::MAX] {
            assert_eq!(
                FingerprintBits::new(bits),
                Err(HashError::FingerprintBitsOutOfRange { got: bits })
            );
        }
        for bits in 1..=64 {
            assert_eq!(FingerprintBits::new(bits).unwrap().get(), bits);
        }
        assert_eq!(FingerprintBits::MAX.get(), 64);
    }

    #[test]
    fn the_infallible_entry_points_match_the_checked_ones() {
        let seed = [9u8; 32];
        for bits in 1..=64 {
            let fb = FingerprintBits::new(bits).unwrap();
            assert_eq!(
                fingerprint(&seed, b"key", bits).unwrap(),
                fingerprint_with(&seed, b"key", fb)
            );
        }
        for n in [1u64, 2, 7, 1 << 40, u64::MAX] {
            let nz = NonZeroU64::new(n).unwrap();
            assert_eq!(
                hash_below("test/range", &seed, 3, b"k", n).unwrap(),
                hash_below_nonzero("test/range", &seed, 3, b"k", nz)
            );
            let (mut a, mut b) = (
                Xof::new("test/range", &seed, 0, b"k"),
                Xof::new("test/range", &seed, 0, b"k"),
            );
            assert_eq!(a.below(n).unwrap(), b.below_nonzero(nz));
            // the stream position afterwards is the same too
            assert_eq!(a.next_u64(), b.next_u64());
        }
    }
}

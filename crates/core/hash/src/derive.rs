// PORTED-FROM: LanePIR crates/lanepir-hash/src/derive.rs @ 13b6a5a4cc3f17970893baf998638be9bd0509ad (Apache-2.0)
// Changed: rewritten around the open label registry (D77): `HashSeeds`, `BandDigest`, `band`, `public_lane` and `labels` removed (they move to the ribbon and compose crates); `derive_seed` takes `&str` and uses domain `"seed"`; `derive_seed_indexed` uses domain `"seed/indexed"`; `master_from_u64` key is `keyword-pir/master-u64`; `fingerprint` takes a bare seed and uses domain `"fingerprint"`; `hash_u64` and `hash_below` added.

//! Keyed derivations built on [`crate::xof::Xof`]: child-seed derivation,
//! fingerprints, and one-shot hash-to-integer helpers.
//!
//! This crate generates no randomness: every seed a derivation consumes is
//! caller-supplied. Adapters derive their own sub-seeds with
//! [`derive_seed`] and [`derive_seed_indexed`] under labels they own
//! (convention `"<plugin>/<role>"`); nothing here lists them.

use crate::error::HashError;
use crate::xof::{Seed32, Xof};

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

/// A key's fingerprint `fp(k) ∈ {0,1}^f`: the first `u64` of the stream in
/// the reserved domain `"fingerprint"`, masked to the low `f` bits.
///
/// Adapters pass an adapter-derived seed (for example
/// `ctx.seed().derive("<adapter>/fingerprint")`), so the fingerprint is an
/// independent random oracle from every placement hash.
///
/// # Errors
///
/// [`HashError::FingerprintBitsOutOfRange`] if `bits ∉ 1..=64`.
pub fn fingerprint(seed: &Seed32, key: &[u8], bits: u32) -> Result<u64, HashError> {
    if !(1..=64).contains(&bits) {
        return Err(HashError::FingerprintBitsOutOfRange { got: bits });
    }
    let raw = Xof::new_reserved(DOMAIN_FINGERPRINT, seed, 0, key).next_u64();
    let mask = if bits == 64 {
        u64::MAX
    } else {
        (1u64 << bits) - 1
    };
    Ok(raw & mask)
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

//! Leaf crate: SHAKE128 XOF, the open registry of domain labels,
//! fingerprints and seed derivation.
//!
//! Every hashed message is `"keyword-pir/v1" ‖ le64(len(domain)) ‖ domain ‖
//! seed (32 B) ‖ le64(index) ‖ le64(len(key)) ‖ key`, squeezed from SHAKE128.
//! A domain is any `&str`; there is no enum and no central list of labels.
//! The labels `"seed"`, `"seed/indexed"` and `"fingerprint"`
//! ([`RESERVED_DOMAINS`]) are reserved for this crate's own functions; the
//! public constructors reject them in debug builds.
//!
//! ```
//! use keyword_pir_hash::{derive_seed, hash_below, master_from_u64};
//!
//! let master = master_from_u64(7);
//! let child = derive_seed(&master, "demo/child");
//! let slot = hash_below("demo/slot", &child, 0, b"key", 100).unwrap();
//! assert!(slot < 100);
//! ```
#![warn(missing_debug_implementations)]

/// Keyed derivations: child seeds, fingerprints, one-shot hashes.
pub mod derive;
/// `HashError`, this crate's hand-rolled error type.
pub mod error;
/// Domain-separated SHAKE128 reader and exact rejection-sampled ranges.
pub mod xof;

pub use derive::{
    FingerprintBits, derive_seed, derive_seed_indexed, fingerprint, fingerprint_with, hash_below,
    hash_below_nonzero, hash_u64, master_from_u64,
};
pub use error::HashError;
pub use xof::{PROTOCOL_TAG, RESERVED_DOMAINS, Seed32, Xof};

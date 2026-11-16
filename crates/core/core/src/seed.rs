//! 32-byte seeds with a derivation tree (D10, D11).
use keyword_pir_hash::{derive_seed, derive_seed_indexed, master_from_u64};
use rand_core::SeedableRng;
use std::fmt;

/// The derivation labels the framework itself fixes (D10, D12). The registry of labels stays open: a plugin names its
/// own `<crate>/<role>` labels as constants next to their use. These three are shared between the compilers in
/// `keyword-pir-compose` and the tools that rebuild what a compiler builds (the zoo's shape probe, the CLI trace), so
/// they live here. The values are protocol constants: every derived seed, and so every pinned digest, depends on them.
pub mod labels {
    /// The child context in which a reduction encodes its adapter (`ctx.child(ADAPTER)`).
    pub const ADAPTER: &str = "adapter";
    /// The child context in which a reduction sets up its index PIR (`ctx.child(PIR)`).
    pub const PIR: &str = "pir";
    /// The child context of instance `j` of a partitioned construction (`ctx.child_indexed(PART, j)`).
    pub const PART: &str = "part";
}

/// 32-byte seed. `Debug` is redacted; no `Display`; no serde.
///
/// A seed is never a source of client secrets (rule S2): client-secret randomness comes from the `rng` argument
/// only. Server-private seeds (the lane map, the solver seed) stay out of `Public`.
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct Seed([u8; 32]);

impl fmt::Debug for Seed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Seed(..)")
    }
}

impl Seed {
    /// Wrap 32 bytes.
    #[must_use]
    pub const fn from_bytes(b: [u8; 32]) -> Self {
        Seed(b)
    }

    /// A seed for tests and benches: `x` expanded to 32 bytes by `master_from_u64`.
    #[must_use]
    pub fn from_u64(x: u64) -> Self {
        Seed(master_from_u64(x))
    }

    /// The raw bytes.
    #[must_use]
    pub fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }

    /// Child seed for `label` (no index: distinct from `derive_indexed(label, 0)`).
    ///
    /// Domain `"seed"` of `keyword-pir-hash` (D77): the first 32 bytes of the SHAKE128 stream keyed by `self`.
    #[must_use]
    pub fn derive(&self, label: &str) -> Seed {
        Seed(derive_seed(&self.0, label))
    }

    /// Child seed for `label` and `index` (instance j of a construction); domain `"seed/indexed"` (D77).
    #[must_use]
    pub fn derive_indexed(&self, label: &str, index: u64) -> Seed {
        Seed(derive_seed_indexed(&self.0, label, index))
    }

    /// Expand into a deterministic generator, e.g. `ChaCha20Rng`.
    #[must_use]
    pub fn expand<R: SeedableRng<Seed = [u8; 32]>>(&self) -> R {
        R::from_seed(self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rand_chacha::ChaCha20Rng;
    use rand_core::Rng;

    #[test]
    fn debug_is_redacted_and_expand_is_deterministic() {
        let s = Seed::from_u64(5);
        assert_eq!(format!("{s:?}"), "Seed(..)");
        let (mut a, mut b): (ChaCha20Rng, ChaCha20Rng) = (s.expand(), s.expand());
        assert_eq!(a.next_u64(), b.next_u64());
        assert_ne!(s.derive("x"), s.derive("y"));
        assert_ne!(s.derive_indexed("part", 0), s.derive_indexed("part", 1));
    }
}

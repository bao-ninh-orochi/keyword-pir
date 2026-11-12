// PORTED-FROM: LanePIR crates/lanepir-bench/src/workload.rs @ 13b6a5a4cc3f17970893baf998638be9bd0509ad (Apache-2.0)
// Changed: moved from the bench into the zoo so that the CLI builds the same store as the bench (F-TOOLB-04; the bytes of every key and value are unchanged). `SyntheticKv` implements `keyword_pir_core::KvSource` (fallible, D7) and draws value `i` from its own SHAKE128 stream keyed by `(domain, seed, i)` (D77) instead of seeking a ChaCha20 stream; keys stay `le64(i)` and absent keys `le64(m + j)`.

//! The one synthetic workload of the bench and the CLI (`workload = "synthetic"`): present keys are `le64(i)` for `i` in `[0, m)`, absent keys are
//! `le64(m + j)`, and value `i` is the first `value_bytes` bytes of the SHAKE128 stream over `("bench/value",
//! seed, i)`. A recipe's master seed alone therefore determines the whole workload, and any value is
//! readable without holding the store.

use keyword_pir_core::{Error, KvSource, Result, Seed};
use keyword_pir_hash::Xof;

/// The XOF domain of the values.
pub const VALUE_DOMAIN: &str = "bench/value";

/// `m` pairs of `value_bytes`-byte values; `O(value_bytes)` random access, nothing materialised.
#[derive(Clone, Debug)]
pub struct SyntheticKv {
    seed: [u8; 32],
    m: usize,
    value_bytes: usize,
}

impl SyntheticKv {
    /// A store of `m` pairs whose values come from `seed.derive("bench/values")`.
    #[must_use]
    pub fn new(seed: &Seed, m: usize, value_bytes: usize) -> Self {
        Self {
            seed: *seed.derive("bench/values").as_bytes(),
            m,
            value_bytes,
        }
    }

    /// The `i`-th value.
    #[must_use]
    pub fn value(&self, index: u64) -> Vec<u8> {
        let mut out = vec![0u8; self.value_bytes];
        Xof::new(VALUE_DOMAIN, &self.seed, index, b"").read(&mut out);
        out
    }

    /// The index of `key` if it is a present key `le64(i)` with `i < m`.
    #[must_use]
    pub fn index_of(&self, key: &[u8]) -> Option<u64> {
        let i = u64::from_le_bytes(key.try_into().ok()?);
        (i < u64::try_from(self.m).ok()?).then_some(i)
    }
}

/// `le64(i)`: present key `i`.
#[must_use]
pub fn key_bytes(index: u64) -> [u8; 8] {
    index.to_le_bytes()
}

/// `le64(m + j)`: absent key `j` against a store of `m` pairs.
#[must_use]
pub fn absent_key_bytes(m: u64, j: u64) -> [u8; 8] {
    m.wrapping_add(j).to_le_bytes()
}

impl KvSource for SyntheticKv {
    fn len(&self) -> usize {
        self.m
    }

    fn value_len(&self) -> usize {
        self.value_bytes
    }

    fn key_into(&self, index: usize, out: &mut Vec<u8>) -> Result<()> {
        if index >= self.m {
            return Err(oob(index, self.m));
        }
        out.clear();
        out.extend_from_slice(&key_bytes(u64::try_from(index).unwrap_or(u64::MAX)));
        Ok(())
    }

    fn value_into(&self, index: usize, out: &mut [u8]) -> Result<()> {
        if index >= self.m {
            return Err(oob(index, self.m));
        }
        if out.len() != self.value_bytes {
            return Err(Error::invalid("value buffer length"));
        }
        let i = u64::try_from(index).unwrap_or(u64::MAX);
        Xof::new(VALUE_DOMAIN, &self.seed, i, b"").read(out);
        Ok(())
    }
}

fn oob(index: usize, len: usize) -> Error {
    Error::IndexOutOfRange {
        what: "kv index",
        index: u64::try_from(index).unwrap_or(u64::MAX),
        bound: u64::try_from(len).unwrap_or(u64::MAX),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_values_and_absent_keys() {
        let kv = SyntheticKv::new(&Seed::from_u64(1), 10, 24);
        let (mut k, mut v) = (Vec::new(), vec![0u8; 24]);
        kv.key_into(3, &mut k).unwrap();
        kv.value_into(3, &mut v).unwrap();
        assert_eq!(k, 3u64.to_le_bytes());
        assert_eq!(v, kv.value(3));
        assert_ne!(kv.value(3), kv.value(4));
        assert_eq!(absent_key_bytes(10, 2), 12u64.to_le_bytes());
        assert!(kv.key_into(10, &mut k).is_err());
        assert!(kv.value_into(10, &mut v).is_err());
        assert!(kv.value_into(0, &mut v[..5]).is_err());
    }

    #[test]
    fn index_of_finds_exactly_the_present_keys() {
        let kv = SyntheticKv::new(&Seed::from_u64(1), 10, 8);
        assert_eq!(kv.index_of(&key_bytes(9)), Some(9));
        assert_eq!(kv.index_of(&absent_key_bytes(10, 0)), None);
        assert_eq!(kv.index_of(b"user:3"), None);
        assert_eq!(kv.index_of(&[1, 0, 0]), None);
    }

    #[test]
    fn the_seed_determines_the_workload() {
        let a = SyntheticKv::new(&Seed::from_u64(1), 5, 16);
        let b = SyntheticKv::new(&Seed::from_u64(1), 5, 16);
        let c = SyntheticKv::new(&Seed::from_u64(2), 5, 16);
        assert_eq!(a.value(2), b.value(2));
        assert_ne!(a.value(2), c.value(2));
    }
}

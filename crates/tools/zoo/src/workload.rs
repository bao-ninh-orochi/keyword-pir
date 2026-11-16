// PORTED-FROM: LanePIR crates/lanepir-bench/src/workload.rs @ 13b6a5a4cc3f17970893baf998638be9bd0509ad (Apache-2.0)
// Changed: moved from the bench into the zoo so that the CLI builds the same store as the bench (F-TOOLB-04; the bytes of every key and value are unchanged). `SyntheticKv` implements `keyword_pir_core::KvSource` (fallible, D7) and draws value `i` from its own SHAKE128 stream keyed by `(domain, seed, i)` (D77) instead of seeking a ChaCha20 stream; keys stay `le64(i)` and absent keys `le64(m + j)`; added `MaterializedKv`, the same store with its values built up front, for the timed Setup trials of the bench (F-BENA-17).

//! The one synthetic workload of the bench and the CLI (`workload = "synthetic"`): present keys are `le64(i)` for `i` in `[0, m)`, absent keys are
//! `le64(m + j)`, and value `i` is the first `value_bytes` bytes of the SHAKE128 stream over `("bench/value",
//! seed, i)`. A recipe's master seed alone therefore determines the whole workload, and any value is
//! readable without holding the store.

use keyword_pir_core::num::u64_of;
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

/// The seed label of the synthetic values: a store of seed `s` draws them from `s.derive(VALUES_LABEL)`.
pub const VALUES_LABEL: &str = "bench/values";

impl SyntheticKv {
    /// A store of `m` pairs whose values come from `seed.derive(VALUES_LABEL)`.
    #[must_use]
    pub fn new(seed: &Seed, m: usize, value_bytes: usize) -> Self {
        Self {
            seed: *seed.derive(VALUES_LABEL).as_bytes(),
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

/// The store of [`SyntheticKv`] with every value built up front: `m * value_bytes` bytes in one allocation.
///
/// Value `i` is byte for byte that of the [`SyntheticKv`] it was built from, and so is every key. The bench
/// hands this to the timed Setup trials, so the generation of the values (a SHAKE128 stream per value, plus a
/// buffer per value inside the adapter's reads) is harness work done once, untimed, and not part of the Setup
/// of the scheme (F-BENA-17); a server that sets up on stored values does not generate them.
#[derive(Clone, Debug)]
pub struct MaterializedKv {
    m: usize,
    value_bytes: usize,
    values: Vec<u8>,
}

impl MaterializedKv {
    /// Build every value of `kv`.
    ///
    /// # Errors
    /// [`Error::invalid`] if `m * value_bytes` overflows, and when the allocation is refused (nothing is
    /// allocated before the size is known, and the allocation is fallible).
    pub fn from_synthetic(kv: &SyntheticKv) -> Result<Self> {
        let total =
            kv.m.checked_mul(kv.value_bytes)
                .ok_or_else(|| Error::invalid("m * value_bytes overflows"))?;
        let mut values = Vec::new();
        values
            .try_reserve_exact(total)
            .map_err(|_| Error::invalid("the materialised store does not fit in memory"))?;
        values.resize(total, 0);
        if kv.value_bytes > 0 {
            for (i, out) in values.chunks_exact_mut(kv.value_bytes).enumerate() {
                let i = u64_of(i);
                Xof::new(VALUE_DOMAIN, &kv.seed, i, b"").read(out);
            }
        }
        Ok(Self {
            m: kv.m,
            value_bytes: kv.value_bytes,
            values,
        })
    }

    /// Bytes of the values (`m * value_bytes`).
    #[must_use]
    pub fn value_total_bytes(&self) -> usize {
        self.values.len()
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
        out.extend_from_slice(&key_bytes(u64_of(index)));
        Ok(())
    }

    fn value_into(&self, index: usize, out: &mut [u8]) -> Result<()> {
        if index >= self.m {
            return Err(oob(index, self.m));
        }
        if out.len() != self.value_bytes {
            return Err(Error::invalid("value buffer length"));
        }
        let i = u64_of(index);
        Xof::new(VALUE_DOMAIN, &self.seed, i, b"").read(out);
        Ok(())
    }
}

impl KvSource for MaterializedKv {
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
        out.extend_from_slice(&key_bytes(u64_of(index)));
        Ok(())
    }

    fn value_into(&self, index: usize, out: &mut [u8]) -> Result<()> {
        if index >= self.m {
            return Err(oob(index, self.m));
        }
        if out.len() != self.value_bytes {
            return Err(Error::invalid("value buffer length"));
        }
        let start = index * self.value_bytes;
        out.copy_from_slice(&self.values[start..start + self.value_bytes]);
        Ok(())
    }
}

fn oob(index: usize, len: usize) -> Error {
    Error::IndexOutOfRange {
        what: "kv index",
        index: u64_of(index),
        bound: u64_of(len),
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
    fn the_materialised_store_is_byte_for_byte_the_synthetic_one() {
        for (m, vb) in [(0, 8), (1, 1), (37, 24), (64, 256), (5, 0)] {
            let syn = SyntheticKv::new(&Seed::from_u64(9), m, vb);
            let mat = MaterializedKv::from_synthetic(&syn).unwrap();
            assert_eq!((mat.len(), mat.value_len()), (m, vb));
            assert_eq!(mat.value_total_bytes(), m * vb);
            let (mut ks, mut km) = (Vec::new(), Vec::new());
            let (mut vs, mut vm) = (vec![0u8; vb], vec![0u8; vb]);
            for i in 0..m {
                syn.key_into(i, &mut ks).unwrap();
                mat.key_into(i, &mut km).unwrap();
                assert_eq!(ks, km);
                syn.value_into(i, &mut vs).unwrap();
                mat.value_into(i, &mut vm).unwrap();
                assert_eq!(vs, vm, "value {i}");
                assert_eq!(vm, syn.value(i as u64));
            }
            assert!(mat.key_into(m, &mut km).is_err());
            assert!(mat.value_into(m, &mut vm).is_err());
        }
        let mat =
            MaterializedKv::from_synthetic(&SyntheticKv::new(&Seed::from_u64(1), 3, 4)).unwrap();
        assert!(
            mat.value_into(0, &mut [0u8; 3]).is_err(),
            "wrong buffer length"
        );
    }

    #[test]
    fn a_store_that_cannot_be_sized_is_a_typed_error_not_an_abort() {
        let huge = SyntheticKv::new(&Seed::from_u64(1), usize::MAX / 2, 4);
        assert!(MaterializedKv::from_synthetic(&huge).is_err());
        let big = SyntheticKv::new(&Seed::from_u64(1), usize::MAX / 8, 1);
        assert!(MaterializedKv::from_synthetic(&big).is_err());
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

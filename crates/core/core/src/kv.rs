// PORTED-FROM: LanePIR crates/lanepir-keyword/src/kv.rs @ 13b6a5a4cc3f17970893baf998638be9bd0509ad (Apache-2.0)
// Changed: `KvSource` is fallible (`Result<()>`) and `Sync` (union of LanePIR and interleaved-bff-pir, D7); `VecKv` kept with a key index; `SyntheticKv` is not ported (it lives in the testkit).

//! `KvSource`: the key-value input of keyword PIR (D7, D56).
use crate::error::{Error, Result};
use std::collections::HashMap;

/// Distinct keys; every value is `value_len()` bytes. Fallible and `Sync`.
pub trait KvSource: Sync {
    /// Number of pairs `m`.
    fn len(&self) -> usize;
    /// True if there are no pairs.
    fn is_empty(&self) -> bool {
        self.len() == 0
    }
    /// Bytes per value (the same for all values).
    fn value_len(&self) -> usize;
    /// Clear `out`, then write key `index`.
    fn key_into(&self, index: usize, out: &mut Vec<u8>) -> Result<()>;
    /// Write value `index` into `out`; `out.len() == value_len()`.
    fn value_into(&self, index: usize, out: &mut [u8]) -> Result<()>;
}

impl<K: KvSource + ?Sized> KvSource for &K {
    fn len(&self) -> usize {
        (**self).len()
    }
    fn is_empty(&self) -> bool {
        (**self).is_empty()
    }
    fn value_len(&self) -> usize {
        (**self).value_len()
    }
    fn key_into(&self, index: usize, out: &mut Vec<u8>) -> Result<()> {
        (**self).key_into(index, out)
    }
    fn value_into(&self, index: usize, out: &mut [u8]) -> Result<()> {
        (**self).value_into(index, out)
    }
}

/// An in-memory store with distinct keys and no dependencies.
#[derive(Clone, Debug)]
pub struct VecKv {
    keys: Vec<Vec<u8>>,
    values: Vec<u8>,
    value_len: usize,
    index: HashMap<Vec<u8>, usize>,
}

impl VecKv {
    /// Build from `(key, value)` pairs. Every value must have `value_len` bytes and keys must be distinct.
    pub fn new(value_len: usize, pairs: Vec<(Vec<u8>, Vec<u8>)>) -> Result<Self> {
        let mut keys = Vec::with_capacity(pairs.len());
        let mut values = Vec::with_capacity(pairs.len().saturating_mul(value_len));
        let mut index = HashMap::with_capacity(pairs.len());
        for (i, (k, v)) in pairs.into_iter().enumerate() {
            if v.len() != value_len {
                return Err(Error::ShapeMismatch {
                    what: "value length",
                    expected: u64::try_from(value_len).unwrap_or(u64::MAX),
                    got: u64::try_from(v.len()).unwrap_or(u64::MAX),
                });
            }
            if index.insert(k.clone(), i).is_some() {
                return Err(Error::invalid("duplicate key"));
            }
            keys.push(k);
            values.extend_from_slice(&v);
        }
        Ok(VecKv {
            keys,
            values,
            value_len,
            index,
        })
    }

    /// Ground-truth lookup (tests and the testkit's oracle).
    #[must_use]
    pub fn get(&self, key: &[u8]) -> Option<&[u8]> {
        let i = *self.index.get(key)?;
        self.values
            .get(i * self.value_len..(i + 1) * self.value_len)
    }
}

impl KvSource for VecKv {
    fn len(&self) -> usize {
        self.keys.len()
    }
    fn value_len(&self) -> usize {
        self.value_len
    }
    fn key_into(&self, index: usize, out: &mut Vec<u8>) -> Result<()> {
        let k = self
            .keys
            .get(index)
            .ok_or_else(|| oob(index, self.keys.len()))?;
        out.clear();
        out.extend_from_slice(k);
        Ok(())
    }
    fn value_into(&self, index: usize, out: &mut [u8]) -> Result<()> {
        if out.len() != self.value_len {
            return Err(Error::ShapeMismatch {
                what: "value buffer",
                expected: u64::try_from(self.value_len).unwrap_or(u64::MAX),
                got: u64::try_from(out.len()).unwrap_or(u64::MAX),
            });
        }
        // Bound the index first: then `index * value_len` cannot overflow, because
        // `values.len() == keys.len() * value_len`.
        if index >= self.keys.len() {
            return Err(oob(index, self.keys.len()));
        }
        let lo = index * self.value_len;
        let v = self
            .values
            .get(lo..lo + self.value_len)
            .ok_or_else(|| oob(index, self.keys.len()))?;
        out.copy_from_slice(v);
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
    use crate::error::ErrorKind;

    #[test]
    fn vec_kv() {
        let kv = VecKv::new(
            2,
            vec![(b"a".to_vec(), vec![1, 2]), (b"b".to_vec(), vec![3, 4])],
        )
        .unwrap();
        let (mut k, mut v) = (vec![9], [0u8; 2]);
        kv.key_into(1, &mut k).unwrap();
        kv.value_into(1, &mut v).unwrap();
        assert_eq!((k.as_slice(), v), (&b"b"[..], [3, 4]));
        assert_eq!(kv.get(b"a"), Some(&[1, 2][..]));
        assert!(kv.key_into(2, &mut k).is_err() && kv.value_into(2, &mut v).is_err());
        assert!(VecKv::new(2, vec![(b"a".to_vec(), vec![1])]).is_err());
        assert!(VecKv::new(1, vec![(b"a".to_vec(), vec![1]), (b"a".to_vec(), vec![2])]).is_err());
        let by_ref: &dyn KvSource = &&kv;
        assert_eq!(by_ref.len(), 2);
    }

    #[test]
    fn huge_and_zero_width_indices_are_out_of_range() {
        let kv = VecKv::new(2, vec![(b"a".to_vec(), vec![1, 2])]).unwrap();
        let mut v = [0u8; 2];
        for i in [1, 1usize << 63, usize::MAX / 2, usize::MAX] {
            assert_eq!(
                kv.value_into(i, &mut v).unwrap_err().kind(),
                ErrorKind::IndexOutOfRange
            );
        }
        // zero-width values: every index past `len` is still out of range
        let z = VecKv::new(0, vec![(b"a".to_vec(), vec![])]).unwrap();
        assert!(z.value_into(0, &mut []).is_ok());
        for i in [1, 5, usize::MAX] {
            assert_eq!(
                z.value_into(i, &mut []).unwrap_err().kind(),
                ErrorKind::IndexOutOfRange
            );
        }
    }
}

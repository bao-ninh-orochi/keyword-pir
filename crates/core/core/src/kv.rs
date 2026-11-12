// PORTED-FROM: LanePIR crates/lanepir-keyword/src/kv.rs @ 13b6a5a4cc3f17970893baf998638be9bd0509ad (Apache-2.0)
// Changed: `KvSource` is fallible (`Result<()>`) and `Sync` (union of LanePIR and interleaved-bff-pir, D7); `VecKv` kept with a key index; `SyntheticKv` is not ported (it lives in the testkit).

//! `KvSource`: the key-value input of keyword PIR (D7, D56).
use crate::error::{Error, Result};
use std::collections::HashMap;
use std::collections::hash_map::RandomState;
use std::hash::BuildHasher;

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
            if let Some(first) = index.insert(k.clone(), i) {
                return Err(duplicate_key(first, i));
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

/// The error for a repeated key (rule A7): `InvalidParams`, naming the positions of both copies.
///
/// Every duplicate-key check of the framework ([`KeySet`], [`first_duplicate`], [`check_distinct`], [`VecKv::new`])
/// reports through this one constructor.
#[must_use]
pub fn duplicate_key(first: usize, second: usize) -> Error {
    Error::invalid(format!("duplicate key at positions {first} and {second}"))
}

/// An open-addressing table of key positions, at most half full. It stores positions only; the caller supplies
/// the bytes of an earlier key (`key_at`), so the same table serves borrowed keys and the flat buffer of a
/// [`KeySet`].
struct Positions {
    slots: Vec<usize>,
    mask: usize,
    hasher: RandomState,
}

const EMPTY: usize = usize::MAX;

impl Positions {
    /// A table that holds `n` keys without growing.
    fn for_keys(n: usize) -> Self {
        let size = n
            .saturating_mul(2)
            .max(2)
            .checked_next_power_of_two()
            .unwrap_or(1 << (usize::BITS - 1));
        Positions {
            slots: vec![EMPTY; size],
            mask: size - 1,
            hasher: RandomState::new(),
        }
    }

    /// Record `key` as position `index`; `Some(first)` if an equal key sits at `first` already (then nothing is
    /// recorded). The caller keeps the number of recorded keys at most half the table size.
    fn insert<'k>(
        &mut self,
        key: &[u8],
        index: usize,
        key_at: impl Fn(usize) -> &'k [u8],
    ) -> Option<usize> {
        let mut at = usize::try_from(self.hasher.hash_one(key)).unwrap_or(0) & self.mask;
        loop {
            let slot = self.slots.get_mut(at)?;
            if *slot == EMPTY {
                *slot = index;
                return None;
            }
            if key_at(*slot) == key {
                return Some(*slot);
            }
            at = (at + 1) & self.mask;
        }
    }
}

/// The first repeated key of `keys` in index order, as `(first, second)` with `first < second`: `second` is the
/// earliest index whose key equals an earlier one. `None` if all keys are distinct.
///
/// The keys are borrowed, never copied: the work is one hash per key and a table of `2m` indices.
#[must_use]
pub fn first_duplicate<K: AsRef<[u8]>>(keys: &[K]) -> Option<(usize, usize)> {
    let mut table = Positions::for_keys(keys.len());
    for (i, key) in keys.iter().enumerate() {
        let key = key.as_ref();
        let seen = table.insert(key, i, |j| keys.get(j).map_or(&[][..], AsRef::as_ref));
        if let Some(first) = seen {
            return Some((first, i));
        }
    }
    None
}

/// A set of keys for the distinctness rule A7, fed in index order `0, 1, ..` while a store is read.
///
/// The key bytes go into one flat buffer, so inserting costs no allocation per key; the footprint is the key bytes
/// plus about four `u32` words per key (the end offset and the table slots), within the eight words per key that the
/// adapters count against [`crate::Limits`] before building one. Use [`first_duplicate`] when the keys are already
/// held as slices.
pub struct KeySet {
    data: Vec<u8>,
    ends: Vec<usize>,
    table: Positions,
}

impl KeySet {
    /// An empty set sized for `keys` keys (more are accepted; the table then grows).
    #[must_use]
    pub fn with_capacity(keys: usize) -> Self {
        KeySet {
            data: Vec::new(),
            ends: Vec::with_capacity(keys),
            table: Positions::for_keys(keys),
        }
    }

    /// Number of keys inserted so far.
    #[must_use]
    pub fn len(&self) -> usize {
        self.ends.len()
    }

    /// True if no key was inserted.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.ends.is_empty()
    }

    /// Insert `key`, the next in index order (its position is [`KeySet::len`]). A key equal to an earlier one is an
    /// `InvalidParams` error naming both positions ([`duplicate_key`]) and is not stored.
    pub fn insert(&mut self, key: &[u8]) -> Result<()> {
        let index = self.ends.len();
        if index.saturating_add(1).saturating_mul(2) > self.table.slots.len() {
            self.grow();
        }
        let (data, ends) = (&self.data, &self.ends);
        if let Some(first) = self
            .table
            .insert(key, index, |j| Self::key_in(data, ends, j))
        {
            return Err(duplicate_key(first, index));
        }
        self.data.extend_from_slice(key);
        self.ends.push(self.data.len());
        Ok(())
    }

    fn key_in<'a>(data: &'a [u8], ends: &[usize], j: usize) -> &'a [u8] {
        let start = j
            .checked_sub(1)
            .and_then(|p| ends.get(p))
            .copied()
            .unwrap_or(0);
        ends.get(j)
            .and_then(|&end| data.get(start..end))
            .unwrap_or(&[])
    }

    /// Double the table and re-enter every stored key (only when more keys arrive than the capacity hint said).
    fn grow(&mut self) {
        let mut table = Positions::for_keys(self.table.slots.len());
        for j in 0..self.ends.len() {
            let key = Self::key_in(&self.data, &self.ends, j);
            table.insert(key, j, |p| Self::key_in(&self.data, &self.ends, p));
        }
        self.table = table;
    }
}

impl std::fmt::Debug for KeySet {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("KeySet").field("keys", &self.len()).finish()
    }
}

/// Reject a store with a repeated key (rule A7): reads every key once, in index order, through
/// [`KvSource::key_into`] and returns [`duplicate_key`] for the first repeat. For a store whose keys the caller
/// reads anyway, feed a [`KeySet`] from that loop instead of paying a second pass.
pub fn check_distinct(kv: &dyn KvSource) -> Result<()> {
    let mut set = KeySet::with_capacity(kv.len());
    let mut key = Vec::new();
    for i in 0..kv.len() {
        kv.key_into(i, &mut key)?;
        set.insert(&key)?;
    }
    Ok(())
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

    fn keys(ks: &[&[u8]]) -> Vec<Vec<u8>> {
        ks.iter().map(|k| k.to_vec()).collect()
    }

    #[test]
    fn first_duplicate_reports_the_earliest_repeat_in_index_order() {
        assert_eq!(first_duplicate::<Vec<u8>>(&[]), None);
        assert_eq!(first_duplicate(&keys(&[b"a", b"b", b""])), None);
        assert_eq!(
            first_duplicate(&keys(&[b"a", b"b", b"c", b"b"])),
            Some((1, 3))
        );
        assert_eq!(first_duplicate(&keys(&[b"x", b"x", b"x"])), Some((0, 1)));
        assert_eq!(first_duplicate(&keys(&[b"", b"a", b""])), Some((0, 2)));
        // a key that is a prefix of another is a different key
        assert_eq!(first_duplicate(&keys(&[b"ab", b"a", b"abc"])), None);
    }

    #[test]
    fn key_set_matches_first_duplicate_and_grows_past_its_capacity_hint() {
        let mut set = KeySet::with_capacity(1);
        for i in 0u32..500 {
            set.insert(&i.to_le_bytes()).unwrap();
        }
        assert_eq!(set.len(), 500);
        let err = set.insert(&7u32.to_le_bytes()).unwrap_err();
        assert_eq!(err.kind(), ErrorKind::InvalidParams);
        assert_eq!(err.to_string(), duplicate_key(7, 500).to_string());
        // the rejected key was not stored, and the set still works
        assert_eq!(set.len(), 500);
        set.insert(&500u32.to_le_bytes()).unwrap();
        assert!(set.insert(&b""[..]).is_ok() && set.insert(&b""[..]).is_err());
    }

    #[test]
    fn check_distinct_reads_through_the_source() {
        let ok = VecKv::new(1, vec![(b"a".to_vec(), vec![1]), (b"b".to_vec(), vec![2])]).unwrap();
        assert!(check_distinct(&ok).is_ok());
        struct Twice;
        impl KvSource for Twice {
            fn len(&self) -> usize {
                3
            }
            fn value_len(&self) -> usize {
                0
            }
            fn key_into(&self, index: usize, out: &mut Vec<u8>) -> Result<()> {
                out.clear();
                out.push(u8::from(index == 1 || index == 2));
                Ok(())
            }
            fn value_into(&self, _: usize, _: &mut [u8]) -> Result<()> {
                Ok(())
            }
        }
        let err = check_distinct(&Twice).unwrap_err();
        assert_eq!(err.kind(), ErrorKind::InvalidParams);
        assert!(err.to_string().contains("positions 1 and 2"), "{err}");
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

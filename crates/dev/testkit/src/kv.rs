//! `SyntheticKv`: a deterministic key-value source for tests and benches (D78: it lives here, not in core).
use keyword_pir_core::{Error, KvSource, Result};
use keyword_pir_hash::{Xof, derive_seed, master_from_u64};

/// `m` pairs with keys `key-{i}` and pseudo-random `value_len`-byte values from a SHAKE128 stream keyed by `tag`.
/// Absent keys `absent-{i}` are guaranteed not to be in the store.
#[derive(Clone, Debug)]
pub struct SyntheticKv {
    m: usize,
    value_len: usize,
    seed: [u8; 32],
}

impl SyntheticKv {
    /// A store of `m` pairs; `tag` selects the value stream.
    pub fn new(m: usize, value_len: usize, tag: &str) -> Self {
        SyntheticKv {
            m,
            value_len,
            seed: derive_seed(&master_from_u64(7), tag),
        }
    }

    /// Key `i`.
    pub fn key(i: usize) -> Vec<u8> {
        format!("key-{i}").into_bytes()
    }

    /// The `i`-th key that is not in any `SyntheticKv`.
    pub fn absent_key(i: u64) -> Vec<u8> {
        format!("absent-{i}").into_bytes()
    }

    /// Value `i`.
    pub fn value(&self, i: usize) -> Vec<u8> {
        let mut v = vec![0u8; self.value_len];
        Xof::new(
            "testkit/kv-value",
            &self.seed,
            u64::try_from(i).unwrap_or(u64::MAX),
            b"",
        )
        .read(&mut v);
        v
    }
}

impl KvSource for SyntheticKv {
    fn len(&self) -> usize {
        self.m
    }

    fn value_len(&self) -> usize {
        self.value_len
    }

    fn key_into(&self, index: usize, out: &mut Vec<u8>) -> Result<()> {
        if index >= self.m {
            return Err(Error::IndexOutOfRange {
                what: "kv index",
                index: u64::try_from(index).unwrap_or(u64::MAX),
                bound: u64::try_from(self.m).unwrap_or(u64::MAX),
            });
        }
        out.clear();
        out.extend_from_slice(&Self::key(index));
        Ok(())
    }

    fn value_into(&self, index: usize, out: &mut [u8]) -> Result<()> {
        if index >= self.m || out.len() != self.value_len {
            return Err(Error::invalid("kv value request"));
        }
        out.copy_from_slice(&self.value(index));
        Ok(())
    }
}

/// A store that repeats key 0: for the duplicate-key edge case (A7). `VecKv` cannot build one.
#[derive(Clone, Debug)]
pub struct DupKv(pub SyntheticKv);

impl KvSource for DupKv {
    fn len(&self) -> usize {
        self.0.len().max(2)
    }

    fn value_len(&self) -> usize {
        self.0.value_len()
    }

    fn key_into(&self, index: usize, out: &mut Vec<u8>) -> Result<()> {
        self.0.key_into(if index == 1 { 0 } else { index }, out)
    }

    fn value_into(&self, index: usize, out: &mut [u8]) -> Result<()> {
        self.0
            .value_into(index.min(self.0.len().saturating_sub(1)), out)
    }
}

/// A store that reports `value_len` bytes more than the codec expects: for the wrong-value-length edge case.
#[derive(Clone, Debug)]
pub struct LongValueKv(pub SyntheticKv, pub usize);

impl KvSource for LongValueKv {
    fn len(&self) -> usize {
        self.0.len()
    }

    fn value_len(&self) -> usize {
        self.0.value_len() + self.1
    }

    fn key_into(&self, index: usize, out: &mut Vec<u8>) -> Result<()> {
        self.0.key_into(index, out)
    }

    fn value_into(&self, index: usize, out: &mut [u8]) -> Result<()> {
        let n = self.0.value_len();
        let v = self.0.value(index);
        out.iter_mut()
            .enumerate()
            .for_each(|(j, b)| *b = v.get(j % n.max(1)).copied().unwrap_or(0));
        Ok(())
    }
}

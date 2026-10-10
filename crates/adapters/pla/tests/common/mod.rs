//! Shared fixtures: a key-value store, an encode helper and a direct cell fetch.
#![allow(dead_code)]
use keyword_pir_core::*;

pub fn space() -> PlainSpace {
    PlainSpace::pow2(9).unwrap()
}

pub fn codec(f: u32, vb: u32) -> PayloadCodec {
    PayloadCodec::new(f, vb, space()).unwrap()
}

/// `n` distinct keys `key-<i>` with deterministic values of `vb` bytes.
pub fn store(n: usize, vb: usize) -> VecKv {
    let pairs = (0..n)
        .map(|i| {
            let key = format!("key-{i}").into_bytes();
            let val = (0..vb).map(|j| ((i * 131 + j * 17) % 251) as u8).collect();
            (key, val)
        })
        .collect();
    VecKv::new(vb, pairs).unwrap()
}

pub fn value_of(kv: &VecKv, i: usize) -> Vec<u8> {
    kv.get(format!("key-{i}").as_bytes()).unwrap().to_vec()
}

/// `locate`, fetch each probed cell directly from the encoded database, `decode`.
pub fn lookup<A: Adapter>(a: &A, pp: &A::Public, db: &RelaxedDb, key: &[u8]) -> Option<Vec<u8>> {
    let mut probes = Vec::new();
    a.locate(pp, key, &mut probes);
    assert_eq!(probes.len(), a.probes());
    let cells: Option<Vec<&[u16]>> = probes.iter().map(|p| db.cell(p)).collect();
    a.decode(pp, key, &cells?)
}

/// Keys that are not in any store built by `store`.
pub fn absent(i: usize) -> Vec<u8> {
    format!("absent-{i}").into_bytes()
}

/// A key-value source that repeats a key.
pub struct DupKv(pub VecKv, pub usize);

impl KvSource for DupKv {
    fn len(&self) -> usize {
        self.0.len()
    }
    fn value_len(&self) -> usize {
        self.0.value_len()
    }
    fn key_into(&self, index: usize, out: &mut Vec<u8>) -> Result<()> {
        // key `self.1` is served again at the last index
        let i = if index + 1 == self.0.len() {
            self.1
        } else {
            index
        };
        self.0.key_into(i, out)
    }
    fn value_into(&self, index: usize, out: &mut [u8]) -> Result<()> {
        self.0.value_into(index, out)
    }
}

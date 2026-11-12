//! Toy plugins (design `08` section 2): small, permanent subjects for the capability macros and the compose
//! tests, each with the deliberate bugs its negative controls need.
//!
//! | Toy | Capabilities |
//! |---|---|
//! | [`ToyBff`] | `Windowed`, `SumDecode`, `Mergeable` (all coefficients 1) |
//! | [`ToyRibbon`] | `Windowed`, `UnitWindowed`, `SumDecode`, **not** `Mergeable` (non-uniform coefficients, D43a) |
//! | [`ToyCuckoo`] | `Partite`, `PickDecode` |
//! | [`ToyUnitPick`] | `Windowed` (tau 1), `UnitWindowed`, `PickDecode` (the PLA stand-in, D84) |
//! | [`ToyRibbonLane`], [`ToyLaneStruct`] | `LaneStructure` |
//! | [`Lossy`] | pass-through that injects a known `delta_R` |
//! | [`ClaimSlotAligned`] | pass-through that claims `slot_aligned()` |
//! | [`FakeUnit`] | pass-through that lies about `UnitWindowed` |
use keyword_pir_core::lane::LaneRecords;
use keyword_pir_core::*;
use keyword_pir_hash::{FingerprintBits, fingerprint_with, hash_below_nonzero, hash_u64};
use std::num::NonZeroU64;

mod bff;
mod cuckoo;
mod lanes;
mod pass;
mod ribbon;
mod unitpick;

pub use bff::{BffFlaw, BffPublic, ToyBff};
pub use cuckoo::{CuckooFlaw, CuckooPublic, ToyCuckoo};
pub use lanes::{LaneFlaw, RBand, RLane, RibPublic, ToyLaneStruct, ToyRibbonLane, ULane};
pub use pass::{ClaimSlotAligned, FakeUnit, FlawedLinear, LinearFlaw, Lossy};
pub use ribbon::{RibbonFlaw, RibbonPublic, ToyRibbon};
pub use unitpick::{ToyUnitPick, UnitPickPublic};

/// The phase names an adapter may record with `BuildCtx::phase` (design 04 section 4); the `phase_log` check
/// rejects any other.
pub const DECLARED_PHASES: &[&str] = &[
    "fit",
    "place",
    "solve",
    "peel",
    "interleave",
    "lift",
    "expand",
    "hint",
];

pub(crate) fn h64(domain: &str, seed: &[u8; 32], index: u64, key: &[u8]) -> u64 {
    hash_u64(domain, seed, index, key)
}

/// Uniform on `0..n`; `0` when `n == 0`.
pub(crate) fn below(domain: &str, seed: &[u8; 32], index: u64, key: &[u8], n: u64) -> u64 {
    NonZeroU64::new(n).map_or(0, |n| hash_below_nonzero(domain, seed, index, key, n))
}

pub(crate) fn fp_of(seed: &[u8; 32], key: &[u8], f: FingerprintBits) -> u64 {
    fingerprint_with(seed, key, f)
}

/// A fingerprint that is never zero, so an empty cell never matches (law K1).
pub(crate) fn fp_nonzero(seed: &[u8; 32], key: &[u8], f: FingerprintBits) -> u64 {
    fp_of(seed, key, f).max(1)
}

pub(crate) fn log2_prob(v: f64) -> Log2Prob {
    Log2Prob::new(v).unwrap_or(Log2Prob::ZERO)
}

/// Keys and values of a store.
pub(crate) type Store = (Vec<Vec<u8>>, Vec<Vec<u8>>);

/// Keys and values of `kv`; rejects an empty store, duplicate keys and a value length the codec does not expect.
pub(crate) fn read_store(
    kv: &dyn KvSource,
    codec: &PayloadCodec,
    panic_on_dup: bool,
) -> Result<Store> {
    read_store_lenient(kv, codec, panic_on_dup, false)
}

/// [`read_store`] with the deliberate bug of `lenient_len`: a value of another length is cut or padded to the
/// codec's instead of rejected.
pub(crate) fn read_store_lenient(
    kv: &dyn KvSource,
    codec: &PayloadCodec,
    panic_on_dup: bool,
    lenient_len: bool,
) -> Result<Store> {
    if kv.is_empty() {
        return Err(Error::invalid("empty store"));
    }
    if !lenient_len && u32::try_from(kv.value_len()).ok() != Some(codec.value_bytes()) {
        return Err(Error::ShapeMismatch {
            what: "value length",
            expected: u64::from(codec.value_bytes()),
            got: u64::try_from(kv.value_len()).unwrap_or(u64::MAX),
        });
    }
    let mut seen = keyword_pir_core::KeySet::with_capacity(kv.len());
    let (mut keys, mut values) = (Vec::with_capacity(kv.len()), Vec::with_capacity(kv.len()));
    for i in 0..kv.len() {
        let mut k = Vec::new();
        kv.key_into(i, &mut k)?;
        let mut v = vec![0u8; kv.value_len()];
        kv.value_into(i, &mut v)?;
        v.resize(codec.value_bytes() as usize, 0);
        if let Err(e) = seen.insert(&k) {
            if panic_on_dup {
                panic!("toy adapter flaw: duplicate key");
            }
            return Err(e);
        }
        keys.push(k);
        values.push(v);
    }
    Ok((keys, values))
}

/// `fp || v` payloads, `m * w` elements.
pub(crate) fn pack(codec: &PayloadCodec, fps: &[u64], values: &[Vec<u8>]) -> Result<Vec<u16>> {
    let w = codec.width() as usize;
    let mut out = vec![0u16; fps.len() * w];
    for ((chunk, &fp), v) in out.chunks_mut(w).zip(fps).zip(values) {
        codec.encode(fp, v, chunk)?;
    }
    Ok(out)
}

/// Unpack the value of a payload.
pub(crate) fn value_of(codec: &PayloadCodec, payload: &[u16]) -> Vec<u8> {
    let mut v = vec![0u8; codec.value_bytes() as usize];
    codec.value_into(payload, &mut v);
    v
}

/// Records for a lane solver: `n` records of `w` elements.
#[derive(Clone, Debug)]
pub struct VecRecords {
    /// The element space.
    pub space: PlainSpace,
    /// Elements per record.
    pub w: u32,
    /// Row-major records.
    pub data: Vec<u16>,
}

impl LaneRecords for VecRecords {
    fn len(&self) -> usize {
        self.data.len() / (self.w as usize).max(1)
    }

    fn record_cells(&self) -> u32 {
        self.w
    }

    fn space(&self) -> PlainSpace {
        self.space
    }

    fn write_record(&self, pos: usize, out: &mut [u16]) {
        let w = self.w as usize;
        if let Some(src) = self.data.get(pos * w..(pos + 1) * w) {
            out.copy_from_slice(src);
        }
    }
}

/// The methods of an `Adapter` impl that wrappers never change.
macro_rules! forward_adapter {
    () => {
        fn name(&self) -> String {
            self.inner.name()
        }
        fn probes(&self) -> usize {
            self.inner.probes()
        }
        fn fingerprint_bits(&self) -> u32 {
            self.inner.fingerprint_bits()
        }
        fn cell_width(&self, codec: &PayloadCodec) -> u32 {
            self.inner.cell_width(codec)
        }
        fn codec(&self, pp: &Self::Public) -> PayloadCodec {
            self.inner.codec(pp)
        }
        fn geometry(&self, pp: &Self::Public) -> Geometry {
            self.inner.geometry(pp)
        }
        fn part_len(&self, pp: &Self::Public, part: u32) -> u64 {
            self.inner.part_len(pp, part)
        }
        fn locate(&self, pp: &Self::Public, key: &[u8], out: &mut Vec<Probe>) {
            self.inner.locate(pp, key, out)
        }
        fn plan(&self, shape: StoreShape, codec: &PayloadCodec) -> AdapterPlan {
            self.inner.plan(shape, codec)
        }
    };
}
pub(crate) use forward_adapter;

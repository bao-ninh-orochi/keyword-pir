//! # keyword-pir-template-adapter
//!
//! **TEMPLATE, NOT FOR USE.** [`TemplateAdapter`] is a one-probe hash-to-bins adapter written to be copied: it
//! shows every method a pick-decoding [`Adapter`] must provide, in the smallest honest form, and its
//! `tests/conformance.rs` runs the testkit suites for the capabilities it declares.
//!
//! One public hash sends a key to one of `n_bins` bins, `n_bins = max(1, ceil(4 m / capacity))`, so the mean load
//! is `capacity / 4`. A bin is a cell of `capacity` payload slots (`capacity * w` elements); free slots are zero.
//! Decoding picks the slot whose fingerprint equals `fp(k)`. If a bin overflows, the build is retried under the
//! next derived seed, at most [`MAX_ATTEMPTS`] times, then fails with [`Error::Build`].
//!
//! # What to replace
//!
//! - `name`, `probes`, `fingerprint_bits`, `cell_width`: the expression spelling and the shape facts.
//! - `encode`: the placement. Record phases with `ctx.phase`, derive every seed from `ctx.seed()` (rules R3,
//!   S1), report attempts in the [`EncodeReport`].
//! - `locate` and `decode`: they read only `&self`, `pp` and the key (rule R2), re-check everything that changes
//!   decoding (rule R1: `capacity`, `f`) and never panic on a malformed `pp`.
//! - `bounds` and `plan`: `delta_R` and `xi_R` of the built instance, and the same numbers before any build.
//! - The capability traits: add `Partite`, `Windowed`, `SumDecode`, ... only when the structure really has them,
//!   each with its `*_conformance!` line.
//!
//! # Bounds
//!
//! A present key decodes wrongly only if another slot of its bin shares its fingerprint:
//! `delta_R <= (capacity - 1) 2^-f`. An absent key is accepted if any of the `capacity` slots matches (a free
//! slot holds the fingerprint 0): `xi_R <= capacity 2^-f`. The overflow probability of the build is not in
//! `delta_R`: an overflow is retried or reported as [`Error::Build`], never decoded wrongly.
use keyword_pir_core::ct::ct_eq_u64_mask;
use keyword_pir_core::{
    Adapter, AdapterBounds, AdapterPlan, Basis, BuildCtx, CellArray, EncodeReport, Encoded, Error,
    Geometry, KvSource, Log2Prob, PayloadCodec, PickDecode, PlanBasis, Probe, RelaxedDb, Result,
    Seed, StoreShape, Wire,
};
use keyword_pir_hash::{fingerprint, hash_below};
use std::collections::HashSet;

/// Most encode attempts before [`Error::Build`].
pub const MAX_ATTEMPTS: u32 = 8;
/// Largest accepted bin capacity.
pub const MAX_CAPACITY: u32 = 4096;

/// Payload bytes of [`TemplatePublic`]: seed 32, `n_bins` 8, `capacity` 4, codec 16.
const PUBLIC_BYTES: u64 = 60;
/// Domain of the position hash.
const POSITION: &str = "template-adapter/position";
/// Label of the fingerprint seed.
const FINGERPRINT: &str = "template-adapter/fingerprint";
/// Label of the per-attempt seed.
const ATTEMPT: &str = "template-adapter/attempt";

/// Hash-to-bins with bins of `capacity` slots and `f`-bit fingerprints.
#[derive(Clone, Debug, PartialEq)]
pub struct TemplateAdapter {
    capacity: u32,
    f: u32,
}

impl TemplateAdapter {
    /// `1 <= capacity <= MAX_CAPACITY` and `1 <= f <= 64`; otherwise [`Error::InvalidParams`].
    pub fn new(capacity: u32, f: u32) -> Result<Self> {
        if !(1..=MAX_CAPACITY).contains(&capacity) {
            return Err(Error::invalid(
                "template adapter capacity must be in 1..=4096",
            ));
        }
        if !(1..=64).contains(&f) {
            return Err(Error::invalid(
                "template adapter fingerprint bits must be in 1..=64",
            ));
        }
        Ok(TemplateAdapter { capacity, f })
    }

    /// Bins for `m` keys: `max(1, ceil(4 m / capacity))`.
    pub fn n_bins(&self, m: u64) -> u64 {
        m.saturating_mul(4)
            .div_ceil(u64::from(self.capacity))
            .max(1)
    }
}

/// `pp_R`: 60 bytes. The per-attempt seed, the bin count, the bin capacity and the codec.
#[derive(Clone, Debug, PartialEq)]
pub struct TemplatePublic {
    seed: [u8; 32],
    n_bins: u64,
    capacity: u32,
    codec: PayloadCodec,
}

/// Wire form: seed 32, `n_bins` 8, `capacity` 4, codec 16 (60 bytes). `decode` is where a `Public` from an
/// untrusted server is validated, once: a field set that `encode` could never produce is an `Error::Wire`, so
/// `locate`, `decode` and `geometry` never see it. `wire_struct!` writes the field-by-field encoding for you but
/// adds no such check, so keep the checks here whenever a field has a range.
impl Wire for TemplatePublic {
    fn payload_len(&self) -> usize {
        PUBLIC_BYTES as usize
    }

    fn encoded_len(&self) -> usize {
        PUBLIC_BYTES as usize
    }

    fn encode_into(&self, out: &mut Vec<u8>) {
        self.seed.encode_into(out);
        self.n_bins.encode_into(out);
        self.capacity.encode_into(out);
        self.codec.encode_into(out);
    }

    fn decode(input: &mut &[u8]) -> Result<Self> {
        let seed = <[u8; 32]>::decode(input)?;
        let n_bins = u64::decode(input)?;
        let capacity = u32::decode(input)?;
        let codec = PayloadCodec::decode(input)?;
        if n_bins == 0 || !(1..=MAX_CAPACITY).contains(&capacity) {
            return Err(Error::Wire {
                what: "template adapter bin geometry",
            });
        }
        if codec.width().checked_mul(capacity).is_none() {
            return Err(Error::Wire {
                what: "template adapter cell width overflows u32",
            });
        }
        Ok(TemplatePublic {
            seed,
            n_bins,
            capacity,
            codec,
        })
    }
}

fn log2_bound(count: u32, f: u32) -> Log2Prob {
    if count == 0 {
        return Log2Prob::ZERO;
    }
    Log2Prob::new(f64::from(count).log2() - f64::from(f)).unwrap_or(Log2Prob::ONE)
}

fn bounds_for(capacity: u32, f: u32) -> AdapterBounds {
    AdapterBounds {
        log2_delta: log2_bound(capacity.saturating_sub(1), f),
        log2_xi: log2_bound(capacity, f),
        basis: Basis::Derived,
    }
}

fn to_usize(x: u64, what: &'static str) -> Result<usize> {
    usize::try_from(x).map_err(|_| Error::TooLarge {
        what,
        words: x,
        max: u64::try_from(usize::MAX).unwrap_or(u64::MAX),
    })
}

impl Adapter for TemplateAdapter {
    type Public = TemplatePublic;
    type Private = ();

    fn name(&self) -> String {
        format!("template{{capacity={},f={}}}", self.capacity, self.f)
    }

    fn probes(&self) -> usize {
        1
    }

    fn fingerprint_bits(&self) -> u32 {
        self.f
    }

    /// A cell is a whole bin: `capacity` payload slots.
    fn cell_width(&self, codec: &PayloadCodec) -> u32 {
        codec.width().saturating_mul(self.capacity)
    }

    fn encode(
        &self,
        kv: &dyn KvSource,
        codec: &PayloadCodec,
        ctx: &mut BuildCtx,
    ) -> Result<Encoded<Self>> {
        if codec.fingerprint_bits() != self.f {
            return Err(Error::invalid(
                "codec fingerprint bits differ from the adapter's",
            ));
        }
        let value_len = u64::try_from(kv.value_len()).unwrap_or(u64::MAX);
        if u64::from(codec.value_bytes()) != value_len {
            return Err(Error::ShapeMismatch {
                what: "value length",
                expected: u64::from(codec.value_bytes()),
                got: value_len,
            });
        }
        let m = kv.len();
        let m64 = u64::try_from(m).unwrap_or(u64::MAX);
        let n_bins = self.n_bins(m64);
        let cell_w = self.cell_width(codec);
        let total = n_bins.saturating_mul(u64::from(cell_w));
        // `Limits` counts `u32` words and the cells are `u16` elements: two elements per word. Check
        // every allocation before making it, the duplicate set included (about eight words per key).
        ctx.limits()
            .check("template adapter cells", total.div_ceil(2))?;
        ctx.limits().check(
            "template adapter duplicate-key set",
            u64::try_from(8 * u128::from(m64)).unwrap_or(u64::MAX),
        )?;
        let w = codec.width() as usize;
        let cell_len = to_usize(u64::from(cell_w), "bin width")?;

        // Keys must be distinct; a duplicate is invalid input, not a reason to retry. The pass is part of the
        // "place" phase, as in every baseline, so that `place_s` of the setup report means the same work.
        ctx.phase("place", || -> Result<()> {
            let mut seen: HashSet<Vec<u8>> = HashSet::with_capacity(m);
            let mut key = Vec::new();
            for i in 0..m {
                kv.key_into(i, &mut key)?;
                if !seen.insert(key.clone()) {
                    return Err(Error::invalid("duplicate key"));
                }
            }
            Ok(())
        })?;

        for attempt in 0..MAX_ATTEMPTS {
            // Derive every seed before the phase closure.
            let seed = ctx.seed().derive_indexed(ATTEMPT, u64::from(attempt));
            let fp_seed = seed.derive(FINGERPRINT);
            let placed = ctx.phase("place", || -> Result<Option<Vec<u16>>> {
                let mut data = vec![0u16; to_usize(total, "bin array")?];
                let mut fill = vec![0u32; to_usize(n_bins, "bin count")?];
                let mut key = Vec::new();
                let mut value = vec![0u8; kv.value_len()];
                for i in 0..m {
                    kv.key_into(i, &mut key)?;
                    kv.value_into(i, &mut value)?;
                    let bin = hash_below(POSITION, seed.as_bytes(), 0, &key, n_bins)
                        .map_err(|_| Error::invariant("bin hash range"))?;
                    let b = to_usize(bin, "bin")?;
                    let slot = fill
                        .get_mut(b)
                        .ok_or(Error::invariant("bin out of range"))?;
                    if *slot >= self.capacity {
                        // Overflow: the whole attempt is discarded and the next seed is tried.
                        return Ok(None);
                    }
                    let start = b * cell_len + (*slot as usize) * w;
                    *slot += 1;
                    let fp = fingerprint(fp_seed.as_bytes(), &key, self.f)
                        .map_err(|_| Error::invariant("fingerprint bits"))?;
                    let dst = data
                        .get_mut(start..start + w)
                        .ok_or(Error::invariant("slot out of range"))?;
                    codec.encode(fp, &value, dst)?;
                }
                Ok(Some(data))
            })?;
            if let Some(data) = placed {
                let db = RelaxedDb::single(CellArray::new(codec.space(), cell_w, data)?);
                let public = TemplatePublic {
                    seed: *seed.as_bytes(),
                    n_bins,
                    capacity: self.capacity,
                    codec: *codec,
                };
                let report = EncodeReport {
                    attempts: attempt + 1,
                    metrics: vec![("n_bins", n_bins as f64)],
                };
                return Ok(Encoded {
                    db,
                    public,
                    private: (),
                    report,
                });
            }
        }
        Err(Error::Build {
            what: "template adapter bins overflowed",
            attempts: MAX_ATTEMPTS,
        })
    }

    fn codec(&self, pp: &TemplatePublic) -> PayloadCodec {
        pp.codec
    }

    fn geometry(&self, pp: &TemplatePublic) -> Geometry {
        Geometry {
            part_lens: vec![pp.n_bins],
            cell_width: pp.codec.width().saturating_mul(pp.capacity),
        }
    }

    fn locate(&self, pp: &TemplatePublic, key: &[u8], out: &mut Vec<Probe>) {
        out.clear();
        // A hand-built `pp` with `n_bins = 0` maps to cell 0, which the PIR rejects.
        let pos = hash_below(POSITION, &pp.seed, 0, key, pp.n_bins).unwrap_or(0);
        out.push(Probe { part: 0, pos });
    }

    fn decode(&self, pp: &TemplatePublic, key: &[u8], cells: &[&[u16]]) -> Option<Vec<u8>> {
        // R1: everything that changes decoding is in `pp` and re-checked here.
        if pp.capacity != self.capacity || pp.codec.fingerprint_bits() != self.f {
            return None;
        }
        let [cell] = cells else {
            return None;
        };
        let w = pp.codec.width() as usize;
        if w == 0 || cell.len() != w.checked_mul(pp.capacity as usize)? {
            return None;
        }
        let fp_seed = Seed::from_bytes(pp.seed).derive(FINGERPRINT);
        let fp = fingerprint(fp_seed.as_bytes(), key, self.f).ok()?;
        let value_bytes = pp.codec.value_bytes() as usize;
        let mut found = 0u64;
        let mut out = vec![0u8; value_bytes];
        let mut tmp = vec![0u8; value_bytes];
        // Constant-time pick: every slot is visited, the first match is kept (core::ct).
        for slot in cell.chunks_exact(w) {
            let hit = ct_eq_u64_mask(pp.codec.fingerprint(slot), fp);
            let take_it = u8::try_from(hit & !found & 0xFF).unwrap_or(0);
            pp.codec.value_into(slot, &mut tmp);
            for (o, t) in out.iter_mut().zip(&tmp) {
                *o |= *t & take_it;
            }
            found |= hit;
        }
        (found != 0).then_some(out)
    }

    fn bounds(&self, pp: &TemplatePublic) -> AdapterBounds {
        bounds_for(pp.capacity, pp.codec.fingerprint_bits())
    }

    fn plan(&self, shape: StoreShape, codec: &PayloadCodec) -> AdapterPlan {
        let n_bins = self.n_bins(shape.m);
        let slots = n_bins as f64 * f64::from(self.capacity);
        AdapterPlan {
            d: 1,
            parts: vec![n_bins],
            cell_width: self.cell_width(codec),
            expansion: if shape.m == 0 {
                1.0
            } else {
                slots / shape.m as f64
            },
            bounds: bounds_for(self.capacity, self.f),
            seed_bytes: PUBLIC_BYTES,
            map_bytes: 0,
            aux_bytes: 0,
            basis: PlanBasis::Model,
            window: None,
        }
    }
}

impl PickDecode for TemplateAdapter {
    fn candidate_slots(&self, pp: &TemplatePublic) -> usize {
        pp.capacity as usize
    }
}

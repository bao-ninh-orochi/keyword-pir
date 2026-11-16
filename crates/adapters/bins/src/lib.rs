//! # keyword-pir-bins
//!
//! [`HashBins`], the hash-to-bins adapter of Hao et al.'s `KPIR^hash` layout.
//!
//! One public hash sends every key to one of `n_bins = ceil(m / mean_load)` bins. Every bin is padded to the
//! maximum load `b_max` observed at build time, so a cell is a whole bin of `b_max` payload slots and
//! `cell_width = b_max * w` elements. The adapter has `d = 1` probe, never fails (padding absorbs any load), and
//! its expansion is `n_bins * b_max / m`, roughly `b_max / mean_load`.
//!
//! # Capabilities
//!
//! `Adapter + Partite + Windowed + UnitWindowed + PickDecode + SumDecode + Mergeable`.
//! Decoding picks the slot of the bin whose fingerprint equals `fp(k)`. The same decode is also a sum decode with
//! the single coefficient 1: [`SumDecode::check`] tests every slot of the merged
//! cell with a constant-time comparison. `Mergeable` is vacuous at `d = 1` (the merge of one cell is the cell).
//!
//! # Hash labels
//!
//! The public seed is `ctx.seed().derive("bins")`. The position hash uses the domain `"bins/position"` with that
//! seed; the fingerprint seed is `seed.derive("bins/fingerprint")` (design D77). `Public` therefore holds one
//! 32-byte seed and is 60 bytes: seed, `n_bins`, `b_max`, codec.
//!
//! # Bounds
//!
//! A present key is decoded wrongly only if another slot of its bin shares its fingerprint:
//! `delta_R <= (b_max - 1) 2^-f`. An absent key is accepted if any of the `b_max` slots (padding slots hold a zero
//! fingerprint) matches: `xi_R <= b_max 2^-f`. Both are `Derived`.
//!
//! # Calibration
//!
//! `mean_load` is a parameter with no default (decision D49). The paper recipes follow Hao et al.'s `sqrt(m w)`
//! bins, `mean_load = sqrt(m / w)` (65 at 256 B, 33 at 1 kB; decision D112); see `docs/adapters/bins.md`.
//!
//! # Cell width before and after a build
//!
//! `b_max` is a property of the built instance, so [`Adapter::cell_width`] (which sees only the codec) returns the
//! width of one slot, `w`. The width of a cell is `geometry(pp).cell_width = b_max * w`; `plan` models `b_max`
//! before the build (`PlanBasis::Model`) and `bounds`/`geometry` are exact after it.
#![warn(missing_debug_implementations)]
use keyword_pir_core::ct::ct_eq_u64_mask;
use keyword_pir_core::{
    Adapter, AdapterBounds, AdapterPlan, Basis, BuildCtx, CellArray, EncodeReport, Encoded, Error,
    Geometry, KeySet, KvSource, Limits, Log2Prob, Mergeable, Partite, PayloadCodec, PickDecode,
    PlanBasis, Probe, RelaxedDb, Result, StoreShape, SumDecode, UnitWindowed, Window, Windowed,
    Wire, sum_decode,
};
use keyword_pir_hash::{FingerprintBits, fingerprint_with, hash_below_nonzero};
use std::num::NonZeroU64;

/// Largest accepted `mean_load`.
pub const MAX_MEAN_LOAD: f64 = 1_048_576.0;

/// Bytes of the wire form of [`BinsPublic`]: seed 32, `n_bins` 8, `b_max` 4, codec 16.
const PUBLIC_BYTES: usize = 32 + 8 + 4 + 16;
/// Label of the public seed (`ctx.seed().derive(SEED)`).
const SEED: &str = "bins";
/// Domain of the position hash.
const POSITION: &str = "bins/position";
/// Label of the fingerprint seed.
const FINGERPRINT: &str = "bins/fingerprint";

/// Hash-to-bins with a mean bin load of `mean_load` keys and `f`-bit fingerprints.
///
/// `n_bins = ceil(m / mean_load)`; every bin is padded to the largest load that occurs.
#[derive(Clone, Debug, PartialEq)]
pub struct HashBins {
    mean_load: f64,
    f: FingerprintBits,
}

impl HashBins {
    /// `mean_load` in `(0, MAX_MEAN_LOAD]` and `1 <= f <= 64`; otherwise [`Error::InvalidParams`].
    pub fn new(mean_load: f64, f: u32) -> Result<Self> {
        if !(mean_load.is_finite() && mean_load > 0.0 && mean_load <= MAX_MEAN_LOAD) {
            return Err(Error::invalid("hashbins mean_load must be in (0, 2^20]"));
        }
        let f = FingerprintBits::new(f)
            .map_err(|_| Error::invalid("hashbins fingerprint bits must be in 1..=64"))?;
        Ok(HashBins { mean_load, f })
    }

    /// The configured mean bin load.
    pub fn mean_load(&self) -> f64 {
        self.mean_load
    }

    /// Number of bins for `m` keys: `max(1, ceil(m / mean_load))`.
    pub fn n_bins(&self, m: u64) -> u64 {
        // u64 -> f64 may round above 2^53; the bin count then moves by less than one part in 2^52.
        let n = (m as f64 / self.mean_load).ceil();
        if n >= 1.0 { n as u64 } else { 1 }
    }

    /// Modelled maximum load for `m` keys, used by [`Adapter::plan`] before a build.
    ///
    /// Bin loads are close to Poisson with mean `m / n_bins`. The result is the smallest `b >= 1` with
    /// `n_bins * P[Poisson > b] <= ln 2`, i.e. the median of the maximum. After a build the exact value is in
    /// [`BinsPublic::b_max`].
    pub fn model_b_max(&self, m: u64) -> u32 {
        let n_bins = self.n_bins(m);
        let lam = m as f64 / n_bins as f64;
        poisson_median_max(n_bins, lam)
    }
}

/// Smallest `b >= 1` with `n * P[X > b] <= ln 2` for `X ~ Poisson(lam)`.
fn poisson_median_max(n: u64, lam: f64) -> u32 {
    if lam <= 0.0 {
        return 1;
    }
    // Support up to lam + 12 sigma + 40 carries all but a negligible mass.
    let kmax = (lam + 12.0 * lam.sqrt() + 40.0).ceil() as usize;
    let ln_lam = lam.ln();
    let mut pmf = Vec::with_capacity(kmax + 1);
    let mut ln_p = -lam;
    pmf.push(ln_p.exp());
    for k in 1..=kmax {
        ln_p += ln_lam - (k as f64).ln();
        pmf.push(ln_p.exp());
    }
    // tail[b] = sum_{k > b} pmf[k], accumulated from the top.
    let mut tail = vec![0.0f64; kmax + 1];
    let mut acc = 0.0;
    for k in (0..=kmax).rev() {
        tail[k] = acc;
        acc += pmf[k];
    }
    let target = std::f64::consts::LN_2;
    let n = n as f64;
    let mut b = 1usize;
    while b < kmax && n * tail[b] > target {
        b += 1;
    }
    u32::try_from(b).unwrap_or(u32::MAX)
}

/// `pp_R` of [`HashBins`]: 60 bytes.
///
/// Wire form: seed (32), `n_bins` (u64), `b_max` (u32), codec (16). Decoding rejects `n_bins = 0`, `b_max = 0`
/// and a cell width `b_max * w` that does not fit a `u32`.
#[derive(Clone, Debug, PartialEq)]
pub struct BinsPublic {
    seed: [u8; 32],
    n_bins: u64,
    b_max: u32,
    codec: PayloadCodec,
}

impl BinsPublic {
    /// Number of bins (cells).
    pub fn n_bins(&self) -> u64 {
        self.n_bins
    }

    /// Slots per bin (the maximum load, with padding).
    pub fn b_max(&self) -> u32 {
        self.b_max
    }

    fn cell_width(&self) -> Option<u32> {
        self.b_max.checked_mul(self.codec.width())
    }
}

impl Wire for BinsPublic {
    fn payload_len(&self) -> usize {
        PUBLIC_BYTES
    }

    fn encoded_len(&self) -> usize {
        PUBLIC_BYTES
    }

    fn encode_into(&self, out: &mut Vec<u8>) {
        self.seed.encode_into(out);
        self.n_bins.encode_into(out);
        self.b_max.encode_into(out);
        self.codec.encode_into(out);
    }

    fn decode(input: &mut &[u8]) -> Result<Self> {
        let seed = <[u8; 32]>::decode(input)?;
        let n_bins = u64::decode(input)?;
        let b_max = u32::decode(input)?;
        let codec = PayloadCodec::decode(input)?;
        if n_bins == 0 || b_max == 0 {
            return Err(Error::Wire {
                what: "empty bin geometry",
            });
        }
        let pp = BinsPublic {
            seed,
            n_bins,
            b_max,
            codec,
        };
        if pp.cell_width().is_none() {
            return Err(Error::Wire {
                what: "bin width overflows u32",
            });
        }
        Ok(pp)
    }
}

fn to_usize(x: u64, what: &'static str) -> Result<usize> {
    usize::try_from(x).map_err(|_| Error::TooLarge {
        what,
        words: x,
        max: u64::try_from(usize::MAX).unwrap_or(u64::MAX),
    })
}

fn log2_bound(count: u32, f: u32) -> Log2Prob {
    if count == 0 {
        return Log2Prob::ZERO;
    }
    Log2Prob::new(f64::from(count).log2() - f64::from(f)).unwrap_or(Log2Prob::ONE)
}

fn bounds_for(b_max: u32, f: u32) -> AdapterBounds {
    AdapterBounds {
        log2_delta: log2_bound(b_max.saturating_sub(1), f),
        log2_xi: log2_bound(b_max, f),
        basis: Basis::Derived,
    }
}

impl Adapter for HashBins {
    type Public = BinsPublic;
    type Private = ();

    fn name(&self) -> String {
        format!(
            "hashbins{{mean_load={},f={}}}",
            self.mean_load,
            self.f.get()
        )
    }

    fn probes(&self) -> usize {
        1
    }

    fn fingerprint_bits(&self) -> u32 {
        self.f.get()
    }

    /// The width of one slot, `w`; the cell is `b_max` slots wide (see the crate documentation).
    fn cell_width(&self, codec: &PayloadCodec) -> u32 {
        codec.width()
    }

    fn encode(
        &self,
        kv: &dyn KvSource,
        codec: &PayloadCodec,
        ctx: &mut BuildCtx,
    ) -> Result<Encoded<Self>> {
        if codec.fingerprint_bits() != self.f.get() {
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
        // `n_bins >= 1` by its definition; validated once here so the per-key hash has no error case.
        let bin_range = NonZeroU64::new(n_bins).ok_or(Error::invariant("bin count"))?;
        let seed = ctx.seed().derive(SEED);
        let fp_seed = seed.derive(FINGERPRINT);
        let w = codec.width() as usize;
        // Every working array of the placement phase is sized from `m` and `n_bins`: refuse before allocating.
        check_alloc(ctx.limits(), m64, n_bins)?;

        // Phase 1: bin and fingerprint of every key, loads, duplicate check.
        let (bins, fps, b_max) = ctx.phase("place", || -> Result<(Vec<u64>, Vec<u64>, u32)> {
            let mut bins = Vec::with_capacity(m);
            let mut fps = Vec::with_capacity(m);
            let mut seen = KeySet::with_capacity(m);
            let mut loads = vec![0u32; to_usize(n_bins, "bin count")?];
            let mut key = Vec::new();
            for i in 0..m {
                kv.key_into(i, &mut key)?;
                let bin = hash_below_nonzero(POSITION, seed.as_bytes(), 0, &key, bin_range);
                let fp = fingerprint_with(fp_seed.as_bytes(), &key, self.f);
                seen.insert(&key)?;
                let load = loads
                    .get_mut(to_usize(bin, "bin")?)
                    .ok_or(Error::invariant("bin out of range"))?;
                *load += 1;
                bins.push(bin);
                fps.push(fp);
            }
            let b_max = loads.iter().copied().max().unwrap_or(0).max(1);
            Ok((bins, fps, b_max))
        })?;

        let slot_w = u64::from(b_max) * u64::from(codec.width());
        let cell_w = u32::try_from(slot_w).map_err(|_| Error::TooLarge {
            what: "bin width",
            words: slot_w,
            max: u64::from(u32::MAX),
        })?;
        let total = u64::from(cell_w)
            .checked_mul(n_bins)
            .ok_or(Error::TooLarge {
                what: "bin array",
                words: u64::MAX,
                max: ctx.limits().max_buffer_words,
            })?;
        // `u32` words live in phase 2: the cells (`u16`, two per word), `bins` and `fps` (two words per key each) and
        // the fill counters (one word per bin).
        let words = u128::from(total).div_ceil(2) + 4 * u128::from(m64) + u128::from(n_bins);
        ctx.limits()
            .check("hashbins cells", u64::try_from(words).unwrap_or(u64::MAX))?;

        // Phase 2: write the slots in input order.
        let data = ctx.phase("solve", || -> Result<Vec<u16>> {
            let mut data = vec![0u16; to_usize(total, "bin array")?];
            let mut fill = vec![0u32; to_usize(n_bins, "bin count")?];
            let mut value = vec![0u8; kv.value_len()];
            let cell_len = to_usize(u64::from(cell_w), "bin width")?;
            for (i, (&bin, &fp)) in bins.iter().zip(&fps).enumerate() {
                let b = to_usize(bin, "bin")?;
                let slot = fill
                    .get_mut(b)
                    .ok_or(Error::invariant("bin out of range"))?;
                let start = b * cell_len + (*slot as usize) * w;
                *slot += 1;
                kv.value_into(i, &mut value)?;
                let dst = data
                    .get_mut(start..start + w)
                    .ok_or(Error::invariant("slot out of range"))?;
                codec.encode(fp, &value, dst)?;
            }
            Ok(data)
        })?;

        let db = RelaxedDb::single(CellArray::new(codec.space(), cell_w, data)?);
        let public = BinsPublic {
            seed: *seed.as_bytes(),
            n_bins,
            b_max,
            codec: *codec,
        };
        let report = EncodeReport {
            attempts: 1,
            metrics: vec![
                ("n_bins", n_bins as f64),
                ("b_max", f64::from(b_max)),
                (
                    "slot_fill",
                    if m == 0 {
                        0.0
                    } else {
                        m as f64 / (n_bins as f64 * f64::from(b_max))
                    },
                ),
            ],
        };
        Ok(Encoded {
            db,
            public,
            private: (),
            report,
        })
    }

    fn codec(&self, pp: &BinsPublic) -> PayloadCodec {
        pp.codec
    }

    fn geometry(&self, pp: &BinsPublic) -> Geometry {
        Geometry {
            part_lens: vec![pp.n_bins],
            cell_width: pp.cell_width().unwrap_or(u32::MAX),
        }
    }

    fn part_len(&self, pp: &BinsPublic, part: u32) -> u64 {
        if part == 0 { pp.n_bins } else { 0 }
    }

    fn locate(&self, pp: &BinsPublic, key: &[u8], out: &mut Vec<Probe>) {
        out.clear();
        // n_bins >= 1 after Wire::decode; a hand-built Public with 0 maps to cell 0, which the PIR rejects.
        let pos = NonZeroU64::new(pp.n_bins)
            .map_or(0, |n| hash_below_nonzero(POSITION, &pp.seed, 0, key, n));
        out.push(Probe { part: 0, pos });
    }

    fn decode(&self, pp: &BinsPublic, key: &[u8], cells: &[&[u16]]) -> Option<Vec<u8>> {
        sum_decode(self, pp, key, cells)
    }

    fn bounds(&self, pp: &BinsPublic) -> AdapterBounds {
        bounds_for(pp.b_max, pp.codec.fingerprint_bits())
    }

    fn plan(&self, shape: StoreShape, codec: &PayloadCodec) -> AdapterPlan {
        let n_bins = self.n_bins(shape.m);
        let b_max = self.model_b_max(shape.m);
        let slots = n_bins as f64 * f64::from(b_max);
        AdapterPlan {
            d: 1,
            parts: vec![n_bins],
            cell_width: b_max.saturating_mul(codec.width()),
            expansion: if shape.m == 0 {
                1.0
            } else {
                slots / shape.m as f64
            },
            bounds: bounds_for(b_max, self.f.get()),
            seed_bytes: PUBLIC_BYTES as u64,
            map_bytes: 0,
            aux_bytes: 0,
            basis: PlanBasis::Model,
            window: Some(Window {
                segments: n_bins,
                tau: 1,
                d: 1,
            }),
        }
    }
}

impl Partite for HashBins {}

impl Windowed for HashBins {
    fn window(&self, pp: &BinsPublic) -> Window {
        Window {
            segments: pp.n_bins,
            tau: 1,
            d: 1,
        }
    }
}

impl UnitWindowed for HashBins {}

impl PickDecode for HashBins {
    fn candidate_slots(&self, pp: &BinsPublic) -> usize {
        pp.b_max as usize
    }
}

impl SumDecode for HashBins {
    fn coefficients(&self, _pp: &BinsPublic, _key: &[u8], out: &mut [u16]) {
        out.fill(1);
    }

    fn check(&self, pp: &BinsPublic, key: &[u8], merged: &[u16]) -> Option<Vec<u8>> {
        if pp.codec.fingerprint_bits() != self.f.get() {
            return None;
        }
        let w = pp.codec.width() as usize;
        let b = pp.b_max as usize;
        if w == 0 || b == 0 || merged.len() != w.checked_mul(b)? {
            return None;
        }
        let fp_seed = keyword_pir_core::Seed::from_bytes(pp.seed).derive(FINGERPRINT);
        let fp = fingerprint_with(fp_seed.as_bytes(), key, self.f);
        let value_bytes = pp.codec.value_bytes() as usize;
        let mut found = 0u64;
        let mut out = vec![0u8; value_bytes];
        let mut tmp = vec![0u8; value_bytes];
        for slot in merged.chunks_exact(w) {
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
}

impl Mergeable for HashBins {}

/// Check the placement phase's working memory against the allocation ceiling before allocating, in `u32` words:
/// `bins` and `fps` take two words per key each, the duplicate set about eight words per key (a `Vec<u8>` header
/// plus table overhead), `loads` one word per bin.
fn check_alloc(limits: &Limits, m: u64, n_bins: u64) -> Result<()> {
    let words = 12 * u128::from(m) + u128::from(n_bins);
    limits.check(
        "hashbins working set",
        u64::try_from(words).unwrap_or(u64::MAX),
    )
}

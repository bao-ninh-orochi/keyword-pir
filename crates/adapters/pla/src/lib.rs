//! # keyword-pir-pla
//!
//! The piecewise-linear-approximation adapter [`Pla`] (KPIR-index's layout; design `05`
//! section 3.5, decisions D46, D79). The server sorts the 64-bit key digests and learns an
//! optimal `eps`-PLA of digest to rank (the greedy convex-hull learner of the PGM index, a
//! port of the `mpc4j` `PlaModel`). The sorted payloads `fp(k) || v` form one array of `m`
//! cells, in rank order, so a key with estimate `est` lies within `eps + 1` of position
//! `est`: the window of `d = 2 eps + 3` consecutive cells `[est - eps - 1, est + eps + 1]`.
//!
//! `Pla` is [`keyword_pir_core::UnitWindowed`] (one part, `tau = 1`) and
//! [`keyword_pir_core::PickDecode`]: decoding picks the window cell whose fingerprint equals
//! `fp(k)`. It is not `SumDecode`. Laid out in whole rows (`WholeRows`, shape `kpir`) it is
//! KPIR-index; interleaved it is a `d`-partite adapter.
//!
//! `Public` carries the segments (24 bytes each, about `0.013 m` of them at `eps = 4`, 311 kB
//! at `m = 10^6`; [`PlaPublic::map_bytes`] is the built size). Fingerprints live in `[1, 2^f - 1]`, so zeroed (padding) cells never match.
//! After the build every key's position error is checked to be at most `eps + 1`, and the
//! build reseeds on a violation (f64 key collisions, D79). Stores with fewer than `d` keys
//! are rejected.
use keyword_pir_core::ct::ct_eq_u64_mask;
use keyword_pir_core::{
    Adapter, AdapterBounds, AdapterPlan, Basis, BuildCtx, CellArray, EncodeReport, Encoded, Error,
    Geometry, KvSource, Limits, Log2Prob, PayloadCodec, PickDecode, PlanBasis, Probe, RelaxedDb,
    Result, StoreShape, UnitWindowed, Window, Windowed, Wire,
};
use keyword_pir_hash::{derive_seed, fingerprint, hash_u64};
use std::collections::HashSet;

mod map;

use map::{KeyIndexMap, Segment};

/// Reseeding attempts before `Error::Build`.
pub const MAX_ATTEMPTS: u32 = 16;

/// Largest supported `eps` (the window has `2 eps + 3` probes).
pub const MAX_EPS: u32 = 1 << 12;

/// Bytes of one segment on the wire (`first_key`, `slope`, `intercept`).
pub const SEGMENT_BYTES: usize = KeyIndexMap::SEGMENT_BYTES;

/// Bytes of `Public` before the segments: codec 16, `n` 8, `eps` 4, seed 32.
pub const PUBLIC_HEADER_BYTES: usize = 60;

/// Segments per key at `eps = 4` on hashed 64-bit keys, as measured on the KPIR-index
/// baseline at `m = 10^6` (12 959 segments, 311 016 B) and by an independent model of the
/// learner (mean 12 970, sigma 45, over eight seeds). The plan scales it as `(4 / eps)^2`,
/// the random-walk law of the PGM segment length; the constant is checked at `eps = 4` only,
/// so [`Adapter::plan`] is `Fitted` (the cells are exact, the map bytes a fit). [`PlaPublic::map_bytes`] is the
/// built map's true size; the compose cost report of a built instance still takes the plan's modelled size
/// (D96).
pub const SEGMENTS_PER_KEY_AT_EPS_4: f64 = 0.01297;

/// Hash domain of the key digest `D(k)`.
const LABEL_KEY: &str = "pla/key";
/// Seed-derivation label of the fingerprint seed.
const LABEL_FINGERPRINT: &str = "pla/fingerprint";
/// Seed label of attempt `a`: `ctx.seed().derive_indexed(LABEL_ATTEMPT, a)`.
const LABEL_ATTEMPT: &str = "pla/attempt";

/// The PLA adapter. See the crate documentation.
#[derive(Clone, Debug)]
pub struct Pla {
    eps: u32,
    f: u32,
}

impl Pla {
    /// `eps` in `0..=4096` (the position error bound of the learner is `eps + 1`) and
    /// `fingerprint_bits` in `1..=64`.
    pub fn new(eps: u32, fingerprint_bits: u32) -> Result<Self> {
        if eps > MAX_EPS {
            return Err(Error::invalid("pla eps must be at most 4096"));
        }
        if !(1..=64).contains(&fingerprint_bits) {
            return Err(Error::invalid("pla fingerprint bits must be in 1..=64"));
        }
        Ok(Pla {
            eps,
            f: fingerprint_bits,
        })
    }

    /// The map error bound.
    pub fn eps(&self) -> u32 {
        self.eps
    }

    /// The window size `d = 2 eps + 3`.
    pub fn window_size(&self) -> u32 {
        2 * self.eps + 3
    }

    fn d(&self) -> usize {
        self.window_size() as usize
    }

    /// Does `pp` match this configuration in every decode-relevant field (R1)?
    fn accepts(&self, pp: &PlaPublic) -> bool {
        pp.eps == self.eps
            && pp.codec.fingerprint_bits() == self.f
            && pp.n >= u64::from(self.window_size())
    }
}

/// `pp_R` of [`Pla`]: the codec, the number of cells `n`, `eps`, the public seed of the
/// successful attempt and the learned segments.
#[derive(Clone, Debug, PartialEq)]
pub struct PlaPublic {
    codec: PayloadCodec,
    n: u64,
    eps: u32,
    seed: [u8; 32],
    map: KeyIndexMap,
}

impl PlaPublic {
    /// Cells `N = m`.
    pub fn cells(&self) -> u64 {
        self.n
    }

    /// The map error bound.
    pub fn eps(&self) -> u32 {
        self.eps
    }

    /// Learned segments.
    pub fn num_segments(&self) -> usize {
        self.map.num_segments()
    }

    /// Bytes of the map: `num_segments * 24` (the "map" column of the paper's comparison).
    pub fn map_bytes(&self) -> usize {
        self.map.wire_byte_size()
    }
}

/// Codec (16), `n` `u64`, `eps` `u32`, seed (32), then the segments as a `u64` count and
/// 24 bytes each. `payload_len` is `60 + 24 * segments`. Decoding checks `eps`, `n >= d`,
/// strictly increasing segment keys, finite slopes and at most `n` segments, and allocates
/// no more than the input holds.
impl Wire for PlaPublic {
    fn payload_len(&self) -> usize {
        PUBLIC_HEADER_BYTES + self.map.wire_byte_size()
    }
    fn encoded_len(&self) -> usize {
        self.payload_len() + 8
    }
    fn encode_into(&self, out: &mut Vec<u8>) {
        self.codec.encode_into(out);
        self.n.encode_into(out);
        self.eps.encode_into(out);
        self.seed.encode_into(out);
        self.map.segments().to_vec().encode_into(out);
    }
    fn decode(input: &mut &[u8]) -> Result<Self> {
        let codec = PayloadCodec::decode(input)?;
        let n = u64::decode(input)?;
        let eps = u32::decode(input)?;
        let seed = <[u8; 32]>::decode(input)?;
        let segments = Vec::<Segment>::decode(input)?;
        let bad = Error::Wire {
            what: "pla public parameters",
        };
        if eps > MAX_EPS || n < u64::from(2 * eps + 3) {
            return Err(bad);
        }
        let n_us = usize::try_from(n).map_err(|_| Error::Wire { what: "pla n" })?;
        let map = KeyIndexMap::from_parts(segments, n_us, eps)?;
        Ok(PlaPublic {
            codec,
            n,
            eps,
            seed,
            map,
        })
    }
}

/// The 64-bit key digest `D(k)` that the map is learned over.
fn digest(seed: &[u8; 32], key: &[u8]) -> u64 {
    hash_u64(LABEL_KEY, seed, 0, key)
}

/// `fp(k)` in `[1, 2^f - 1]` from its own domain (`fp_seed` is derived from the public seed).
fn fp_of(fp_seed: &[u8; 32], key: &[u8], f: u32) -> u64 {
    match fingerprint(fp_seed, key, f).unwrap_or(0) {
        0 => 1,
        v => v,
    }
}

/// `log2(slots * (2^f + 2) / 4^f)`: the chance that a fingerprint of an absent key equals
/// one of `slots` stored ones (fingerprints are uniform in `[1, 2^f - 1]`, 0 folded onto 1).
fn log2_slot_hit(slots: u64, f: u32) -> f64 {
    if slots == 0 {
        return f64::NEG_INFINITY;
    }
    let f = f64::from(f);
    (slots as f64).log2() - f + (1.0 + (1.0 - f).exp2()).log2()
}

fn prob(v: f64) -> Log2Prob {
    Log2Prob::new(v).unwrap_or(Log2Prob::ONE)
}

impl Adapter for Pla {
    type Public = PlaPublic;
    type Private = ();

    fn name(&self) -> String {
        format!("pla{{eps={},f={}}}", self.eps, self.f)
    }

    fn probes(&self) -> usize {
        self.d()
    }

    fn fingerprint_bits(&self) -> u32 {
        self.f
    }

    fn cell_width(&self, codec: &PayloadCodec) -> u32 {
        codec.width()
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
        if u64::from(codec.value_bytes()) != u64::try_from(kv.value_len()).unwrap_or(u64::MAX) {
            return Err(Error::ShapeMismatch {
                what: "value length",
                expected: u64::from(codec.value_bytes()),
                got: u64::try_from(kv.value_len()).unwrap_or(u64::MAX),
            });
        }
        let m = kv.len();
        if m < self.d() {
            return Err(Error::invalid("pla needs at least 2 * eps + 3 keys"));
        }
        // Sizes are validated before anything is allocated: the sorted rows and cells, the
        // duplicate set (D106), then the duplicate pass.
        let m64 = u64::try_from(m).unwrap_or(u64::MAX);
        check_alloc(ctx.limits(), m64, codec.width())?;
        check_dup_set(ctx.limits(), m64)?;
        ctx.phase("place", || reject_duplicates(kv))?;

        for attempt in 0..MAX_ATTEMPTS {
            let seed = ctx.seed().derive_indexed(LABEL_ATTEMPT, u64::from(attempt));
            let seed_bytes = *seed.as_bytes();
            let fit = ctx.phase("fit", || self.fit(kv, &seed_bytes))?;
            let Some((map, order)) = fit else { continue };
            let db = ctx.phase("place", || place(kv, codec, &order))?;
            let report = EncodeReport {
                attempts: attempt + 1,
                metrics: vec![
                    ("segments", map.num_segments() as f64),
                    ("map_bytes", map.wire_byte_size() as f64),
                ],
            };
            return Ok(Encoded {
                db,
                public: PlaPublic {
                    codec: *codec,
                    n: m64,
                    eps: self.eps,
                    seed: seed_bytes,
                    map,
                },
                private: (),
                report,
            });
        }
        Err(Error::Build {
            what: "pla key-index map",
            attempts: MAX_ATTEMPTS,
        })
    }

    fn codec(&self, pp: &PlaPublic) -> PayloadCodec {
        pp.codec
    }

    fn geometry(&self, pp: &PlaPublic) -> Geometry {
        Geometry {
            part_lens: vec![pp.n],
            cell_width: pp.codec.width(),
        }
    }

    fn part_len(&self, pp: &PlaPublic, part: u32) -> u64 {
        if part == 0 { pp.n } else { 0 }
    }

    fn locate(&self, pp: &PlaPublic, key: &[u8], out: &mut Vec<Probe>) {
        out.clear();
        let d = self.window_size();
        if !self.accepts(pp) {
            // positions the PIR rejects: the count stays `probes()`
            out.extend((0..d).map(|_| Probe {
                part: 0,
                pos: u64::MAX,
            }));
            return;
        }
        let est = u64::try_from(pp.map.extract(digest(&pp.seed, key))).unwrap_or(0);
        // [est - eps - 1, est + eps + 1], clamped into [0, n): a permutation of [s, s + d)
        let last_start = pp.n - u64::from(d);
        let s = est.saturating_sub(u64::from(self.eps) + 1).min(last_start);
        out.extend((0..u64::from(d)).map(|i| Probe {
            part: 0,
            pos: s + i,
        }));
    }

    fn decode(&self, pp: &PlaPublic, key: &[u8], cells: &[&[u16]]) -> Option<Vec<u8>> {
        if !self.accepts(pp) {
            return None;
        }
        let codec = &pp.codec;
        let w = codec.width() as usize;
        if cells.len() != self.d() || cells.iter().any(|c| c.len() != w) {
            return None;
        }
        let fp = fp_of(&derive_seed(&pp.seed, LABEL_FINGERPRINT), key, self.f);
        // Every cell is read and decoded, and the first match is selected with masks (no branch
        // on the comparison): which one matched must not shorten the work.
        let value_bytes = codec.value_bytes() as usize;
        let mut found = 0u64;
        let mut out = vec![0u8; value_bytes];
        let mut tmp = vec![0u8; value_bytes];
        for cell in cells {
            let hit = ct_eq_u64_mask(codec.fingerprint(cell), fp);
            let take_it = u8::try_from(hit & !found & 0xFF).unwrap_or(0);
            codec.value_into(cell, &mut tmp);
            for (o, t) in out.iter_mut().zip(&tmp) {
                *o |= *t & take_it;
            }
            found |= hit;
        }
        (found != 0).then_some(out)
    }

    fn bounds(&self, pp: &PlaPublic) -> AdapterBounds {
        let d = u64::from(2 * pp.eps + 3);
        let f = pp.codec.fingerprint_bits();
        AdapterBounds {
            log2_delta: prob(log2_slot_hit(d - 1, f)),
            log2_xi: prob(log2_slot_hit(d, f)),
            basis: Basis::Derived,
        }
    }

    fn plan(&self, shape: StoreShape, codec: &PayloadCodec) -> AdapterPlan {
        let d = u64::from(self.window_size());
        let scale = f64::from(4u32) / f64::from(self.eps.max(1));
        let segments = (SEGMENTS_PER_KEY_AT_EPS_4 * scale * scale * shape.m as f64).round();
        AdapterPlan {
            d: self.window_size(),
            parts: vec![shape.m],
            cell_width: codec.width(),
            expansion: 1.0,
            bounds: AdapterBounds {
                log2_delta: prob(log2_slot_hit(d - 1, self.f)),
                log2_xi: prob(log2_slot_hit(d, self.f)),
                basis: Basis::Derived,
            },
            seed_bytes: PUBLIC_HEADER_BYTES as u64,
            map_bytes: (segments as u64) * SEGMENT_BYTES as u64,
            aux_bytes: 0,
            basis: PlanBasis::Fitted,
            window: Some(Window {
                segments: shape.m,
                tau: 1,
                d: self.window_size(),
            }),
        }
    }
}

impl Windowed for Pla {
    fn window(&self, pp: &PlaPublic) -> Window {
        Window {
            segments: pp.n,
            tau: 1,
            d: 2 * pp.eps + 3,
        }
    }
}

impl UnitWindowed for Pla {}

impl PickDecode for Pla {
    fn candidate_slots(&self, pp: &PlaPublic) -> usize {
        (2 * pp.eps + 3) as usize
    }
}

/// A key's place in the sorted order: its index in the store and its fingerprint.
struct Ranked {
    index: usize,
    fp: u64,
}

impl Pla {
    /// Digests, sort, learn the map, verify. `None` asks for a reseed: equal digests, or a key
    /// whose estimate is more than `eps + 1` off (an f64 key collision), or a degenerate map.
    #[allow(clippy::type_complexity)]
    fn fit(
        &self,
        kv: &dyn KvSource,
        seed: &[u8; 32],
    ) -> Result<Option<(KeyIndexMap, Vec<Ranked>)>> {
        let fp_seed = derive_seed(seed, LABEL_FINGERPRINT);
        let mut rows: Vec<(u64, Ranked)> = Vec::with_capacity(kv.len());
        let mut key = Vec::new();
        for index in 0..kv.len() {
            kv.key_into(index, &mut key)?;
            rows.push((
                digest(seed, &key),
                Ranked {
                    index,
                    fp: fp_of(&fp_seed, &key, self.f),
                },
            ));
        }
        rows.sort_unstable_by_key(|(d, r)| (*d, r.index));
        if rows.windows(2).any(|w| w[0].0 == w[1].0) {
            return Ok(None);
        }
        let digests: Vec<u64> = rows.iter().map(|(d, _)| *d).collect();
        let map = KeyIndexMap::build(&digests, self.eps)?;
        // the guarantee the window relies on, and the map's own wire validity
        let bound = i64::from(self.eps) + 1;
        let within = digests.iter().enumerate().all(|(g, &dg)| {
            let est = i64::try_from(map.extract(dg)).unwrap_or(i64::MAX);
            let rank = i64::try_from(g).unwrap_or(i64::MAX);
            (est - rank).abs() <= bound
        });
        let valid =
            KeyIndexMap::from_parts(map.segments().to_vec(), digests.len(), self.eps).is_ok();
        if !within || !valid {
            return Ok(None);
        }
        Ok(Some((map, rows.into_iter().map(|(_, r)| r).collect())))
    }
}

/// Write the payload of the g-th sorted key into cell g.
fn place(kv: &dyn KvSource, codec: &PayloadCodec, order: &[Ranked]) -> Result<RelaxedDb> {
    let w = codec.width() as usize;
    let mut data = vec![0u16; order.len() * w];
    let mut value = vec![0u8; kv.value_len()];
    for (cell, r) in data.chunks_exact_mut(w).zip(order) {
        kv.value_into(r.index, &mut value)?;
        codec.encode(r.fp, &value, cell)?;
    }
    Ok(RelaxedDb::single(CellArray::new(
        codec.space(),
        codec.width(),
        data,
    )?))
}

/// Distinct keys (A7): checked on the key bytes, since a true duplicate has the same digest
/// under every seed and would burn the whole reseed budget.
fn reject_duplicates(kv: &dyn KvSource) -> Result<()> {
    let mut seen: HashSet<Vec<u8>> = HashSet::with_capacity(kv.len());
    let mut key = Vec::new();
    for i in 0..kv.len() {
        kv.key_into(i, &mut key)?;
        if !seen.insert(key.clone()) {
            return Err(Error::invalid("duplicate key"));
        }
    }
    Ok(())
}

/// Check the duplicate-key set against the allocation ceiling before allocating it: about
/// eight `u32` words per key (a `Vec<u8>` header plus table overhead), as `HashBins` counts it.
fn check_dup_set(limits: &Limits, m: u64) -> Result<()> {
    limits.check(
        "pla duplicate-key set",
        u64::try_from(8 * u128::from(m)).unwrap_or(u64::MAX),
    )
}

/// Check the cell array and the working rows against the allocation ceiling before
/// allocating (`u32` words: half a word per `u16` cell element, six words per sorted row).
fn check_alloc(limits: &Limits, m: u64, w: u32) -> Result<()> {
    let words = (u128::from(m) * u128::from(w)).div_ceil(2) + 6 * u128::from(m);
    limits.check("pla cells", u64::try_from(words).unwrap_or(u64::MAX))
}

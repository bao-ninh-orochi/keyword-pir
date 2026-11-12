//! # keyword-pir-scf
//!
//! The d-ary segmented cuckoo filter adapter [`Scf`] (RisePIR's layout, the natively
//! d-partite adapter of `Sigma_part`; design `05` section 3.4, decisions D45, D66, D79).
//!
//! A table has `arity` segments of `segment` buckets; a bucket holds `bucket` slots, a slot is
//! one payload `fp(k) || v` of `w` cells. The PIR cell is the bucket (`bucket * w` elements),
//! part `j` is segment `j`, and the `d = arity` probes of a key are its candidate buckets,
//! one per segment. An empty slot is all zero, so fingerprints live in `[1, 2^f - 1]`.
//!
//! Decoding picks, over the `arity * bucket` fetched slots, the first whose fingerprint field
//! equals `fp(k)` ([`keyword_pir_core::PickDecode`]). `Scf` is not `SumDecode`, so it composes
//! with `Sigma_part` and `Sigma_gen` but not with `OneLane` or `Sigma_hom`.
//!
//! Sizing has no default: [`Scf::new`] takes a [`SegmentRule`]. `Pow2AtMostLoad(0.96)` gives
//! `4 * 2^18` slots at `m = 10^6` (expansion `1.0486`); `FromNumItems` doubles that (`2.10`).
//!
//! The update paths of the source (delete, update, mutation log) are not ported.
use keyword_pir_core::ct::ct_eq_u64_mask;
use keyword_pir_core::{
    Adapter, AdapterBounds, AdapterPlan, Basis, BuildCtx, CellArray, EncodeReport, Encoded, Error,
    Geometry, KvSource, Limits, Log2Prob, Partite, PayloadCodec, PickDecode, PlanBasis, Probe,
    RelaxedDb, Result, StoreShape, Wire,
};
use rand_chacha::ChaCha20Rng;
use std::collections::HashSet;

mod hash;
mod sizing;
mod table;

pub use hash::MAX_ARITY;
pub use sizing::{MAX_KICKS, MAX_SEGMENT, SegmentRule};

use hash::KeyHasher;
use table::Table;

/// Reseeding attempts before `Error::Build` (design 05 section 3.4).
pub const MAX_ATTEMPTS: u32 = 16;

/// Doublings of the segment that the opt-in `grow_on_fail` ([`Scf::with_grow`]) may add
/// after every reseed of a size has failed (design 05 section 3.4).
pub const MAX_GROWTHS: u32 = 3;

/// Largest supported bucket size (slots per bucket).
pub const MAX_BUCKET: u32 = 4;

/// Seed label of attempt `a`: `ctx.seed().derive_indexed(LABEL_ATTEMPT, a)`.
const LABEL_ATTEMPT: &str = "scf/attempt";
/// Seed label of the kick stream: `ctx.seed().derive(LABEL_KICK)` (D79).
const LABEL_KICK: &str = "scf/kick";

/// The segmented cuckoo adapter. See the crate documentation.
#[derive(Clone, Debug)]
pub struct Scf {
    arity: u32,
    bucket: u32,
    f: u32,
    rule: SegmentRule,
    grow: bool,
}

impl Scf {
    /// `arity` in `2..=8`, `bucket` in `1..=4`, `fingerprint_bits` in `1..=64` and large enough
    /// that the false-positive bound `arity * bucket * (2^f + 2) / 4^f` is below one (for
    /// example `f = 3` at `(3, 1)`, while `f = 2` gives 1.125 and is rejected), and a
    /// segment-sizing `rule` (there is no default, D66). The `f` check is a cross-parameter
    /// rule that the recipe grammar does not repeat.
    pub fn new(arity: u32, bucket: u32, fingerprint_bits: u32, rule: SegmentRule) -> Result<Self> {
        if !(2..=MAX_ARITY_U32).contains(&arity) {
            return Err(Error::invalid("scf arity must be in 2..=8"));
        }
        if !(1..=MAX_BUCKET).contains(&bucket) {
            return Err(Error::invalid("scf bucket must be in 1..=4"));
        }
        if !(1..=64).contains(&fingerprint_bits)
            || log2_slot_hit(u64::from(arity * bucket), fingerprint_bits) >= 0.0
        {
            return Err(Error::invalid(
                "scf fingerprint bits must be in 1..=64 and keep arity * bucket * (2^f + 2) / 4^f below one",
            ));
        }
        rule.validate()?;
        Ok(Scf {
            arity,
            bucket,
            f: fingerprint_bits,
            rule,
            grow: false,
        })
    }

    /// Opt in to `grow_on_fail` (design 05 section 3.4). When all [`MAX_ATTEMPTS`] reseeds of
    /// the sized table fail, the segment doubles and the reseeds run again, at most
    /// [`MAX_GROWTHS`] times; then `Error::Build`. Growth doubles the expansion `e` and is
    /// not part of [`Adapter::plan`], which reports the base sizing. The `Public` records the
    /// grown segment, so decoding is unchanged.
    #[must_use]
    pub fn with_grow(mut self, grow: bool) -> Self {
        self.grow = grow;
        self
    }

    /// Is `grow_on_fail` enabled?
    pub fn grow(&self) -> bool {
        self.grow
    }

    /// Segments `d`.
    pub fn arity(&self) -> u32 {
        self.arity
    }

    /// Slots per bucket.
    pub fn bucket(&self) -> u32 {
        self.bucket
    }

    /// The segment-sizing rule.
    pub fn rule(&self) -> SegmentRule {
        self.rule
    }

    /// Buckets per segment for `m` items under the rule.
    pub fn segment_for(&self, m: u64) -> Result<u64> {
        self.rule.segment(m, self.arity, self.bucket)
    }

    /// Does `pp` match this configuration in every decode-relevant field (R1)?
    fn accepts(&self, pp: &ScfPublic) -> bool {
        pp.arity == self.arity
            && pp.bucket == self.bucket
            && pp.codec.fingerprint_bits() == self.f
            && segment_ok(pp.segment)
    }

    fn hasher(&self, pp: &ScfPublic) -> KeyHasher {
        KeyHasher::new(&pp.seed, self.f, u32::try_from(pp.segment).unwrap_or(1))
    }
}

const MAX_ARITY_U32: u32 = 8;

fn segment_ok(segment: u64) -> bool {
    segment.is_power_of_two() && segment <= MAX_SEGMENT
}

/// `pp_R` of [`Scf`]: the codec, the arity, the bucket size, the segment length and the
/// public seed of the successful attempt (64 bytes). Never the master seed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScfPublic {
    codec: PayloadCodec,
    arity: u32,
    bucket: u32,
    segment: u64,
    seed: [u8; 32],
}

impl ScfPublic {
    /// Buckets per segment.
    pub fn segment(&self) -> u64 {
        self.segment
    }

    /// Segments.
    pub fn arity(&self) -> u32 {
        self.arity
    }

    /// Slots per bucket.
    pub fn bucket(&self) -> u32 {
        self.bucket
    }
}

/// 64 bytes: codec (16), arity `u32`, bucket `u32`, segment `u64`, seed (32). Decoding checks
/// the arity, the bucket size and the segment length (a power of two, at most `2^30`).
impl Wire for ScfPublic {
    fn payload_len(&self) -> usize {
        64
    }
    fn encoded_len(&self) -> usize {
        64
    }
    fn encode_into(&self, out: &mut Vec<u8>) {
        self.codec.encode_into(out);
        self.arity.encode_into(out);
        self.bucket.encode_into(out);
        self.segment.encode_into(out);
        self.seed.encode_into(out);
    }
    fn decode(input: &mut &[u8]) -> Result<Self> {
        let codec = PayloadCodec::decode(input)?;
        let arity = u32::decode(input)?;
        let bucket = u32::decode(input)?;
        let segment = u64::decode(input)?;
        let seed = <[u8; 32]>::decode(input)?;
        if !(2..=MAX_ARITY_U32).contains(&arity)
            || !(1..=MAX_BUCKET).contains(&bucket)
            || !segment_ok(segment)
        {
            return Err(Error::Wire {
                what: "scf public parameters",
            });
        }
        Ok(ScfPublic {
            codec,
            arity,
            bucket,
            segment,
            seed,
        })
    }
}

/// `log2` of the chance that a uniform fingerprint of an absent key equals one of `slots`
/// stored fingerprints. A fingerprint is uniform in `[1, 2^f - 1]` with 0 folded onto 1, so
/// two independent ones agree with probability `(2^f + 2) / 4^f`.
fn log2_slot_hit(slots: u64, f: u32) -> f64 {
    if slots == 0 {
        return f64::NEG_INFINITY;
    }
    let f = f64::from(f);
    // log2 of slots * (2^f + 2) / 4^f = log2(slots) - f + log2(1 + 2^(1 - f))
    (slots as f64).log2() - f + (1.0 + (1.0 - f).exp2()).log2()
}

fn prob(v: f64) -> Log2Prob {
    Log2Prob::new(v).unwrap_or(Log2Prob::ONE)
}

impl Adapter for Scf {
    type Public = ScfPublic;
    type Private = ();

    fn name(&self) -> String {
        let sizing = match self.rule {
            SegmentRule::Pow2AtMostLoad(l) => format!("pow2_load({l})"),
            SegmentRule::FromNumItems => "from_num_items".to_string(),
        };
        let grow = if self.grow { ",grow=true" } else { "" };
        format!(
            "scf{{arity={},bucket={},sizing={sizing},f={}{grow}}}",
            self.arity, self.bucket, self.f
        )
    }

    fn probes(&self) -> usize {
        self.arity as usize
    }

    fn fingerprint_bits(&self) -> u32 {
        self.f
    }

    fn cell_width(&self, codec: &PayloadCodec) -> u32 {
        self.bucket.saturating_mul(codec.width())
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
        let m = u64::try_from(kv.len()).unwrap_or(u64::MAX);
        if m == 0 {
            return Err(Error::invalid("scf needs at least one key"));
        }
        // Sizes are validated before anything is allocated: the sizing, the base table and the
        // duplicate set (D106), then the duplicate pass.
        let base = self.segment_for(m)?;
        let w = codec.width();
        check_alloc(
            ctx.limits(),
            u64::from(self.arity) * base * u64::from(self.bucket),
            w,
        )?;
        check_dup_set(ctx.limits(), m)?;
        ctx.phase("place", || reject_duplicates(kv))?;
        let w_us = w as usize;
        let arity = self.arity as usize;
        let mut rng: ChaCha20Rng = ctx.seed().derive(LABEL_KICK).expand();
        let mut total_kicks = 0u64;
        let mut attempt = 0u32;
        let growths = if self.grow { MAX_GROWTHS } else { 0 };
        for growth in 0..=growths {
            let seg = match base.checked_shl(growth) {
                Some(s) if s <= MAX_SEGMENT && (s >> growth) == base => s,
                _ => break,
            };
            let seg32 = u32::try_from(seg).map_err(|_| Error::invariant("segment exceeds u32"))?;
            let slots = u64::from(self.arity) * seg * u64::from(self.bucket);
            check_alloc(ctx.limits(), slots, w)?;
            let mut table = Table::new(arity, self.bucket as usize, seg32, w_us);
            for a in 0..MAX_ATTEMPTS {
                let seed = ctx.seed().derive_indexed(LABEL_ATTEMPT, u64::from(attempt));
                attempt += 1;
                let hasher = KeyHasher::new(seed.as_bytes(), self.f, seg32);
                if a > 0 {
                    table.reset();
                }
                let placed = ctx.phase("place", || {
                    place_all(kv, codec, &hasher, arity, &mut table, &mut rng)
                })?;
                total_kicks += table.kicks;
                if !placed {
                    continue;
                }
                let public = ScfPublic {
                    codec: *codec,
                    arity: self.arity,
                    bucket: self.bucket,
                    segment: seg,
                    seed: *seed.as_bytes(),
                };
                let db = into_db(table.into_parts(), self.cell_width(codec), codec)?;
                let mut metrics = vec![
                    ("load", m as f64 / slots as f64),
                    ("kicks", total_kicks as f64),
                    ("segment", seg as f64),
                ];
                if self.grow {
                    metrics.push(("growths", f64::from(growth)));
                }
                return Ok(Encoded {
                    db,
                    public,
                    private: (),
                    report: EncodeReport {
                        attempts: attempt,
                        metrics,
                    },
                });
            }
        }
        Err(build_exhausted(attempt, self.grow))
    }

    fn codec(&self, pp: &ScfPublic) -> PayloadCodec {
        pp.codec
    }

    fn geometry(&self, pp: &ScfPublic) -> Geometry {
        Geometry {
            part_lens: vec![pp.segment; pp.arity as usize],
            cell_width: pp.bucket.saturating_mul(pp.codec.width()),
        }
    }

    fn part_len(&self, pp: &ScfPublic, part: u32) -> u64 {
        if part < pp.arity { pp.segment } else { 0 }
    }

    fn locate(&self, pp: &ScfPublic, key: &[u8], out: &mut Vec<Probe>) {
        out.clear();
        let arity = self.arity as usize;
        if !self.accepts(pp) {
            // positions the PIR rejects: the count stays `probes()`
            out.extend((0..self.arity).map(|part| Probe {
                part,
                pos: u64::MAX,
            }));
            return;
        }
        let (_, cand) = self.hasher(pp).candidates(key, arity);
        out.extend(
            cand.iter()
                .take(arity)
                .enumerate()
                .map(|(j, &local)| Probe {
                    part: u32::try_from(j).unwrap_or(0),
                    pos: u64::from(local),
                }),
        );
    }

    fn decode(&self, pp: &ScfPublic, key: &[u8], cells: &[&[u16]]) -> Option<Vec<u8>> {
        if !self.accepts(pp) {
            return None;
        }
        let codec = &pp.codec;
        let w = codec.width() as usize;
        let b = self.bucket as usize;
        if cells.len() != self.arity as usize || cells.iter().any(|c| c.len() != b * w) {
            return None;
        }
        let (fp, _) = self.hasher(pp).digest(key);
        // Every slot is read and decoded, and the first match is selected with masks (no branch
        // on the comparison): which one matched must not shorten the work.
        let value_bytes = codec.value_bytes() as usize;
        let mut found = 0u64;
        let mut out = vec![0u8; value_bytes];
        let mut tmp = vec![0u8; value_bytes];
        for cell in cells {
            for slot in cell.chunks_exact(w) {
                let hit = ct_eq_u64_mask(codec.fingerprint(slot), fp);
                let take_it = u8::try_from(hit & !found & 0xFF).unwrap_or(0);
                codec.value_into(slot, &mut tmp);
                for (o, t) in out.iter_mut().zip(&tmp) {
                    *o |= *t & take_it;
                }
                found |= hit;
            }
        }
        (found != 0).then_some(out)
    }

    fn bounds(&self, pp: &ScfPublic) -> AdapterBounds {
        let slots = u64::from(pp.arity) * u64::from(pp.bucket);
        let f = pp.codec.fingerprint_bits();
        AdapterBounds {
            log2_delta: prob(log2_slot_hit(slots.saturating_sub(1), f)),
            log2_xi: prob(log2_slot_hit(slots, f)),
            basis: Basis::Derived,
        }
    }

    fn plan(&self, shape: StoreShape, codec: &PayloadCodec) -> AdapterPlan {
        // A store the rule cannot size is an unbuildable layout: empty parts, which every PIR's
        // `plan` refuses (the convention of `WholeRows::plan`, D107), and an infinite expansion
        // instead of a capped table with an impossible `e < 1`.
        let (seg, expansion) = match self.segment_for(shape.m) {
            Ok(seg) => {
                let slots = u64::from(self.arity) * seg * u64::from(self.bucket);
                (seg, slots as f64 / (shape.m.max(1) as f64))
            }
            Err(_) => (0, f64::INFINITY),
        };
        let slot_count = u64::from(self.arity) * u64::from(self.bucket);
        AdapterPlan {
            d: self.arity,
            parts: vec![seg; self.arity as usize],
            cell_width: self.cell_width(codec),
            expansion,
            bounds: AdapterBounds {
                log2_delta: prob(log2_slot_hit(slot_count - 1, self.f)),
                log2_xi: prob(log2_slot_hit(slot_count, self.f)),
                basis: Basis::Derived,
            },
            seed_bytes: 64,
            map_bytes: 0,
            aux_bytes: 0,
            basis: PlanBasis::Model,
            window: None,
        }
    }
}

impl Partite for Scf {}

impl PickDecode for Scf {
    fn candidate_slots(&self, pp: &ScfPublic) -> usize {
        pp.arity as usize * pp.bucket as usize
    }
}

/// The error after every attempt failed: the true attempt count, and whether growth ran.
fn build_exhausted(attempts: u32, grow: bool) -> Error {
    Error::Build {
        what: if grow {
            "scf insertion (after growth)"
        } else {
            "scf insertion"
        },
        attempts,
    }
}

/// Distinct keys (A7): the source never checked.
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
        "scf duplicate-key set",
        u64::try_from(8 * u128::from(m)).unwrap_or(u64::MAX),
    )
}

/// Check the table size against the allocation ceiling before allocating: `u32` words of the
/// `u16` payload cells plus two words per slot fingerprint.
fn check_alloc(limits: &Limits, slots: u64, w: u32) -> Result<()> {
    let elems = u128::from(slots) * u128::from(w);
    let words = elems.div_ceil(2) + 2 * u128::from(slots);
    limits.check("scf table", u64::try_from(words).unwrap_or(u64::MAX))
}

/// Insert every key in index order. `Ok(false)` when an insertion ran out of kicks.
fn place_all(
    kv: &dyn KvSource,
    codec: &PayloadCodec,
    hasher: &KeyHasher,
    arity: usize,
    table: &mut Table,
    rng: &mut ChaCha20Rng,
) -> Result<bool> {
    let mut key = Vec::new();
    let mut value = vec![0u8; kv.value_len()];
    let mut payload = vec![0u16; codec.width() as usize];
    for i in 0..kv.len() {
        kv.key_into(i, &mut key)?;
        kv.value_into(i, &mut value)?;
        let (fp, cand) = hasher.candidates(&key, arity);
        codec.encode(fp, &value, &mut payload)?;
        if !table.insert(fp, &payload, &cand, MAX_KICKS, rng) {
            return Ok(false);
        }
    }
    Ok(true)
}

/// The segment vectors of the table become the parts of the database, without a copy.
fn into_db(parts: Vec<Vec<u16>>, cell_width: u32, codec: &PayloadCodec) -> Result<RelaxedDb> {
    let parts = parts
        .into_iter()
        .map(|cells| CellArray::new(codec.space(), cell_width, cells))
        .collect::<Result<Vec<_>>>()?;
    RelaxedDb::new(parts)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// F-ADPB-11: the error carries the number of attempts that ran, and says when growth ran.
    #[test]
    fn exhausted_build_reports_the_true_attempt_count() {
        match build_exhausted(MAX_ATTEMPTS, false) {
            Error::Build { what, attempts } => {
                assert_eq!((what, attempts), ("scf insertion", MAX_ATTEMPTS));
            }
            e => panic!("{e}"),
        }
        let all = MAX_ATTEMPTS * (MAX_GROWTHS + 1);
        match build_exhausted(all, true) {
            Error::Build { what, attempts } => {
                assert_eq!(attempts, 64);
                assert!(what.contains("growth"), "{what}");
            }
            e => panic!("{e}"),
        }
    }
}

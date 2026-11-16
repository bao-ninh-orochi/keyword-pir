//! # keyword-pir-mphf
//!
//! [`Mphf`], the minimal-perfect-hash adapter of Liang et al.'s layout.
//!
//! A key `k` has a 64-bit digest `D(k)`. A minimal perfect hash function (MPHF) over the digests of the `m` stored
//! keys gives each key a distinct position in `[m]`; the cell at that position is the payload `fp(k) || v`. There
//! is no padding and no slack: the expansion is exactly 1 and the adapter has `d = 1` probe. The price is the
//! size of the function in `Public`, about 2.12 bits per key with PHast (about 265 kB at `m = 10^6`).
//!
//! # Capabilities
//!
//! The same as `HashBins`: `Adapter + Partite + Windowed + UnitWindowed + PickDecode + SumDecode + Mergeable`.
//! The cell is the single slot, so decoding compares the cell's fingerprint with `fp(k)` in constant time. An
//! absent key maps to an arbitrary cell and passes the check with probability `2^-f`.
//!
//! # Algorithms
//!
//! [`MphfAlgo::Phast`] is `ph::phast::Function` (PHast, 8-bit seeds, 2.12 bits per key measured) and the default.
//! [`MphfAlgo::Fmph`] is `ph::fmph::GOFunction` (FMPHGO, 16-bit groups, 4-bit seeds, about 2.16 bits per key).
//!
//! # Hash labels and reseeding
//!
//! Attempt `a` uses the seed `ctx.seed().derive_indexed("mphf/attempt", a)`. The digest is
//! `hash_u64("mphf/digest", seed, 0, key)` and the fingerprint seed is `seed.derive("mphf/fingerprint")`. If two
//! digests collide (probability about `m^2 / 2^65`) the next attempt is used; `Public` holds the seed of the
//! attempt that succeeded, not the master seed.
//!
//! # Threads
//!
//! The build is single-threaded in every profile: `ph`'s multi-threaded paths may order work differently, and the
//! reference profile compares serialized bytes at `threads = 1` and `threads = 4` (law A5). `ctx.threads()` is
//! therefore ignored and the output is identical for every thread count. `ph` hashes with
//! a fixed splitmix64-style mixer, so the bytes do not depend on the compiler or the platform.
//!
//! # Corrupt `Public`
//!
//! `ph` reads untrusted bytes without validation. [`MphfPublic`] therefore parses the serialized function
//! itself before `ph` sees it (`validate.rs`): every count is checked against the bytes that remain, and every
//! index an evaluator can form is checked against the arrays it reads. Evaluation of an absent key can still
//! reach an `unreachable!` inside `ph::phast::Function::get` (a key whose bucket is empty on every level); that
//! panic, and any other panic inside `ph`, is caught and the key maps to cell 0. What remains is documented in
//! `docs/adapters/mphf.md`: the validated stream may still be a wrong function (positions in range, wrong cells),
//! and a failed allocation would abort (the allocations are bounded by the validated byte length).
//!
//! # Bounds and plan
//!
//! `delta_R = 0` (the function is exact on the stored keys) and `xi_R = 2^-f`, both `Derived`.
//! `plan.map_bytes` models the serialized size as `bits_per_key * m / 8` (2.12 for PHast, 2.16 for FMPHGO;
//! `PlanBasis::Model`); after a build [`MphfPublic::map_bytes`] is the measured size. The compose cost report of
//! a built instance still takes the plan's modelled size (D96).
#![warn(missing_debug_implementations)]
use keyword_pir_core::ct::ct_eq_u64_mask;
use keyword_pir_core::wire::take;
use keyword_pir_core::{
    Adapter, AdapterBounds, AdapterPlan, Basis, BuildCtx, CellArray, EncodeReport, Encoded, Error,
    Geometry, KvSource, Log2Prob, Mergeable, Partite, PayloadCodec, PickDecode, PlanBasis, Probe,
    RelaxedDb, Result, Seed, StoreShape, SumDecode, UnitWindowed, Window, Windowed, Wire,
    check_distinct, sum_decode,
};
use keyword_pir_hash::{FingerprintBits, fingerprint_with, hash_u64};
use ph::fmph::{GOBuildConf, GOConf, GOFunction, TwoToPowerBitsStatic};
use ph::phast::compressed_array::Compact;
use ph::phast::{Function, Params, SeedOnly, bits_per_seed_to_100_bucket_size};
use ph::seeds::Bits8;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;

mod hasher;
mod validate;

use hasher::DigestBuild;

/// Total build attempts, one per derived seed, before [`Error::Build`]; fixed, not configurable (digest collisions have probability about `m^2 / 2^65` per attempt).
pub const MAX_ATTEMPTS: u32 = 16;
/// Modelled size of a PHast function, bits per key (measured 2.117 at `m = 10^6`).
pub const PHAST_BITS_PER_KEY: f64 = 2.12;
/// Modelled size of an FMPHGO function, bits per key (measured 2.160).
pub const FMPH_BITS_PER_KEY: f64 = 2.16;

/// Fixed part of the wire form: algorithm 1, `m` 8, seed 32, codec 16.
const FIXED_BYTES: usize = 1 + 8 + 32 + 16;
/// A serialized function is rejected above `SLACK_BYTES + MAX_BYTES_PER_KEY * m` (honest ones take 0.3 bytes per
/// key plus a small header).
const SLACK_BYTES: u64 = 1024;
const MAX_BYTES_PER_KEY: u64 = 2;

/// Label of the seed of build attempt `a` (`ctx.seed().derive_indexed(ATTEMPT, a)`).
const ATTEMPT: &str = "mphf/attempt";
const DIGEST: &str = "mphf/digest";
const FINGERPRINT: &str = "mphf/fingerprint";

type PhastFn = Function<Bits8, SeedOnly, Compact, DigestBuild>;
type FmphFn = GOFunction<TwoToPowerBitsStatic<4>, TwoToPowerBitsStatic<2>, DigestBuild>;

/// Which `ph` function backs the adapter.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
#[non_exhaustive]
pub enum MphfAlgo {
    /// `ph::phast::Function`, about 2.12 bits per key.
    #[default]
    Phast,
    /// `ph::fmph::GOFunction`, about 2.16 bits per key.
    Fmph,
}

impl MphfAlgo {
    fn wire_id(self) -> u8 {
        match self {
            MphfAlgo::Phast => 1,
            MphfAlgo::Fmph => 2,
        }
    }

    fn from_wire(id: u8) -> Option<Self> {
        match id {
            1 => Some(MphfAlgo::Phast),
            2 => Some(MphfAlgo::Fmph),
            _ => None,
        }
    }

    fn bits_per_key(self) -> f64 {
        match self {
            MphfAlgo::Phast => PHAST_BITS_PER_KEY,
            MphfAlgo::Fmph => FMPH_BITS_PER_KEY,
        }
    }

    /// The spelling used in expressions: `phast` or `fmph`.
    pub fn label(self) -> &'static str {
        match self {
            MphfAlgo::Phast => "phast",
            MphfAlgo::Fmph => "fmph",
        }
    }
}

/// The deserialized function, shared between clones of [`MphfPublic`].
enum Eval {
    Phast(PhastFn),
    Fmph(FmphFn),
}

impl Eval {
    /// Position of a digest. Never panics: a panic inside `ph` (an absent digest that falls through every level of
    /// a PHast function) is caught and reported as `None`.
    fn position(&self, digest: u64) -> Option<u64> {
        let r = catch_unwind(AssertUnwindSafe(|| match self {
            Eval::Phast(f) => u64::try_from(f.get(&digest)).ok(),
            Eval::Fmph(f) => f.get(&digest),
        }));
        r.unwrap_or(None)
    }

    /// The structural check of [`Eval::read`] alone.
    fn check(algo: MphfAlgo, bytes: &[u8]) -> std::result::Result<(), &'static str> {
        match algo {
            MphfAlgo::Phast => validate::phast(bytes),
            MphfAlgo::Fmph => validate::fmph(bytes),
        }
    }

    /// Validate, then read, a serialized function.
    fn read(algo: MphfAlgo, bytes: &[u8]) -> Result<Eval> {
        let bad = |what: &'static str| Error::Wire { what };
        let parsed = match algo {
            MphfAlgo::Phast => {
                validate::phast(bytes).map_err(bad)?;
                catch_unwind(AssertUnwindSafe(|| {
                    PhastFn::read_with_hasher_sc(&mut &bytes[..], DigestBuild, SeedOnly)
                        .map(Eval::Phast)
                }))
            }
            MphfAlgo::Fmph => {
                validate::fmph(bytes).map_err(bad)?;
                catch_unwind(AssertUnwindSafe(|| {
                    FmphFn::read_with_hasher(&mut &bytes[..], DigestBuild).map(Eval::Fmph)
                }))
            }
        };
        match parsed {
            Ok(Ok(e)) => Ok(e),
            _ => Err(bad("unreadable mphf")),
        }
    }
}

/// `pp_R` of [`Mphf`]: the serialized function, the digest seed and the codec.
///
/// Wire form: algorithm (u8), `m` (u64), seed (32), codec (16), then the serialized function as a `u64` byte count
/// and the bytes. `payload_len = 57 + map_bytes`; `encoded_len` adds the 8-byte count. Decoding validates the
/// function (see the crate documentation) and fails with [`Error::Wire`] on anything malformed.
#[derive(Clone)]
pub struct MphfPublic {
    algo: MphfAlgo,
    m: u64,
    seed: [u8; 32],
    codec: PayloadCodec,
    bytes: Arc<[u8]>,
    eval: Arc<Eval>,
}

impl std::fmt::Debug for MphfPublic {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MphfPublic")
            .field("algo", &self.algo)
            .field("m", &self.m)
            .field("map_bytes", &self.bytes.len())
            .finish_non_exhaustive()
    }
}

impl PartialEq for MphfPublic {
    fn eq(&self, o: &Self) -> bool {
        self.algo == o.algo
            && self.m == o.m
            && self.seed == o.seed
            && self.codec == o.codec
            && self.bytes == o.bytes
    }
}

impl MphfPublic {
    /// The algorithm.
    pub fn algo(&self) -> MphfAlgo {
        self.algo
    }

    /// Number of keys (cells).
    pub fn m(&self) -> u64 {
        self.m
    }

    /// Measured size of the serialized function in bytes: the `map_bytes` column.
    pub fn map_bytes(&self) -> usize {
        self.bytes.len()
    }

    /// The serialized function.
    pub fn function_bytes(&self) -> &[u8] {
        &self.bytes
    }

    fn digest(&self, key: &[u8]) -> u64 {
        hash_u64(DIGEST, &self.seed, 0, key)
    }

    /// The position of `key`, reduced into `[m]` (a key outside the stored set gets an arbitrary cell).
    fn position(&self, key: &[u8]) -> u64 {
        match self.eval.position(self.digest(key)) {
            Some(p) if self.m > 0 => p % self.m,
            _ => 0,
        }
    }
}

impl Wire for MphfPublic {
    fn payload_len(&self) -> usize {
        FIXED_BYTES + self.bytes.len()
    }

    fn encoded_len(&self) -> usize {
        FIXED_BYTES + 8 + self.bytes.len()
    }

    fn encode_into(&self, out: &mut Vec<u8>) {
        self.algo.wire_id().encode_into(out);
        self.m.encode_into(out);
        self.seed.encode_into(out);
        self.codec.encode_into(out);
        u64::try_from(self.bytes.len())
            .unwrap_or(u64::MAX)
            .encode_into(out);
        out.extend_from_slice(&self.bytes);
    }

    fn decode(input: &mut &[u8]) -> Result<Self> {
        let algo = MphfAlgo::from_wire(u8::decode(input)?).ok_or(Error::Wire {
            what: "unknown mphf algorithm",
        })?;
        let m = u64::decode(input)?;
        let seed = <[u8; 32]>::decode(input)?;
        let codec = PayloadCodec::decode(input)?;
        let len = u64::decode(input)?;
        if m == 0 {
            return Err(Error::Wire { what: "empty mphf" });
        }
        let cap = MAX_BYTES_PER_KEY
            .saturating_mul(m)
            .saturating_add(SLACK_BYTES);
        if len > cap {
            return Err(Error::Wire {
                what: "mphf larger than any honest function",
            });
        }
        // `take` checks the count against the remaining input before anything is allocated.
        let raw = take(
            input,
            usize::try_from(len).map_err(|_| Error::Wire { what: "length" })?,
        )?;
        let eval = Eval::read(algo, raw)?;
        Ok(MphfPublic {
            algo,
            m,
            seed,
            codec,
            bytes: Arc::from(raw),
            eval: Arc::new(eval),
        })
    }
}

/// The MPHF adapter: algorithm and fingerprint bits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Mphf {
    algo: MphfAlgo,
    f: FingerprintBits,
}

impl Mphf {
    /// `1 <= f <= 64`; otherwise [`Error::InvalidParams`].
    pub fn new(algo: MphfAlgo, f: u32) -> Result<Self> {
        let f = FingerprintBits::new(f)
            .map_err(|_| Error::invalid("mphf fingerprint bits must be in 1..=64"))?;
        Ok(Mphf { algo, f })
    }

    /// A PHast-backed adapter.
    pub fn phast(f: u32) -> Result<Self> {
        Self::new(MphfAlgo::Phast, f)
    }

    /// An FMPHGO-backed adapter.
    pub fn fmph(f: u32) -> Result<Self> {
        Self::new(MphfAlgo::Fmph, f)
    }

    /// The algorithm.
    pub fn algo(&self) -> MphfAlgo {
        self.algo
    }

    /// Build a function over `digests` (distinct), single-threaded. `None` if the build fails (FMPHGO only).
    fn build(&self, digests: &[u64]) -> Option<(Eval, Vec<u8>)> {
        let mut bytes = Vec::new();
        let eval = match self.algo {
            MphfAlgo::Phast => {
                let params = Params::new(Bits8, bits_per_seed_to_100_bucket_size(8));
                let f = PhastFn::with_slice_p_hash_sc(digests, &params, DigestBuild, SeedOnly);
                f.write(&mut bytes).ok()?;
                Eval::Phast(f)
            }
            MphfAlgo::Fmph => {
                let goconf = GOConf::hash_bps_bpg(
                    DigestBuild,
                    TwoToPowerBitsStatic::<2>,
                    TwoToPowerBitsStatic::<4>,
                );
                let conf = GOBuildConf::with_mt(goconf, false);
                let f = FmphFn::try_with_conf_stats(digests.to_vec(), conf, &mut ())?;
                f.write(&mut bytes).ok()?;
                Eval::Fmph(f)
            }
        };
        Some((eval, bytes))
    }
}

fn to_usize(x: u64, what: &'static str) -> Result<usize> {
    usize::try_from(x).map_err(|_| Error::TooLarge {
        what,
        words: x,
        max: u64::try_from(usize::MAX).unwrap_or(u64::MAX),
    })
}

fn mphf_bounds(f: u32) -> AdapterBounds {
    AdapterBounds {
        log2_delta: Log2Prob::ZERO,
        log2_xi: Log2Prob::new(-f64::from(f)).unwrap_or(Log2Prob::ONE),
        basis: Basis::Derived,
    }
}

impl Adapter for Mphf {
    type Public = MphfPublic;
    type Private = ();

    fn name(&self) -> String {
        format!("mphf{{algo={},f={}}}", self.algo.label(), self.f.get())
    }

    fn probes(&self) -> usize {
        1
    }

    fn fingerprint_bits(&self) -> u32 {
        self.f.get()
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
        if m == 0 {
            return Err(Error::invalid("mphf needs at least one key"));
        }
        let m64 = u64::try_from(m).unwrap_or(u64::MAX);
        let w = codec.width() as usize;
        let total = m64
            .checked_mul(u64::from(codec.width()))
            .ok_or(Error::TooLarge {
                what: "mphf cells",
                words: u64::MAX,
                max: ctx.limits().max_buffer_words,
            })?;
        // `u32` words, checked before anything is allocated (D106): the `m * w` `u16` cells, two per word, and
        // the duplicate-key set, about eight words per key. The set is freed before the cells are filled, and
        // the per-attempt digests and positions take about six words per key; counting the set on top of the cells
        // bounds every phase.
        let words = u128::from(total).div_ceil(2) + 8 * u128::from(m64);
        ctx.limits().check(
            "mphf cells and duplicate-key set",
            u64::try_from(words).unwrap_or(u64::MAX),
        )?;

        // Exact duplicate keys are an error, not a reseed.
        ctx.phase("place", || check_distinct(kv))?;

        for attempt in 0..MAX_ATTEMPTS {
            let seed: Seed = ctx.seed().derive_indexed(ATTEMPT, u64::from(attempt));
            let fp_seed = seed.derive(FINGERPRINT);
            let digests = ctx.phase("place", || -> Result<Vec<u64>> {
                let mut key = Vec::new();
                let mut out = Vec::with_capacity(m);
                for i in 0..m {
                    kv.key_into(i, &mut key)?;
                    out.push(hash_u64(DIGEST, seed.as_bytes(), 0, &key));
                }
                Ok(out)
            })?;
            let mut sorted = digests.clone();
            sorted.sort_unstable();
            if sorted.windows(2).any(|p| p[0] == p[1]) {
                continue;
            }
            drop(sorted);
            let Some((eval, bytes)) = ctx.phase("solve", || self.build(&digests)) else {
                continue;
            };
            // What a client will accept must include what the server built.
            if Eval::check(self.algo, &bytes).is_err() {
                continue;
            }
            // The function must be a bijection onto [m]; anything else is a failed attempt.
            let positions = ctx.phase("place", || -> Option<Vec<usize>> {
                let mut seen = vec![false; m];
                let mut pos = Vec::with_capacity(m);
                for d in &digests {
                    let p = usize::try_from(eval.position(*d)?).ok()?;
                    let slot = seen.get_mut(p)?;
                    if std::mem::replace(slot, true) {
                        return None;
                    }
                    pos.push(p);
                }
                Some(pos)
            });
            let Some(positions) = positions else {
                continue;
            };
            let data = ctx.phase("solve", || -> Result<Vec<u16>> {
                let mut data = vec![0u16; to_usize(total, "mphf cells")?];
                let mut key = Vec::new();
                let mut value = vec![0u8; kv.value_len()];
                for (i, &p) in positions.iter().enumerate() {
                    kv.key_into(i, &mut key)?;
                    kv.value_into(i, &mut value)?;
                    let fp = fingerprint_with(fp_seed.as_bytes(), &key, self.f);
                    let dst = data
                        .get_mut(p * w..(p + 1) * w)
                        .ok_or(Error::invariant("position out of range"))?;
                    codec.encode(fp, &value, dst)?;
                }
                Ok(data)
            })?;
            let db = RelaxedDb::single(CellArray::new(codec.space(), codec.width(), data)?);
            let map_bytes = bytes.len();
            let public = MphfPublic {
                algo: self.algo,
                m: m64,
                seed: *seed.as_bytes(),
                codec: *codec,
                bytes: Arc::from(bytes),
                eval: Arc::new(eval),
            };
            let report = EncodeReport {
                attempts: attempt + 1,
                metrics: vec![
                    ("map_bytes", map_bytes as f64),
                    ("bits_per_key", 8.0 * map_bytes as f64 / m as f64),
                ],
            };
            return Ok(Encoded {
                db,
                public,
                private: (),
                report,
            });
        }
        Err(Error::Build {
            what: "mphf construction",
            attempts: MAX_ATTEMPTS,
        })
    }

    fn codec(&self, pp: &MphfPublic) -> PayloadCodec {
        pp.codec
    }

    fn geometry(&self, pp: &MphfPublic) -> Geometry {
        Geometry {
            part_lens: vec![pp.m],
            cell_width: pp.codec.width(),
        }
    }

    fn part_len(&self, pp: &MphfPublic, part: u32) -> u64 {
        if part == 0 { pp.m } else { 0 }
    }

    fn locate(&self, pp: &MphfPublic, key: &[u8], out: &mut Vec<Probe>) {
        out.clear();
        out.push(Probe {
            part: 0,
            pos: pp.position(key),
        });
    }

    fn decode(&self, pp: &MphfPublic, key: &[u8], cells: &[&[u16]]) -> Option<Vec<u8>> {
        sum_decode(self, pp, key, cells)
    }

    fn bounds(&self, pp: &MphfPublic) -> AdapterBounds {
        mphf_bounds(pp.codec.fingerprint_bits())
    }

    fn plan(&self, shape: StoreShape, codec: &PayloadCodec) -> AdapterPlan {
        // u64 -> f64 may round above 2^53; the modelled size moves by far less than one byte.
        let map_bytes = (self.algo.bits_per_key() * shape.m as f64 / 8.0).ceil() as u64;
        AdapterPlan {
            d: 1,
            parts: vec![shape.m],
            cell_width: codec.width(),
            expansion: 1.0,
            bounds: mphf_bounds(self.f.get()),
            seed_bytes: FIXED_BYTES as u64,
            map_bytes,
            aux_bytes: 0,
            basis: PlanBasis::Model,
            window: Some(Window {
                segments: shape.m,
                tau: 1,
                d: 1,
            }),
        }
    }
}

impl Partite for Mphf {}

impl Windowed for Mphf {
    fn window(&self, pp: &MphfPublic) -> Window {
        Window {
            segments: pp.m,
            tau: 1,
            d: 1,
        }
    }
}

impl UnitWindowed for Mphf {}

impl PickDecode for Mphf {
    fn candidate_slots(&self, _pp: &MphfPublic) -> usize {
        1
    }
}

impl SumDecode for Mphf {
    fn coefficients(&self, _pp: &MphfPublic, _key: &[u8], out: &mut [u16]) {
        out.fill(1);
    }

    fn check(&self, pp: &MphfPublic, key: &[u8], merged: &[u16]) -> Option<Vec<u8>> {
        if pp.codec.fingerprint_bits() != self.f.get() || merged.len() != pp.codec.width() as usize
        {
            return None;
        }
        let fp_seed = Seed::from_bytes(pp.seed).derive(FINGERPRINT);
        let fp = fingerprint_with(fp_seed.as_bytes(), key, self.f);
        let hit = ct_eq_u64_mask(pp.codec.fingerprint(merged), fp);
        let mut out = vec![0u8; pp.codec.value_bytes() as usize];
        pp.codec.value_into(merged, &mut out);
        (hit != 0).then_some(out)
    }
}

impl Mergeable for Mphf {}

// PORTED-FROM: LanePIR crates/lanepir-keyword/src/rdb/bff.rs @ 13b6a5a4cc3f17970893baf998638be9bd0509ad (Apache-2.0)
// Changed: the `LinearWLocalRdb` glue is replaced by the `Adapter`, `Windowed`, `SumDecode` and `Mergeable` impls; only the record construction (`fp(k) || v` per key, then one peel) and the all-ones probe coefficients follow the source. The fingerprint seed is derived from the attempt seed (D80 (5)), the public geometry is two integers, and the reseeding loop, phases, bounds and plan are new.

//! The binary fuse filter adapter `Bff` (`05` section 3.1): arity 3 or 4, windowed, decoded by a
//! sum with every coefficient 1, hence `Mergeable`.
//!
//! **Encode.** Per attempt the seed `ctx.seed().derive_indexed("bff/attempt", a)` maps each key to
//! `d = arity` positions in `d` consecutive segments (XOF `bff/positions`); the fingerprint seed
//! is `attempt_seed.derive("bff/fingerprint")`, so the position and fingerprint oracles are
//! independent by domain separation and `Public` needs only the winning attempt seed (D80 (5)).
//! Peeling runs under `ctx.phase("peel", ..)`; cells are assigned in reverse peel order so that
//! `sum_j cells[h_j(k)] = fp(k) || v(k)` modulo `2^kappa`. After `max_attempts` (default 100)
//! failed attempts the build is `Error::Build { what: "bff peeling", .. }`, never a wrong decode.
//!
//! **Setup phases** (`BuildCtx::phase`, D13/D55; the bench maps the names to the `setup.csv`
//! columns): one `peel` phase per attempt, which also includes the `KvSource` reads, the
//! fingerprint hashing, the record encoding and the position hashing of that attempt, so it is not
//! comparable with the `fit` and `solve` phases of the Ribbon adapters.
use keyword_pir_core::ct::ct_eq_u64_mask;
use keyword_pir_core::{
    Adapter, AdapterBounds, AdapterPlan, Basis, BuildCtx, CellArray, EncodeReport, Encoded, Error,
    Geometry, KvSource, Log2Prob, Mergeable, PayloadCodec, PlanBasis, Probe, RelaxedDb, Result,
    Seed, StoreShape, SumDecode, Window, Windowed, sum_decode, wire_struct,
};

use crate::error::BffError;
use crate::geometry::BffGeometry;
use crate::peel::{check_duplicates, try_peel};
use crate::positions::{BffPositions, positions};

/// `derive` label of a build attempt: `ctx.seed().derive_indexed(ATTEMPT_LABEL, a)`.
pub const ATTEMPT_LABEL: &str = "bff/attempt";
/// `derive` label of the fingerprint seed, derived from the winning attempt seed.
pub const FINGERPRINT_LABEL: &str = "bff/fingerprint";

/// Total build attempts, one per derived seed, before the build fails (LanePIR's default); `Bff::with_max_attempts`
/// changes it.
pub const DEFAULT_MAX_ATTEMPTS: u32 = 100;

/// `pp_R` of the filter: the codec, the arity, the geometry as two integers (so the client never
/// recomputes it with floating point, D80 (5)) and the winning attempt seed. 60 bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BffPublic {
    /// The payload codec (16 bytes).
    pub codec: PayloadCodec,
    /// The arity `d`; re-checked by `decode` (R1).
    pub arity: u32,
    /// Cells per segment `tau`, a power of two.
    pub segment_len: u32,
    /// Starting positions `segment_count`; the array has `segment_count + arity - 1` segments.
    pub segment_count: u32,
    /// The seed of the attempt that peeled every key.
    pub seed: [u8; 32],
}
wire_struct!(BffPublic {
    codec,
    arity,
    segment_len,
    segment_count,
    seed
});

impl BffPublic {
    /// The geometry these values describe.
    ///
    /// # Errors
    /// [`Error::InvalidParams`] if the arity, segment length or segment count is invalid.
    pub fn geometry(&self) -> Result<BffGeometry> {
        BffGeometry::from_parts(self.arity, self.segment_len, self.segment_count)
            .map_err(Error::from)
    }

    fn fp_seed(&self) -> [u8; 32] {
        *Seed::from_bytes(self.seed)
            .derive(FINGERPRINT_LABEL)
            .as_bytes()
    }

    fn fingerprint(&self, key: &[u8]) -> u64 {
        keyword_pir_hash::fingerprint_with(&self.fp_seed(), key, self.codec.fp_bits())
    }
}

/// The binary fuse filter adapter.
#[derive(Clone, Debug)]
pub struct Bff {
    arity: u32,
    fingerprint_bits: u32,
    max_attempts: u32,
}

impl Bff {
    /// A filter of the given `arity` (3 or 4) and fingerprint width `f` in `1..=64`.
    ///
    /// # Errors
    /// [`Error::InvalidParams`] for any other arity or width.
    pub fn new(arity: u32, fingerprint_bits: u32) -> Result<Self> {
        if !matches!(arity, 3 | 4) {
            return Err(BffError::ArityUnsupported { arity }.into());
        }
        if !(1..=64).contains(&fingerprint_bits) {
            return Err(Error::invalid("fingerprint bits must be in 1..=64"));
        }
        Ok(Bff {
            arity,
            fingerprint_bits,
            max_attempts: DEFAULT_MAX_ATTEMPTS,
        })
    }

    /// Total attempts, each under a fresh derived seed, before the build fails with a build error (default
    /// [`DEFAULT_MAX_ATTEMPTS`]).
    ///
    /// # Errors
    /// [`Error::InvalidParams`] if `attempts` is zero: at least one attempt is needed for any build to succeed.
    pub fn with_max_attempts(mut self, attempts: u32) -> Result<Self> {
        if attempts == 0 {
            return Err(Error::invalid("max_attempts must be at least 1"));
        }
        self.max_attempts = attempts;
        Ok(self)
    }

    /// The arity `d`.
    #[must_use]
    pub fn arity(&self) -> u32 {
        self.arity
    }

    /// The geometry of `pp`, if valid and of this arity.
    fn geometry_of(&self, pp: &BffPublic) -> Option<BffGeometry> {
        if pp.arity != self.arity {
            return None;
        }
        pp.geometry().ok()
    }
}

impl Adapter for Bff {
    type Public = BffPublic;
    type Private = ();

    fn name(&self) -> String {
        format!("bff{{arity={},f={}}}", self.arity, self.fingerprint_bits)
    }

    fn probes(&self) -> usize {
        self.arity as usize
    }

    fn fingerprint_bits(&self) -> u32 {
        self.fingerprint_bits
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
        let m = kv.len();
        if m == 0 {
            return Err(Error::invalid("cannot encode an empty store"));
        }
        if kv.value_len() != codec.value_bytes() as usize {
            return Err(Error::ShapeMismatch {
                what: "value length",
                expected: u64::from(codec.value_bytes()),
                got: u64::try_from(kv.value_len()).unwrap_or(u64::MAX),
            });
        }
        if codec.fingerprint_bits() != self.fingerprint_bits {
            return Err(Error::invalid(
                "the codec's fingerprint bits differ from the adapter's",
            ));
        }
        let m64 = u64::try_from(m).map_err(|_| Error::invariant("m exceeds u64"))?;
        let geometry = BffGeometry::for_keys(self.arity, m64)?;
        let w = codec.width() as usize;
        // Everything one attempt allocates, in u32 words, before allocating any of it.
        let words = peak_words(
            m64,
            u64::from(geometry.array_len()),
            u64::from(codec.width()),
        );
        ctx.limits().check("bff cells", words)?;

        let mut keys = Vec::with_capacity(m);
        for i in 0..m {
            let mut k = Vec::new();
            kv.key_into(i, &mut k)?;
            keys.push(k);
        }
        check_duplicates(&keys)?;

        let mask = codec.space().mask();
        let mut records = vec![0u16; m * w];
        let mut value = vec![0u8; kv.value_len()];
        for a in 0..self.max_attempts {
            let attempt_seed = ctx.seed().derive_indexed(ATTEMPT_LABEL, u64::from(a));
            let seed_bytes = *attempt_seed.as_bytes();
            let fp_seed = *attempt_seed.derive(FINGERPRINT_LABEL).as_bytes();
            let peeled = ctx.phase("peel", || -> Result<Option<Vec<u16>>> {
                for (i, (key, row)) in keys.iter().zip(records.chunks_exact_mut(w)).enumerate() {
                    kv.value_into(i, &mut value)?;
                    let fp = keyword_pir_hash::fingerprint_with(&fp_seed, key, codec.fp_bits());
                    codec.encode(fp, &value, row)?;
                }
                Ok(try_peel(&geometry, &keys, &seed_bytes, &records, w, mask))
            })?;
            if let Some(cells) = peeled {
                let array = CellArray::new(codec.space(), codec.width(), cells)?;
                let expansion = f64::from(geometry.array_len()) / m_as_f64(m64);
                return Ok(Encoded {
                    db: RelaxedDb::single(array),
                    public: BffPublic {
                        codec: *codec,
                        arity: self.arity,
                        segment_len: geometry.segment_len(),
                        segment_count: geometry.segment_count(),
                        seed: seed_bytes,
                    },
                    private: (),
                    report: EncodeReport {
                        attempts: a + 1,
                        metrics: vec![
                            ("expansion", expansion),
                            ("segment_len", f64::from(geometry.segment_len())),
                            ("segments", f64::from(geometry.num_blocks())),
                        ],
                    },
                });
            }
        }
        Err(BffError::ConstructionFailed {
            attempts: self.max_attempts,
        }
        .into())
    }

    fn codec(&self, pp: &BffPublic) -> PayloadCodec {
        pp.codec
    }

    fn geometry(&self, pp: &BffPublic) -> Geometry {
        let cells = self.geometry_of(pp).map_or(0, |g| u64::from(g.array_len()));
        Geometry {
            part_lens: vec![cells],
            cell_width: pp.codec.width(),
        }
    }

    fn part_len(&self, pp: &BffPublic, part: u32) -> u64 {
        if part == 0 {
            self.geometry_of(pp).map_or(0, |g| u64::from(g.array_len()))
        } else {
            0
        }
    }

    /// The `arity` slots in window order (one per consecutive segment). A malformed `pp` yields
    /// positions the PIR rejects, never a panic.
    fn locate(&self, pp: &BffPublic, key: &[u8], out: &mut Vec<Probe>) {
        out.clear();
        match self.geometry_of(pp) {
            Some(g) => {
                let p = positions(&g, &pp.seed, key);
                out.extend(p.slots[..self.arity as usize].iter().map(|&s| Probe {
                    part: 0,
                    pos: u64::from(s),
                }));
            }
            None => out.extend((0..self.arity).map(|_| Probe {
                part: 0,
                pos: u64::MAX,
            })),
        }
    }

    fn decode(&self, pp: &BffPublic, key: &[u8], cells: &[&[u16]]) -> Option<Vec<u8>> {
        self.geometry_of(pp)?;
        if pp.codec.fingerprint_bits() != self.fingerprint_bits {
            return None;
        }
        if cells.len() != self.arity as usize {
            return None;
        }
        sum_decode(self, pp, key, cells)
    }

    fn bounds(&self, pp: &BffPublic) -> AdapterBounds {
        AdapterBounds {
            log2_delta: Log2Prob::ZERO,
            log2_xi: Log2Prob::new(-f64::from(pp.codec.fingerprint_bits()))
                .unwrap_or(Log2Prob::ZERO),
            basis: Basis::Derived,
        }
    }

    fn plan(&self, shape: StoreShape, codec: &PayloadCodec) -> AdapterPlan {
        // Exact from the geometry formulas; counts beyond u32 cannot be built, so the plan
        // reports an unbounded array rather than a wrong size.
        let (cells, window) = match BffGeometry::for_keys(self.arity, shape.m) {
            Ok(g) => (
                u64::from(g.array_len()),
                Some(Window {
                    segments: u64::from(g.num_blocks()),
                    tau: u64::from(g.segment_len()),
                    d: self.arity,
                }),
            ),
            Err(_) => (u64::MAX, None),
        };
        AdapterPlan {
            d: self.arity,
            parts: vec![cells],
            cell_width: codec.width(),
            expansion: if cells == u64::MAX {
                f64::INFINITY
            } else {
                cells_as_f64(cells) / m_as_f64(shape.m.max(1))
            },
            bounds: AdapterBounds {
                log2_delta: Log2Prob::ZERO,
                log2_xi: Log2Prob::new(-f64::from(self.fingerprint_bits)).unwrap_or(Log2Prob::ZERO),
                basis: Basis::Derived,
            },
            seed_bytes: 60,
            map_bytes: 0,
            aux_bytes: 0,
            basis: PlanBasis::Model,
            window,
        }
    }
}

/// The estimated peak of one build attempt in `u32` words, for the `Limits` check: the `m * w`
/// records and the `N * w` cells (`u16` each), then what `try_peel` adds: a `BffPositions` per key,
/// the `count` and `xor_key` tables (`N` words each), the `peel_order` pairs (two words per key) and
/// the queue (at most `N` entries).
fn peak_words(m: u64, array_len: u64, w: u64) -> u64 {
    let cells_u16 = m
        .saturating_mul(w)
        .saturating_add(array_len.saturating_mul(w));
    let positions_words = (std::mem::size_of::<BffPositions>() / 4) as u64;
    cells_u16
        .div_ceil(2)
        .saturating_add(m.saturating_mul(positions_words.saturating_add(2)))
        .saturating_add(array_len.saturating_mul(3))
}

/// `m` as `f64` for expansion ratios; sizes far below 2^53.
#[allow(clippy::cast_precision_loss)]
fn m_as_f64(m: u64) -> f64 {
    m as f64
}

/// A cell count as `f64`.
#[allow(clippy::cast_precision_loss)]
fn cells_as_f64(c: u64) -> f64 {
    c as f64
}

impl Windowed for Bff {
    fn window(&self, pp: &BffPublic) -> Window {
        match self.geometry_of(pp) {
            Some(g) => Window {
                segments: u64::from(g.num_blocks()),
                tau: u64::from(g.segment_len()),
                d: self.arity,
            },
            None => Window {
                segments: 0,
                tau: 0,
                d: self.arity,
            },
        }
    }
}

impl SumDecode for Bff {
    /// All coefficients are 1 (Def. 5).
    fn coefficients(&self, _pp: &BffPublic, _key: &[u8], out: &mut [u16]) {
        out.fill(1);
    }

    fn check(&self, pp: &BffPublic, key: &[u8], merged: &[u16]) -> Option<Vec<u8>> {
        if pp.arity != self.arity
            || pp.codec.fingerprint_bits() != self.fingerprint_bits
            || merged.len() != pp.codec.width() as usize
        {
            return None;
        }
        let want = pp.fingerprint(key);
        let got = pp.codec.fingerprint(merged);
        if ct_eq_u64_mask(got, want) != u64::MAX {
            return None;
        }
        let mut value = vec![0u8; pp.codec.value_bytes() as usize];
        pp.codec.value_into(merged, &mut value);
        Some(value)
    }
}

impl Mergeable for Bff {}

#[cfg(test)]
mod tests {
    use super::*;

    /// #57: the estimate covers every buffer of `encode` and `try_peel` (records, cells, positions,
    /// `count`, `xor_key`, `peel_order`, queue) at a narrow and a wide cell.
    #[test]
    fn peak_words_covers_every_buffer_of_an_attempt() {
        for (arity, m, w) in [(3u32, 10_000u64, 1u64), (4, 10_000, 235), (3, 77, 1)] {
            let n = u64::from(BffGeometry::for_keys(arity, m).unwrap().array_len());
            let u32_words = |bytes: u64| bytes.div_ceil(4);
            let buffers = u32_words(m * w * 2) // records
                + u32_words(n * w * 2) // cells
                + u32_words(m * std::mem::size_of::<BffPositions>() as u64)
                + u32_words(n * 4) // count
                + u32_words(n * 4) // xor_key
                + u32_words(m * 8) // peel_order
                + u32_words(n * 4); // queue, at most N entries
            let got = peak_words(m, n, w);
            assert!(
                got >= buffers,
                "arity {arity} m {m} w {w}: {got} < {buffers}"
            );
            // ... and is not a loose overestimate.
            assert!(got <= buffers + 16, "arity {arity} m {m} w {w}: {got}");
        }
    }

    /// #122: a ceiling of exactly `peak_words` builds; one word less is refused before any attempt runs.
    #[test]
    fn the_ceiling_is_exact_in_words() {
        use keyword_pir_core::{BuildCtx, Limits, PlainSpace, Seed, VecKv};
        let a = Bff::new(3, 32).unwrap();
        let c = PayloadCodec::new(32, 8, PlainSpace::pow2(9).unwrap()).unwrap();
        let pairs = (0..300u32)
            .map(|i| (i.to_le_bytes().to_vec(), vec![7u8; 8]))
            .collect();
        let kv = VecKv::new(8, pairs).unwrap();
        let n = u64::from(BffGeometry::for_keys(3, 300).unwrap().array_len());
        let need = peak_words(300, n, u64::from(c.width()));
        let build = |max: u64| {
            let mut ctx = BuildCtx::new(Seed::from_u64(1)).with_limits(Limits {
                max_buffer_words: max,
            });
            let r = a.encode(&kv, &c, &mut ctx).map(|_| ());
            (r, ctx.phases().len())
        };
        assert!(build(need).0.is_ok());
        let (err, phases) = build(need - 1);
        assert_eq!(
            err.err().map(|e| e.kind()),
            Some(keyword_pir_core::ErrorKind::TooLarge)
        );
        assert_eq!(phases, 0);
    }
}

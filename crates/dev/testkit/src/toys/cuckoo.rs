//! `ToyCuckoo`: a d-ary bucketed cuckoo table. `d` partitions, probe `j` is bucket `h_j(key)` of partition `j`;
//! each cell is a bucket of `slots` payloads. Decodes by a pick, so it is `Partite` and `PickDecode`.
use super::*;
use keyword_pir_core::rand_core::Rng;
use rand_chacha::ChaCha20Rng;

/// Seed labels of the toy (open registry, D12): fingerprint, attempt, kick stream.
const FP_LABEL: &str = "toy-cuckoo/fp";
const ATTEMPT_LABEL: &str = "toy-cuckoo/attempt";
const KICKS_LABEL: &str = "toy-cuckoo/kicks";

/// Deliberate bugs of [`ToyCuckoo`]. Not part of the stable API.
#[doc(hidden)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CuckooFlaw {
    /// Probe `j` lies in part `j + 1` (`partite` P1).
    BrokenProbePart,
    /// `geometry` reports a wrong size for part 0 (`partite` sizes).
    UnequalPartsLie,
    /// `part_len` (the O(1) override) disagrees with `geometry` (`partite` sizes).
    PartLenLies,
    /// `decode` returns the first slot without comparing the fingerprint (`pick_decode` K1).
    FpIgnoringPick,
    /// `candidate_slots` understates the number of candidates (`pick_decode` rate).
    CandidatesTooFew,
    /// Not a bug: fingerprints may be 0, as in HashBins and Mphf. `pick_decode` K1 leaves the keys with `fp(k)
    /// = 0` out of its zeroed-fingerprint half and must still pass.
    RawFingerprint,
}

/// Toy d-ary cuckoo adapter.
#[derive(Clone, Debug)]
pub struct ToyCuckoo {
    /// Partitions `d`.
    pub d: u32,
    /// Payload slots per bucket.
    pub slots: u32,
    /// Fingerprint bits.
    pub f: u32,
    /// Slots per key.
    pub slack: f64,
    flaw: Option<CuckooFlaw>,
}

impl Default for ToyCuckoo {
    fn default() -> Self {
        ToyCuckoo {
            d: 3,
            slots: 2,
            f: 32,
            slack: 2.5,
            flaw: None,
        }
    }
}

impl ToyCuckoo {
    /// A table with `d` partitions and `f` fingerprint bits.
    pub fn new(d: u32, f: u32) -> Self {
        ToyCuckoo {
            d,
            f,
            ..ToyCuckoo::default()
        }
    }

    /// The same adapter with one deliberate bug.
    #[doc(hidden)]
    #[must_use]
    pub fn with_flaw(mut self, flaw: CuckooFlaw) -> Self {
        self.flaw = Some(flaw);
        self
    }

    fn has(&self, f: CuckooFlaw) -> bool {
        self.flaw == Some(f)
    }

    fn buckets_for(&self, m: u64) -> u64 {
        let per = u64::from(self.d.max(1)) * u64::from(self.slots.max(1));
        // slack * m is small and positive.
        ((self.slack * m as f64).ceil() as u64).div_ceil(per).max(2)
    }
}

/// `pp_R` of [`ToyCuckoo`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CuckooPublic {
    /// The payload codec.
    pub codec: PayloadCodec,
    /// The attempt seed.
    pub seed: [u8; 32],
    /// Partitions.
    pub d: u32,
    /// Buckets per partition.
    pub buckets: u64,
    /// Slots per bucket.
    pub slots: u32,
}
wire_struct!(CuckooPublic {
    codec,
    seed,
    d,
    buckets,
    slots
});

impl CuckooPublic {
    fn bucket(&self, key: &[u8], j: u32) -> u64 {
        below(
            "toy-cuckoo/bucket",
            &self.seed,
            u64::from(j),
            key,
            self.buckets,
        )
    }

    fn fp(&self, key: &[u8], raw: bool) -> u64 {
        let s = *Seed::from_bytes(self.seed).derive(FP_LABEL).as_bytes();
        if raw {
            fp_of(&s, key, self.codec.fp_bits())
        } else {
            fp_nonzero(&s, key, self.codec.fp_bits())
        }
    }
}

impl Adapter for ToyCuckoo {
    type Public = CuckooPublic;
    type Private = ();

    fn name(&self) -> String {
        format!(
            "toy-cuckoo{{d={},slots={},f={}}}",
            self.d, self.slots, self.f
        )
    }

    fn probes(&self) -> usize {
        self.d as usize
    }

    fn fingerprint_bits(&self) -> u32 {
        self.f
    }

    fn cell_width(&self, codec: &PayloadCodec) -> u32 {
        self.slots * codec.width()
    }

    fn encode(
        &self,
        kv: &dyn KvSource,
        codec: &PayloadCodec,
        ctx: &mut BuildCtx,
    ) -> Result<Encoded<Self>> {
        let (keys, values) = read_store(kv, codec, false)?;
        if self.d < 2 || self.d > 64 || self.slots == 0 {
            return Err(Error::invalid(
                "ToyCuckoo needs 2 <= d <= 64 and slots >= 1",
            ));
        }
        let (d, b, w) = (u64::from(self.d), u64::from(self.slots), codec.width());
        let buckets = self.buckets_for(keys.len() as u64);
        ctx.limits().check_u16(
            "toy cuckoo cells",
            (d * buckets * b).saturating_mul(u64::from(w)),
        )?;
        let nslots = usize::try_from(d * buckets * b).map_err(|_| Error::invalid("size"))?;
        for attempt in 0..256u32 {
            let seed = ctx.seed().derive_indexed(ATTEMPT_LABEL, u64::from(attempt));
            let kicks = seed.derive(KICKS_LABEL);
            let pp = CuckooPublic {
                codec: *codec,
                seed: *seed.as_bytes(),
                d: self.d,
                buckets,
                slots: self.slots,
            };
            let table = ctx.phase("place", || {
                let mut rng: ChaCha20Rng = kicks.expand();
                let mut table: Vec<Option<usize>> = vec![None; nslots];
                for i in 0..keys.len() {
                    let mut cur = i;
                    let mut placed = false;
                    for _ in 0..500 {
                        let cand: Vec<usize> = (0..self.d)
                            .map(|j| {
                                ((u64::from(j) * buckets + pp.bucket(&keys[cur], j)) * b) as usize
                            })
                            .collect();
                        let free = cand
                            .iter()
                            .flat_map(|&base| base..base + b as usize)
                            .find(|&s| table[s].is_none());
                        if let Some(s) = free {
                            table[s] = Some(cur);
                            placed = true;
                            break;
                        }
                        let s = cand[rng.next_u64() as usize % cand.len()]
                            + rng.next_u64() as usize % b as usize;
                        cur = table[s].replace(cur).unwrap_or(cur);
                    }
                    if !placed {
                        return None;
                    }
                }
                Some(table)
            });
            let Some(table) = table else { continue };
            let wz = w as usize;
            let mut parts: Vec<CellArray> = (0..self.d)
                .map(|_| CellArray::zeros(codec.space(), self.slots * w, buckets))
                .collect::<Result<_>>()?;
            for (s, owner) in table.iter().enumerate() {
                if let Some(i) = *owner {
                    let (j, rest) = (
                        s / (buckets as usize * b as usize),
                        s % (buckets as usize * b as usize),
                    );
                    let (bucket, slot) = (rest / b as usize, rest % b as usize);
                    let cell = parts[j]
                        .cell_mut(bucket as u64)
                        .ok_or(Error::invariant("toy cuckoo bucket"))?;
                    codec.encode(
                        pp.fp(&keys[i], self.has(CuckooFlaw::RawFingerprint)),
                        &values[i],
                        &mut cell[slot * wz..(slot + 1) * wz],
                    )?;
                }
            }
            return Ok(Encoded {
                db: RelaxedDb::new(parts)?,
                public: pp,
                private: (),
                report: EncodeReport {
                    attempts: attempt + 1,
                    metrics: Vec::new(),
                },
            });
        }
        Err(Error::Build {
            what: "toy cuckoo insertion",
            attempts: 256,
        })
    }

    fn codec(&self, pp: &CuckooPublic) -> PayloadCodec {
        pp.codec
    }

    fn part_len(&self, pp: &CuckooPublic, part: u32) -> u64 {
        let len = self
            .geometry(pp)
            .part_lens
            .get(part as usize)
            .copied()
            .unwrap_or(0);
        len + u64::from(self.has(CuckooFlaw::PartLenLies) && part == 0)
    }

    fn geometry(&self, pp: &CuckooPublic) -> Geometry {
        let mut part_lens = vec![pp.buckets; pp.d.min(64) as usize];
        if self.has(CuckooFlaw::UnequalPartsLie) {
            if let Some(l) = part_lens.first_mut() {
                *l += 1;
            }
        }
        Geometry {
            part_lens,
            cell_width: pp.slots.saturating_mul(pp.codec.width()),
        }
    }

    fn locate(&self, pp: &CuckooPublic, key: &[u8], out: &mut Vec<Probe>) {
        out.clear();
        for j in 0..self.d {
            let ok = pp.d == self.d && pp.slots == self.slots;
            let part = if self.has(CuckooFlaw::BrokenProbePart) {
                j + 1
            } else {
                j
            };
            out.push(if ok {
                Probe {
                    part,
                    pos: pp.bucket(key, j),
                }
            } else {
                Probe {
                    part: u32::MAX,
                    pos: u64::MAX,
                }
            });
        }
    }

    fn decode(&self, pp: &CuckooPublic, key: &[u8], cells: &[&[u16]]) -> Option<Vec<u8>> {
        if pp.d != self.d || pp.slots != self.slots || cells.len() != self.d as usize {
            return None;
        }
        let w = pp.codec.width() as usize;
        let fp = pp.fp(key, self.has(CuckooFlaw::RawFingerprint));
        let mut slots = cells
            .iter()
            .flat_map(|c| c.chunks(w))
            .filter(|s| s.len() == w);
        if self.has(CuckooFlaw::FpIgnoringPick) {
            return slots.next().map(|s| value_of(&pp.codec, s));
        }
        slots
            .find(|s| pp.codec.fingerprint(s) == fp)
            .map(|s| value_of(&pp.codec, s))
    }

    fn bounds(&self, pp: &CuckooPublic) -> AdapterBounds {
        let cand = f64::from(pp.d) * f64::from(pp.slots);
        AdapterBounds {
            log2_delta: Log2Prob::ZERO,
            log2_xi: log2_prob(cand.log2() - f64::from(pp.codec.fingerprint_bits())),
            basis: Basis::Derived,
        }
    }

    fn plan(&self, shape: StoreShape, codec: &PayloadCodec) -> AdapterPlan {
        let buckets = self.buckets_for(shape.m);
        let cells = u64::from(self.d) * buckets;
        AdapterPlan {
            d: self.d,
            parts: vec![buckets; self.d as usize],
            cell_width: self.slots * codec.width(),
            expansion: (cells * u64::from(self.slots)) as f64 / shape.m.max(1) as f64,
            bounds: AdapterBounds {
                log2_delta: Log2Prob::ZERO,
                log2_xi: log2_prob(
                    (f64::from(self.d) * f64::from(self.slots)).log2() - f64::from(self.f),
                ),
                basis: Basis::Derived,
            },
            // 16 codec + 32 seed + 4 d + 8 buckets + 4 slots
            seed_bytes: 64,
            map_bytes: 0,
            aux_bytes: 0,
            basis: PlanBasis::Model,
            window: None,
        }
    }
}

impl Partite for ToyCuckoo {}

impl PickDecode for ToyCuckoo {
    fn candidate_slots(&self, pp: &CuckooPublic) -> usize {
        let n = (pp.d as usize) * (pp.slots as usize);
        if self.has(CuckooFlaw::CandidatesTooFew) {
            n / 4
        } else {
            n
        }
    }
}

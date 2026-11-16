//! `ToyRibbon`: one Ribbon lane as an adapter. One array of `rho` one-cell segments (`tau = 1`), a window of
//! `beta = 32` cells (a band of 8 bits holds only a few hundred keys in one array: every insertion has a
//! constant chance of being dependent, so a single attempt almost never places thousands of keys), and **non-uniform coefficients** (the band bits), so it is `SumDecode` but not
//! `Mergeable`. It is a permanent subject (D43a): an all-ones adapter hides a missing coefficient permutation
//! in `Interleave`, and `HomomorphicReduction` must reject this type at compile time (D26).
use super::*;
use keyword_pir_core::lane::{Insertion, LaneStructure};

/// Seed labels of the toy (open registry, D12): fingerprint, attempt, free rows.
const FP_LABEL: &str = "toy-ribbon/fp";
const ATTEMPT_LABEL: &str = "toy-ribbon/attempt";
const FREE_LABEL: &str = "toy-ribbon/free";

/// Band width of [`ToyRibbon`]: the number of probes of a key.
const BETA: u32 = 32;

fn structure() -> ToyRibbonLane {
    ToyRibbonLane::new().with_beta(BETA)
}

/// Deliberate bugs of [`ToyRibbon`]. Not part of the stable API.
#[doc(hidden)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RibbonFlaw {
    /// `decode` depends on a cell whose coefficient is 0 (`windowed` W2).
    ReadsZeroCoefCell,
}

/// The toy Ribbon adapter.
#[derive(Clone, Debug)]
pub struct ToyRibbon {
    /// Fingerprint bits `f`.
    pub f: u32,
    /// Rows per key.
    pub slack: f64,
    flaw: Option<RibbonFlaw>,
}

impl Default for ToyRibbon {
    fn default() -> Self {
        ToyRibbon {
            f: 32,
            slack: 1.7,
            flaw: None,
        }
    }
}

impl ToyRibbon {
    /// A toy Ribbon with `f` fingerprint bits.
    pub fn new(f: u32) -> Self {
        ToyRibbon {
            f,
            ..ToyRibbon::default()
        }
    }

    /// The same adapter with one deliberate bug.
    #[doc(hidden)]
    #[must_use]
    pub fn with_flaw(mut self, flaw: RibbonFlaw) -> Self {
        self.flaw = Some(flaw);
        self
    }

    fn rho_for(&self, m: u64) -> u64 {
        // slack * m is small and positive.
        ((self.slack * m as f64).ceil() as u64).max(u64::from(BETA)) + 16
    }
}

/// `pp_R` of [`ToyRibbon`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RibbonPublic {
    /// The payload codec.
    pub codec: PayloadCodec,
    /// The attempt seed (band hash).
    pub seed: [u8; 32],
    /// Rows `rho`.
    pub rho: u64,
}
wire_struct!(RibbonPublic { codec, seed, rho });

impl RibbonPublic {
    fn lane_pp(&self) -> RibPublic {
        RibPublic {
            seed: self.seed,
            beta: BETA,
        }
    }

    fn band(&self, key: &[u8]) -> RBand {
        let rho = u32::try_from(self.rho).unwrap_or(u32::MAX);
        structure().item(&self.lane_pp(), rho, key)
    }

    fn fp(&self, key: &[u8]) -> u64 {
        let s = *Seed::from_bytes(self.seed).derive(FP_LABEL).as_bytes();
        fp_of(&s, key, self.codec.fp_bits())
    }
}

impl Adapter for ToyRibbon {
    type Public = RibbonPublic;
    type Private = ();

    fn name(&self) -> String {
        format!("toy-ribbon{{f={}}}", self.f)
    }

    fn probes(&self) -> usize {
        BETA as usize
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
        let (keys, values) = read_store(kv, codec, false)?;
        let rho = self.rho_for(keys.len() as u64);
        let rho32 = u32::try_from(rho).map_err(|_| Error::invalid("too many rows"))?;
        ctx.limits().check_u16(
            "toy ribbon cells",
            rho.saturating_mul(u64::from(codec.width())),
        )?;
        let structure = structure();
        for attempt in 0..256u32 {
            let seed = ctx.seed().derive_indexed(ATTEMPT_LABEL, u64::from(attempt));
            let free = ctx.seed().derive_indexed(FREE_LABEL, u64::from(attempt));
            let pp = RibbonPublic {
                codec: *codec,
                seed: *seed.as_bytes(),
                rho,
            };
            let items: Vec<RBand> = keys.iter().map(|k| pp.band(k)).collect();
            let placed = ctx.phase("place", || -> Result<bool> {
                let mut lane = structure.new_lane(rho32)?;
                for (i, it) in items.iter().enumerate() {
                    let id = u32::try_from(i).unwrap_or(u32::MAX);
                    if let Insertion::Rejected { .. } = structure.try_insert(&mut lane, it, id) {
                        return Ok(false);
                    }
                }
                Ok(true)
            })?;
            if !placed {
                continue;
            }
            let fps: Vec<u64> = keys.iter().map(|k| pp.fp(k)).collect();
            let recs = VecRecords {
                space: codec.space(),
                w: codec.width(),
                data: pack(codec, &fps, &values)?,
            };
            let x = ctx.phase("solve", || {
                structure.solve(&pp.lane_pp(), rho32, &items, &recs, &free)
            })?;
            return Ok(Encoded {
                db: RelaxedDb::single(CellArray::new(codec.space(), codec.width(), x)?),
                public: pp,
                private: (),
                report: EncodeReport {
                    attempts: attempt + 1,
                    metrics: Vec::new(),
                },
            });
        }
        Err(Error::Build {
            what: "toy ribbon placement",
            attempts: 256,
        })
    }

    fn codec(&self, pp: &RibbonPublic) -> PayloadCodec {
        pp.codec
    }

    fn geometry(&self, pp: &RibbonPublic) -> Geometry {
        Geometry {
            part_lens: vec![pp.rho],
            cell_width: pp.codec.width(),
        }
    }

    fn locate(&self, pp: &RibbonPublic, key: &[u8], out: &mut Vec<Probe>) {
        let b = pp.band(key);
        out.clear();
        out.extend((0..u64::from(BETA)).map(|j| Probe {
            part: 0,
            pos: u64::from(b.start) + j,
        }));
    }

    fn decode(&self, pp: &RibbonPublic, key: &[u8], cells: &[&[u16]]) -> Option<Vec<u8>> {
        // A configuration other than the one `Public` records is no match (ADP-A9).
        if pp.codec.fingerprint_bits() != self.f {
            return None;
        }
        if self.flaw == Some(RibbonFlaw::ReadsZeroCoefCell) {
            let b = pp.band(key);
            let zero_slot_is_one = cells
                .iter()
                .enumerate()
                .any(|(j, c)| (b.bits >> j) & 1 == 0 && c.first() == Some(&1));
            if zero_slot_is_one {
                return None;
            }
        }
        sum_decode(self, pp, key, cells)
    }

    fn bounds(&self, pp: &RibbonPublic) -> AdapterBounds {
        AdapterBounds {
            log2_delta: Log2Prob::ZERO,
            log2_xi: log2_prob(-f64::from(pp.codec.fingerprint_bits())),
            basis: Basis::Derived,
        }
    }

    fn plan(&self, shape: StoreShape, codec: &PayloadCodec) -> AdapterPlan {
        let rho = self.rho_for(shape.m);
        AdapterPlan {
            d: BETA,
            parts: vec![rho],
            cell_width: codec.width(),
            expansion: rho as f64 / shape.m.max(1) as f64,
            bounds: AdapterBounds {
                log2_delta: Log2Prob::ZERO,
                log2_xi: log2_prob(-f64::from(self.f)),
                basis: Basis::Derived,
            },
            // 16 codec + 32 seed + 8 rho
            seed_bytes: 56,
            map_bytes: 0,
            aux_bytes: 0,
            basis: PlanBasis::Model,
            window: Some(Window {
                segments: rho,
                tau: 1,
                d: BETA,
            }),
        }
    }
}

impl Windowed for ToyRibbon {
    fn window(&self, pp: &RibbonPublic) -> Window {
        Window {
            segments: pp.rho,
            tau: 1,
            d: BETA,
        }
    }
}

impl UnitWindowed for ToyRibbon {}

impl SumDecode for ToyRibbon {
    fn coefficients(&self, pp: &RibbonPublic, key: &[u8], out: &mut [u16]) {
        let b = pp.band(key);
        for (j, c) in out.iter_mut().enumerate() {
            *c = u16::from(j < BETA as usize && (b.bits >> j) & 1 == 1);
        }
    }

    fn check(&self, pp: &RibbonPublic, key: &[u8], merged: &[u16]) -> Option<Vec<u8>> {
        // `check` is also the decoder of `OneLane`, which never calls `decode` (ADP-A9, as in `ToyBff`).
        if pp.codec.fingerprint_bits() != self.f {
            return None;
        }
        (pp.codec.fingerprint(merged) == pp.fp(key)).then(|| value_of(&pp.codec, merged))
    }
}

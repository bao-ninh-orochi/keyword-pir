//! `ToyUnitPick`: the PLA stand-in (D84 (8)). One array of `N = m` cells sorted by a key hash; the public
//! parameters hold the smallest hash of every block of `2 eps` ranks (a piecewise estimate), so a key's rank lies
//! in a window of `d = 2 eps + 3` cells around the estimate. `tau = 1`, `UnitWindowed`, decodes by picking the
//! cell whose fingerprint matches. It makes `WholeRows` testable with pick decoding before PLA exists.
use super::*;

/// Seed labels of the toy (open registry, D12): fingerprint and attempt.
const FP_LABEL: &str = "toy-unitpick/fp";
const ATTEMPT_LABEL: &str = "toy-unitpick/attempt";

/// Toy piecewise-linear-approximation adapter.
#[derive(Clone, Debug)]
pub struct ToyUnitPick {
    /// The error bound `eps` (window `2 eps + 3`, blocks of `2 eps` ranks).
    pub eps: u32,
    /// Fingerprint bits.
    pub f: u32,
}

impl Default for ToyUnitPick {
    fn default() -> Self {
        ToyUnitPick { eps: 4, f: 32 }
    }
}

impl ToyUnitPick {
    /// A toy PLA with error bound `eps` and `f` fingerprint bits.
    pub fn new(eps: u32, f: u32) -> Self {
        ToyUnitPick { eps, f }
    }

    fn window_len(&self) -> u32 {
        self.eps.saturating_mul(2).saturating_add(3)
    }

    fn block(&self) -> u64 {
        2 * u64::from(self.eps)
    }
}

/// `pp_R` of [`ToyUnitPick`]: the block table is the client map.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnitPickPublic {
    /// The payload codec.
    pub codec: PayloadCodec,
    /// The attempt seed.
    pub seed: [u8; 32],
    /// Cells `N = m`.
    pub n: u64,
    /// The error bound.
    pub eps: u32,
    /// Smallest key hash of every block of `2 eps` ranks.
    pub knots: Vec<u64>,
}
wire_struct!(UnitPickPublic {
    codec,
    seed,
    n,
    eps,
    knots
});

impl UnitPickPublic {
    fn hash(&self, key: &[u8]) -> u64 {
        h64("toy-unitpick/pos", &self.seed, 0, key)
    }

    fn fp(&self, key: &[u8]) -> u64 {
        let s = *Seed::from_bytes(self.seed).derive(FP_LABEL).as_bytes();
        fp_nonzero(&s, key, self.codec.fp_bits())
    }

    /// First cell of the window of `key`.
    fn start(&self, key: &[u8], d: u64) -> u64 {
        let h = self.hash(key);
        let block = self.knots.partition_point(|&k| k <= h).saturating_sub(1);
        let est = (block as u64)
            .saturating_mul(2 * u64::from(self.eps))
            .saturating_add(u64::from(self.eps));
        let lo = est.saturating_sub(u64::from(self.eps) + 1);
        lo.min(self.n.saturating_sub(d))
    }
}

impl Adapter for ToyUnitPick {
    type Public = UnitPickPublic;
    type Private = ();

    fn name(&self) -> String {
        format!("toy-unitpick{{eps={},f={}}}", self.eps, self.f)
    }

    fn probes(&self) -> usize {
        self.window_len() as usize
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
        if self.eps == 0 {
            return Err(Error::invalid("ToyUnitPick needs eps >= 1"));
        }
        let m = keys.len() as u64;
        if m < u64::from(self.window_len()) {
            return Err(Error::invalid("ToyUnitPick needs at least 2 eps + 3 keys"));
        }
        ctx.limits().check_u16(
            "toy unitpick cells",
            m.saturating_mul(u64::from(codec.width())),
        )?;
        for attempt in 0..256u32 {
            let seed = ctx.seed().derive_indexed(ATTEMPT_LABEL, u64::from(attempt));
            let mut pp = UnitPickPublic {
                codec: *codec,
                seed: *seed.as_bytes(),
                n: m,
                eps: self.eps,
                knots: Vec::new(),
            };
            let mut order: Vec<usize> = (0..keys.len()).collect();
            let hashes: Vec<u64> = keys.iter().map(|k| pp.hash(k)).collect();
            ctx.phase("place", || order.sort_by_key(|&i| hashes[i]));
            if order.windows(2).any(|p| hashes[p[0]] == hashes[p[1]]) {
                continue;
            }
            pp.knots = order
                .iter()
                .step_by(self.block() as usize)
                .map(|&i| hashes[i])
                .collect();
            let fps: Vec<u64> = order.iter().map(|&i| pp.fp(&keys[i])).collect();
            let vals: Vec<Vec<u8>> = order.iter().map(|&i| values[i].clone()).collect();
            let data = pack(codec, &fps, &vals)?;
            return Ok(Encoded {
                db: RelaxedDb::single(CellArray::new(codec.space(), codec.width(), data)?),
                public: pp,
                private: (),
                report: EncodeReport {
                    attempts: attempt + 1,
                    metrics: Vec::new(),
                },
            });
        }
        Err(Error::Build {
            what: "toy unitpick hashing",
            attempts: 256,
        })
    }

    fn codec(&self, pp: &UnitPickPublic) -> PayloadCodec {
        pp.codec
    }

    fn geometry(&self, pp: &UnitPickPublic) -> Geometry {
        Geometry {
            part_lens: vec![pp.n],
            cell_width: pp.codec.width(),
        }
    }

    fn locate(&self, pp: &UnitPickPublic, key: &[u8], out: &mut Vec<Probe>) {
        out.clear();
        let d = u64::from(self.window_len());
        let ok = pp.eps == self.eps;
        let s = pp.start(key, d);
        for j in 0..d {
            out.push(if ok {
                Probe {
                    part: 0,
                    pos: s + j,
                }
            } else {
                Probe {
                    part: u32::MAX,
                    pos: u64::MAX,
                }
            });
        }
    }

    fn decode(&self, pp: &UnitPickPublic, key: &[u8], cells: &[&[u16]]) -> Option<Vec<u8>> {
        if pp.eps != self.eps || cells.len() != self.probes() {
            return None;
        }
        let fp = pp.fp(key);
        cells
            .iter()
            .find(|c| pp.codec.fingerprint(c) == fp)
            .map(|c| value_of(&pp.codec, c))
    }

    fn bounds(&self, pp: &UnitPickPublic) -> AdapterBounds {
        AdapterBounds {
            log2_delta: Log2Prob::ZERO,
            log2_xi: log2_prob(
                f64::from(self.window_len()).log2() - f64::from(pp.codec.fingerprint_bits()),
            ),
            basis: Basis::Derived,
        }
    }

    fn plan(&self, shape: StoreShape, codec: &PayloadCodec) -> AdapterPlan {
        let blocks = shape.m.div_ceil(self.block().max(1));
        AdapterPlan {
            d: self.window_len(),
            parts: vec![shape.m],
            cell_width: codec.width(),
            expansion: 1.0,
            bounds: AdapterBounds {
                log2_delta: Log2Prob::ZERO,
                log2_xi: log2_prob(f64::from(self.window_len()).log2() - f64::from(self.f)),
                basis: Basis::Derived,
            },
            // 16 codec + 32 seed + 8 n + 4 eps
            seed_bytes: 60,
            map_bytes: 8 * blocks,
            aux_bytes: 0,
            basis: PlanBasis::Model,
            window: Some(Window {
                segments: shape.m,
                tau: 1,
                d: self.window_len(),
            }),
        }
    }
}

impl Windowed for ToyUnitPick {
    fn window(&self, pp: &UnitPickPublic) -> Window {
        Window {
            segments: pp.n,
            tau: 1,
            d: pp.eps.saturating_mul(2).saturating_add(3),
        }
    }
}

impl UnitWindowed for ToyUnitPick {}

impl PickDecode for ToyUnitPick {
    fn candidate_slots(&self, pp: &UnitPickPublic) -> usize {
        pp.eps.saturating_mul(2).saturating_add(3) as usize
    }
}

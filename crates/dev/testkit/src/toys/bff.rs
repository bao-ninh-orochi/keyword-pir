//! `ToyBff`: a d-wise fuse-style filter built by peeling. Windowed (`S` segments of `tau` cells, probe `j` in
//! segment `s + j`), decodes by a sum with all coefficients 1, so it is `Mergeable`.
use super::*;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

/// Seed labels of the toy (open registry, D12): fingerprint and attempt; `HIDDEN_LABEL` is the seed the
/// `HiddenState` flaw wrongly reads instead of the one in `pp`.
const FP_LABEL: &str = "toy-bff/fp";
const ATTEMPT_LABEL: &str = "toy-bff/attempt";
const HIDDEN_LABEL: &str = "hidden";

/// Deliberate bugs of [`ToyBff`] for the negative controls. Not part of the stable API.
#[doc(hidden)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BffFlaw {
    /// `decode` returns `None` for a fifth of the keys (`present_decode`).
    DropsKey,
    /// The fingerprint comparison uses `f - 1` bits (`absent_fp_rate`).
    SloppyFp,
    /// `Public` holds the master seed (`public_only`).
    LeakMasterSeed,
    /// `locate` reads state outside `pp` (`public_only`).
    HiddenState,
    /// `locate` differs between two calls (`deterministic`).
    Nondeterministic,
    /// `encode` records a phase name that is not declared (`deterministic`).
    UndeclaredPhase,
    /// `locate` lists one probe too few (`locate_total`).
    ShortLocate,
    /// `plan` reports a wrong part size (`plan_matches_build`).
    BadPlan,
    /// `encode` panics on a duplicate key (`edge_stores`).
    PanicOnDup,
    /// `decode` panics on an empty cell (`no_panic_lite`).
    PanickyDecode,
    /// `decode` does not compare the arity stored in `Public` (`config_mismatch`).
    IgnoreArity,
    /// The window segments are not consecutive (`windowed`).
    NonConsecutiveWindow,
    /// One coefficient is 2 although the adapter claims `Mergeable` (`mergeable`).
    LyingMergeable,
    /// `decode` is not `check` of the sum: it reads the first cell only (`sum_decode`).
    DecodeNotSum,
    /// `merge` is overridden and is not the coordinatewise sum (it adds one to the first element), while `decode`
    /// stays `check` of the sum, so only the comparison of `merge` with the sum sees it (`mergeable`, M1; D16).
    NonSumMerge,
    /// `bounds` reports a `xi_R` eight times too large: safe for the one-sided law, caught only by the exact
    /// law of `exact_xi` (`absent_fp_rate`). A factor of two stays inside the law's `[xi/4, xi]` window.
    PessimisticXi,
    /// `decode` panics on cells one element short, though not on empty ones (`no_panic_lite`, ragged half).
    PanicOnShortCells,
    /// `decode` panics on cells one element too long (`no_panic_lite`, ragged half).
    PanicOnLongCells,
    /// `check` accepts every merged cell, whatever its fingerprint, while `decode` stays `check` of the sum
    /// (`sum_decode` garbage-rate half).
    AcceptsGarbage,
    /// `geometry` panics when `Public` says fewer segments than probes (`no_panic_lite` corrupt-Public half).
    PanicOnBadPublic,
    /// `encode` of the empty store panics (`edge_stores`).
    PanicOnEmptyStore,
    /// `encode` panics on a key longer than 1 KiB (`edge_stores`).
    PanicOnLongKey,
    /// `encode` cuts or pads a value of the wrong length instead of rejecting it (`edge_stores`).
    AcceptsWrongValueLen,
    /// `encode` fails for stores of a multiple of 13 pairs (`edge_stores`, `encode_robust`).
    FailsRobust,
    /// The attempt seeds depend on `threads` (`deterministic`, thread half).
    ThreadDependent,
    /// The attempt seeds ignore the build seed (`deterministic`, other-seed half).
    SeedIgnored,
}

/// Toy binary-fuse-like adapter.
#[derive(Clone, Debug)]
pub struct ToyBff {
    /// Arity `d`.
    pub arity: u32,
    /// Fingerprint bits `f`.
    pub f: u32,
    /// Cells per segment `tau`.
    pub tau: u32,
    /// Cells per key (the expansion before the window padding).
    pub slack: f64,
    flaw: Option<BffFlaw>,
    hidden: Arc<AtomicU64>,
}

impl Default for ToyBff {
    fn default() -> Self {
        ToyBff {
            arity: 3,
            f: 32,
            tau: 8,
            slack: 1.7,
            flaw: None,
            hidden: Arc::new(AtomicU64::new(0)),
        }
    }
}

impl ToyBff {
    /// A filter of the given arity and fingerprint bits; `tau = 8`, `slack = 1.7`.
    pub fn new(arity: u32, f: u32) -> Self {
        ToyBff {
            arity,
            f,
            ..ToyBff::default()
        }
    }

    /// The same filter with one deliberate bug.
    #[doc(hidden)]
    #[must_use]
    pub fn with_flaw(mut self, flaw: BffFlaw) -> Self {
        self.flaw = Some(flaw);
        self
    }

    fn has(&self, f: BffFlaw) -> bool {
        self.flaw == Some(f)
    }

    /// Cells per segment for a store of `m` keys: `tau` up to 512 keys, then a power of two near `m / 8`.
    ///
    /// A key's `d` positions lie in `d` consecutive segments of `tau` cells, so the graph is local and a
    /// window of `d * tau` cells fails to peel with a constant chance. With `tau` fixed, the chance that all
    /// `1.7 m / tau` windows peel in one attempt falls with `m` (simulated: 0.5 at 100 keys, 0.1 at 300, 0 at
    /// 1000), so 256 attempts cannot place a Small store. Growing `tau` with `m`, as the real fuse filter does,
    /// keeps the number of windows near 14 and the per-attempt success near 0.8 (simulated at 1000 to 5000).
    fn tau_for(&self, m: u64) -> u32 {
        if m <= 512 {
            return self.tau;
        }
        let want = (m / 8).next_power_of_two();
        u32::try_from(want).unwrap_or(u32::MAX).max(self.tau)
    }

    fn segments_for(&self, m: u64) -> u64 {
        let per = f64::from(self.tau_for(m).max(1));
        // slack * m / tau is small and positive; the ceil is the intended rounding.
        let base = (self.slack * m as f64 / per).ceil() as u64;
        base.saturating_add(u64::from(self.arity).saturating_sub(1))
    }
}

/// `pp_R` of [`ToyBff`]: everything decoding depends on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BffPublic {
    /// The payload codec (16 bytes).
    pub codec: PayloadCodec,
    /// The attempt seed that peeled.
    pub seed: [u8; 32],
    /// Segments `S`.
    pub segments: u64,
    /// Cells per segment.
    pub tau: u32,
    /// Arity.
    pub d: u32,
    /// Empty, unless the `LeakMasterSeed` bug stores the build seed here.
    pub leak: Vec<u8>,
}
wire_struct!(BffPublic {
    codec,
    seed,
    segments,
    tau,
    d,
    leak
});

impl BffPublic {
    fn fp_seed(&self) -> [u8; 32] {
        *Seed::from_bytes(self.seed).derive(FP_LABEL).as_bytes()
    }

    fn fp(&self, key: &[u8], sloppy: bool) -> u64 {
        let f = self.codec.fingerprint_bits();
        let v = fp_of(&self.fp_seed(), key, self.codec.fp_bits());
        if sloppy && f > 1 {
            v & ((1u64 << (f - 1)) - 1)
        } else {
            v
        }
    }

    /// The `d` positions of `key`, one per consecutive segment; empty if `pp` is malformed.
    fn positions(&self, key: &[u8]) -> Vec<u64> {
        let (d, tau) = (u64::from(self.d), u64::from(self.tau));
        if d == 0 || tau == 0 || self.segments < d || d > 64 {
            return Vec::new();
        }
        let start = below("toy-bff/start", &self.seed, 0, key, self.segments - d + 1);
        (0..d)
            .map(|j| {
                (start + j).saturating_mul(tau).saturating_add(below(
                    "toy-bff/off",
                    &self.seed,
                    j + 1,
                    key,
                    tau,
                ))
            })
            .collect()
    }
}

/// Peeling order `(key, cell)` or `None` if the hypergraph has a 2-core.
fn peel(pos: &[Vec<u64>], n: usize) -> Option<Vec<(usize, usize)>> {
    let (mut count, mut xid) = (vec![0u32; n], vec![0u64; n]);
    for (i, ps) in pos.iter().enumerate() {
        for &p in ps {
            let p = usize::try_from(p).ok().filter(|&p| p < n)?;
            count[p] += 1;
            xid[p] ^= i as u64;
        }
    }
    let mut queue: Vec<usize> = (0..n).filter(|&c| count[c] == 1).collect();
    let mut order = Vec::with_capacity(pos.len());
    while let Some(c) = queue.pop() {
        if count[c] != 1 {
            continue;
        }
        let k = usize::try_from(xid[c]).ok()?;
        order.push((k, c));
        for &p in &pos[k] {
            let p = usize::try_from(p).ok()?;
            count[p] -= 1;
            xid[p] ^= k as u64;
            if count[p] == 1 {
                queue.push(p);
            }
        }
    }
    (order.len() == pos.len()).then_some(order)
}

impl Adapter for ToyBff {
    type Public = BffPublic;
    type Private = ();

    fn name(&self) -> String {
        format!("toy-bff{{arity={},f={}}}", self.arity, self.f)
    }

    fn probes(&self) -> usize {
        self.arity as usize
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
        if self.has(BffFlaw::PanicOnEmptyStore) && kv.is_empty() {
            panic!("toy adapter flaw: empty store");
        }
        let (keys, values) = read_store_lenient(
            kv,
            codec,
            self.has(BffFlaw::PanicOnDup),
            self.has(BffFlaw::AcceptsWrongValueLen),
        )?;
        if self.has(BffFlaw::PanicOnLongKey) && keys.iter().any(|k| k.len() > 1024) {
            panic!("toy adapter flaw: long key");
        }
        if self.has(BffFlaw::FailsRobust) && keys.len() % 13 == 0 {
            return Err(Error::Build {
                what: "toy bff flaw",
                attempts: 1,
            });
        }
        if self.arity < 2 || self.arity > 64 || self.tau == 0 {
            return Err(Error::invalid("ToyBff needs 2 <= arity <= 64 and tau >= 1"));
        }
        let m = keys.len() as u64;
        let segments = self.segments_for(m);
        let tau = self.tau_for(m);
        let cells = segments * u64::from(tau);
        let w = codec.width();
        ctx.limits()
            .check_u16("toy bff cells", cells.saturating_mul(u64::from(w)))?;
        let n = usize::try_from(cells).map_err(|_| Error::invalid("too many cells"))?;
        let mask = u32::from(codec.space().mask());
        if self.has(BffFlaw::UndeclaredPhase) {
            ctx.phase("bogus", || ());
        }
        for attempt in 0..256u32 {
            let base = if self.has(BffFlaw::SeedIgnored) {
                Seed::from_u64(0)
            } else {
                ctx.seed().clone()
            };
            let tag = u64::from(attempt)
                + if self.has(BffFlaw::ThreadDependent) {
                    1000 * (ctx.threads() as u64 - 1)
                } else {
                    0
                };
            let seed = base.derive_indexed(ATTEMPT_LABEL, tag);
            let pp = BffPublic {
                codec: *codec,
                seed: *seed.as_bytes(),
                segments,
                tau,
                d: self.arity,
                leak: if self.has(BffFlaw::LeakMasterSeed) {
                    ctx.seed().as_bytes().to_vec()
                } else {
                    Vec::new()
                },
            };
            let pos: Vec<Vec<u64>> = keys.iter().map(|k| pp.positions(k)).collect();
            let Some(order) = ctx.phase("peel", || peel(&pos, n)) else {
                continue;
            };
            let fps: Vec<u64> = keys.iter().map(|k| pp.fp(k, false)).collect();
            let payloads = pack(codec, &fps, &values)?;
            let wz = w as usize;
            let mut arr = vec![0u16; n * wz];
            for &(k, c) in order.iter().rev() {
                let mut cell: Vec<u32> = payloads[k * wz..(k + 1) * wz]
                    .iter()
                    .map(|&x| u32::from(x))
                    .collect();
                for &p in pos[k].iter().filter(|&&p| p as usize != c) {
                    let p = p as usize;
                    for (a, &b) in cell.iter_mut().zip(&arr[p * wz..(p + 1) * wz]) {
                        *a = a.wrapping_sub(u32::from(b));
                    }
                }
                for (o, v) in arr[c * wz..(c + 1) * wz].iter_mut().zip(cell) {
                    *o = u16::try_from(v & mask).unwrap_or(0);
                }
            }
            if self.has(BffFlaw::HiddenState) {
                self.hidden.store(u64::from(attempt) + 1, Ordering::Relaxed);
            }
            return Ok(Encoded {
                db: RelaxedDb::single(CellArray::new(codec.space(), w, arr)?),
                public: pp,
                private: (),
                report: EncodeReport {
                    attempts: attempt + 1,
                    metrics: Vec::new(),
                },
            });
        }
        Err(Error::Build {
            what: "toy bff peeling",
            attempts: 256,
        })
    }

    fn codec(&self, pp: &BffPublic) -> PayloadCodec {
        pp.codec
    }

    fn geometry(&self, pp: &BffPublic) -> Geometry {
        if self.has(BffFlaw::PanicOnBadPublic) && pp.segments < u64::from(pp.d) {
            panic!("toy adapter flaw: corrupt Public");
        }
        Geometry {
            part_lens: vec![pp.segments.saturating_mul(u64::from(pp.tau))],
            cell_width: pp.codec.width(),
        }
    }

    fn locate(&self, pp: &BffPublic, key: &[u8], out: &mut Vec<Probe>) {
        out.clear();
        let want = self.probes() - usize::from(self.has(BffFlaw::ShortLocate));
        let mut pos = if pp.d == self.arity || self.has(BffFlaw::IgnoreArity) {
            pp.positions(key)
        } else {
            Vec::new()
        };
        if self.has(BffFlaw::Nondeterministic) {
            let t = self.hidden.fetch_add(1, Ordering::Relaxed) & 1;
            if let Some(p) = pos.first_mut() {
                *p += t;
            }
        }
        if self.has(BffFlaw::HiddenState) {
            // Reads the attempt that last built, not what `pp` says.
            let h = self.hidden.load(Ordering::Relaxed);
            if h > 0 {
                let mut q = pp.clone();
                q.seed = *Seed::from_bytes(pp.seed)
                    .derive_indexed(HIDDEN_LABEL, h)
                    .as_bytes();
                pos = q.positions(key);
            }
        }
        if self.has(BffFlaw::NonConsecutiveWindow) {
            for (j, p) in pos.iter_mut().enumerate() {
                *p += (j as u64) * u64::from(pp.tau);
            }
        }
        for j in 0..want {
            out.push(match pos.get(j) {
                Some(&p) => Probe { part: 0, pos: p },
                None => Probe {
                    part: u32::MAX,
                    pos: u64::MAX,
                },
            });
        }
    }

    fn decode(&self, pp: &BffPublic, key: &[u8], cells: &[&[u16]]) -> Option<Vec<u8>> {
        if !self.has(BffFlaw::IgnoreArity) && (pp.d != self.arity || pp.tau < self.tau) {
            return None;
        }
        if self.has(BffFlaw::DropsKey) && h64("toy-bff/drop", &pp.seed, 0, key) % 5 == 0 {
            return None;
        }
        if self.has(BffFlaw::PanickyDecode) {
            let _ = cells[0][0];
        }
        let w = pp.codec.width() as usize;
        if self.has(BffFlaw::PanicOnShortCells)
            && cells.iter().any(|c| !c.is_empty() && c.len() + 1 == w)
        {
            panic!("toy adapter flaw: short cell");
        }
        if self.has(BffFlaw::PanicOnLongCells) && cells.iter().any(|c| c.len() == w + 1) {
            panic!("toy adapter flaw: long cell");
        }
        if self.has(BffFlaw::DecodeNotSum) {
            return self.check(pp, key, cells.first()?);
        }
        if self.has(BffFlaw::IgnoreArity) {
            // The flaw also skips `sum_decode`'s check of the cell count against `probes()`,
            // which would otherwise reject a differently configured adapter by itself.
            let merged_len = cells.first()?.len();
            let mut merged = vec![0u16; merged_len];
            self.merge(pp, cells, &mut merged);
            return self.check(pp, key, &merged);
        }
        sum_decode(self, pp, key, cells)
    }

    fn bounds(&self, pp: &BffPublic) -> AdapterBounds {
        let lie = if self.has(BffFlaw::PessimisticXi) {
            3.0
        } else {
            0.0
        };
        AdapterBounds {
            log2_delta: Log2Prob::ZERO,
            log2_xi: log2_prob(lie - f64::from(pp.codec.fingerprint_bits())),
            basis: Basis::Derived,
        }
    }

    fn plan(&self, shape: StoreShape, codec: &PayloadCodec) -> AdapterPlan {
        let segments = self.segments_for(shape.m);
        let tau = self.tau_for(shape.m);
        let cells = segments
            .saturating_mul(u64::from(tau))
            .saturating_add(u64::from(self.has(BffFlaw::BadPlan)));
        AdapterPlan {
            d: self.arity,
            parts: vec![cells],
            cell_width: codec.width(),
            expansion: cells as f64 / (shape.m.max(1)) as f64,
            bounds: AdapterBounds {
                log2_delta: Log2Prob::ZERO,
                log2_xi: log2_prob(-f64::from(self.f)),
                basis: Basis::Derived,
            },
            // 16 codec + 32 seed + 8 segments + 4 tau + 4 d
            seed_bytes: 64,
            map_bytes: 0,
            aux_bytes: 0,
            basis: PlanBasis::Model,
            window: Some(Window {
                segments,
                tau: u64::from(tau),
                d: self.arity,
            }),
        }
    }
}

impl Windowed for ToyBff {
    fn window(&self, pp: &BffPublic) -> Window {
        Window {
            segments: pp.segments,
            tau: u64::from(pp.tau),
            d: pp.d,
        }
    }
}

impl SumDecode for ToyBff {
    fn coefficients(&self, pp: &BffPublic, key: &[u8], out: &mut [u16]) {
        out.fill(1);
        if self.has(BffFlaw::LyingMergeable) && h64("toy-bff/lie", &pp.seed, 0, key) % 2 == 0 {
            if let Some(c) = out.first_mut() {
                *c = 2;
            }
        }
    }

    fn check(&self, pp: &BffPublic, key: &[u8], merged: &[u16]) -> Option<Vec<u8>> {
        // `check` is also the decoder of a linear adapter wrapping this one (`OneLane`), which never calls
        // `decode`: a configuration other than the one `Public` records is no match there either (ADP-A9).
        if !self.has(BffFlaw::IgnoreArity) && (pp.d != self.arity || pp.tau < self.tau) {
            return None;
        }
        if self.has(BffFlaw::AcceptsGarbage) {
            return Some(value_of(&pp.codec, merged));
        }
        let sloppy = self.has(BffFlaw::SloppyFp);
        let f = pp.codec.fingerprint_bits();
        let got = pp.codec.fingerprint(merged);
        let got = if sloppy && f > 1 {
            got & ((1u64 << (f - 1)) - 1)
        } else {
            got
        };
        (got == pp.fp(key, sloppy)).then(|| value_of(&pp.codec, merged))
    }
}

impl Mergeable for ToyBff {
    fn merge(&self, pp: &Self::Public, cells: &[&[u16]], out: &mut [u16]) {
        // the provided method (the coordinatewise sum), and one more on the first element under the flaw
        let mask = self.codec(pp).space().mask();
        out.fill(0);
        if cells.iter().any(|c| c.len() != out.len()) {
            return;
        }
        for cell in cells {
            for (o, v) in out.iter_mut().zip(*cell) {
                *o = o.wrapping_add(*v) & mask;
            }
        }
        if self.has(BffFlaw::NonSumMerge) {
            if let Some(o) = out.first_mut() {
                *o = o.wrapping_add(1) & mask;
            }
        }
    }
}

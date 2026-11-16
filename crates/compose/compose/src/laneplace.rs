//! `LanePlacement<S: LaneStructure>`: a lane structure placed into `L` lanes by a policy (paper Fig. 6; the any-lane bound is Prop. 5 of the final paper,
//! the label `Basis::Proven` carries; the decision log of the design phase called it Prop. 4).
//! Expressions: `anylane{eta=4;l0=0;rho=fit_square(0.99)}(ribbon{beta=128})` and
//! `hashlane{lanes=L}(ribbon{beta=128})`.
//!
//! Placement sees items (bands) only, never a fingerprint; the fingerprint seed lives in [`LanePublic`] next to
//! the structure's public parameters (D80 (2)). Decoding walks the lanes with a constant-time fingerprint
//! comparison ([`keyword_pir_core::ct`]) or, for the hashed rule, tests the one public lane.
use keyword_pir_core::ct::ct_eq_u64_mask;
use keyword_pir_core::lane::{
    LaneRecords, LaneStructure, Offer, Placement, PlacementPolicy, Placer, RhoPolicy, fit_square,
    square_target_lanes, target_load_no_bump,
};
use keyword_pir_core::num::u64_of;
use keyword_pir_core::*;
use keyword_pir_hash::{FingerprintBits, fingerprint_with};

/// Which decoder the client runs; a wire tag checked in `decode` (pitfall P8).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LaneRule {
    /// Test every lane in order (`AnyLane`, `FirstFit`, `Single`).
    Walk = 0,
    /// Test the public lane `lane_hash(key)` only (`HashLane`).
    Hash = 1,
}

/// `Public` of [`LanePlacement`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LanePublic<P> {
    /// The decoder.
    pub rule: LaneRule,
    /// Rows `rho`.
    pub rho: u32,
    /// Lanes actually opened.
    pub lanes: u32,
    /// The payload codec.
    pub codec: PayloadCodec,
    /// Seed of `fp(k)`; the structure never sees it (D80 (2)).
    pub fp_seed: Seed,
    /// The structure's public parameters (band seed, beta).
    pub inner: P,
}

impl<P: Wire> Wire for LanePublic<P> {
    fn payload_len(&self) -> usize {
        1 + 4 + 4 + 16 + 32 + self.inner.payload_len()
    }
    fn encoded_len(&self) -> usize {
        1 + 4 + 4 + 16 + 32 + self.inner.encoded_len()
    }
    fn encode_into(&self, out: &mut Vec<u8>) {
        out.push(self.rule as u8);
        self.rho.encode_into(out);
        self.lanes.encode_into(out);
        self.codec.encode_into(out);
        out.extend_from_slice(self.fp_seed.as_bytes());
        self.inner.encode_into(out);
    }
    fn decode(input: &mut &[u8]) -> Result<Self> {
        let rule = match u8::decode(input)? {
            0 => LaneRule::Walk,
            1 => LaneRule::Hash,
            _ => return Err(Error::Wire { what: "lane rule" }),
        };
        let rho = u32::decode(input)?;
        let lanes = u32::decode(input)?;
        let codec = PayloadCodec::decode(input)?;
        let seed = <[u8; 32]>::decode(input)?;
        Ok(LanePublic {
            rule,
            rho,
            lanes,
            codec,
            fp_seed: Seed::from_bytes(seed),
            inner: P::decode(input)?,
        })
    }
}

/// The placement of one fit candidate, kept for reuse at the chosen rho.
struct Fitted<I> {
    rho: u32,
    items: Vec<I>,
    unplaced: bool,
    placement: Placement,
}

struct Recs {
    space: PlainSpace,
    w: u32,
    data: Vec<u16>,
}

impl LaneRecords for Recs {
    fn len(&self) -> usize {
        self.data.len() / (self.w as usize).max(1)
    }
    fn record_cells(&self) -> u32 {
        self.w
    }
    fn space(&self) -> PlainSpace {
        self.space
    }
    fn write_record(&self, pos: usize, out: &mut [u16]) {
        let w = self.w as usize;
        if let Some(r) = self.data.get(pos * w..(pos + 1) * w) {
            out.copy_from_slice(r);
        }
    }
}

/// The label of the seed of placement attempt `a` (`ctx.seed().derive_indexed(ATTEMPT_LABEL, a)`). A protocol constant:
/// every derived lane map, fingerprint seed and solve depends on it (pinned by `tests/lane_encode_pin.rs`).
pub const ATTEMPT_LABEL: &str = "lane/attempt";
/// The label of the fingerprint seed under an attempt seed (`attempt.derive(FINGERPRINT_LABEL)`).
pub const FINGERPRINT_LABEL: &str = "lane/fp";
/// The label of the root of the free-row seeds (`ctx.seed().derive(FREE_ROWS_LABEL)`); private to the server.
pub const FREE_ROWS_LABEL: &str = "lane/free";
/// The label of the free-row seed of lane `mu` under the free-row root (`root.derive_indexed(LANE_LABEL, mu)`).
pub const LANE_LABEL: &str = "lane";

/// The fingerprint width `f` of the constructors `any_lane`, `hash_lane`, `first_fit` and `single`: the full 64-bit
/// fingerprint of the paper's configurations (it enters `Public` through the codec, so it is a protocol constant).
pub const DEFAULT_F: u32 = 64;

/// The fill a lane is modelled to reach when the rho policy does not state one (`plan` only): the paper's 0.99 (D94),
/// the same value as the recipes' `fit_square(0.99)`.
const MODEL_FILL: f64 = 0.99;

/// Placement attempts by default: the first under the build seed's derived attempt-0 seed, then eight reseeds.
pub const DEFAULT_MAX_ATTEMPTS: u32 = 9;

/// The compiler `LanePlacement`.
#[derive(Clone, Debug)]
pub struct LanePlacement<S> {
    structure: S,
    policy: PlacementPolicy,
    rho: RhoPolicy,
    f: FingerprintBits,
    max_attempts: u32,
    keep_lane_map: bool,
}

/// The lane count a policy aims at (`TargetLoadNoBump` and the plan need it).
fn lane_target(p: &PlacementPolicy) -> Option<u32> {
    match *p {
        PlacementPolicy::AnyLane { l0, .. } => (l0 >= 1).then_some(l0),
        PlacementPolicy::HashLane { lanes } => Some(lanes),
        PlacementPolicy::FirstFit { cap } => cap,
        PlacementPolicy::Single => Some(1),
    }
}

fn rule_of(p: &PlacementPolicy) -> LaneRule {
    match p {
        PlacementPolicy::HashLane { .. } => LaneRule::Hash,
        _ => LaneRule::Walk,
    }
}

fn par_map<T: Send>(n: usize, threads: usize, f: &(dyn Fn(usize) -> T + Sync)) -> Vec<T> {
    if threads <= 1 || n <= 1 {
        return (0..n).map(f).collect();
    }
    let t = threads.min(n);
    let mut slots: Vec<Option<T>> = (0..n).map(|_| None).collect();
    std::thread::scope(|sc| {
        let handles: Vec<_> = (0..t)
            .map(|w| sc.spawn(move || (w..n).step_by(t).map(|i| (i, f(i))).collect::<Vec<_>>()))
            .collect();
        for h in handles {
            if let Ok(v) = h.join() {
                for (i, x) in v {
                    slots[i] = Some(x);
                }
            }
        }
    });
    slots.into_iter().flatten().collect()
}

impl<S: LaneStructure> LanePlacement<S> {
    /// Validate and build. `FitSquare` needs an open-ended policy (`AnyLane`, `FirstFit { cap: None }`);
    /// `TargetLoadNoBump` needs a lane target (`l0 >= 1`, `lanes`, `cap`, or `Single`).
    pub fn new(structure: S, policy: PlacementPolicy, rho: RhoPolicy, f: u32) -> Result<Self> {
        let f = FingerprintBits::new(f)
            .map_err(|_| Error::invalid("fingerprint bits must be in 1..=64"))?;
        match policy {
            PlacementPolicy::AnyLane { eta: 0, .. } => {
                return Err(Error::invalid("AnyLane needs eta >= 1"));
            }
            PlacementPolicy::HashLane { lanes: 0 } | PlacementPolicy::FirstFit { cap: Some(0) } => {
                return Err(Error::invalid("a lane policy needs at least one lane"));
            }
            _ => {}
        }
        rho.validate()?;
        match rho {
            RhoPolicy::Explicit(r) if r == 0 || r < structure.min_rows() => {
                return Err(Error::invalid(
                    "an explicit rho must be at least the structure's minimum number of rows",
                ));
            }
            RhoPolicy::FitSquare { .. }
                if !matches!(
                    policy,
                    PlacementPolicy::AnyLane { .. } | PlacementPolicy::FirstFit { cap: None }
                ) =>
            {
                return Err(Error::invalid(
                    "FitSquare needs an open-ended policy (AnyLane or FirstFit without a cap)",
                ));
            }
            RhoPolicy::TargetLoadNoBump { .. } if lane_target(&policy).is_none() => {
                return Err(Error::invalid(
                    "TargetLoadNoBump needs a lane target (l0 >= 1, lanes, cap or Single)",
                ));
            }
            _ => {}
        }
        Ok(LanePlacement {
            structure,
            policy,
            rho,
            f,
            max_attempts: DEFAULT_MAX_ATTEMPTS,
            keep_lane_map: false,
        })
    }

    /// The server picks the lane: offer to the `eta` newest lanes, open one if none accepts (`f = 64`).
    pub fn any_lane(structure: S, eta: u32, l0: u32, rho: RhoPolicy) -> Result<Self> {
        Self::new(
            structure,
            PlacementPolicy::AnyLane { eta, l0 },
            rho,
            DEFAULT_F,
        )
    }

    /// The lane is a public hash of the key (`f = 64`).
    pub fn hash_lane(structure: S, lanes: u32, rho: RhoPolicy) -> Result<Self> {
        Self::new(
            structure,
            PlacementPolicy::HashLane { lanes },
            rho,
            DEFAULT_F,
        )
    }

    /// Ascending first fit, optionally capped (`f = 64`).
    pub fn first_fit(structure: S, cap: Option<u32>, rho: RhoPolicy) -> Result<Self> {
        Self::new(structure, PlacementPolicy::FirstFit { cap }, rho, DEFAULT_F)
    }

    /// Plain Ribbon: one lane (`f = 64`).
    pub fn single(structure: S, rho: RhoPolicy) -> Result<Self> {
        Self::new(structure, PlacementPolicy::Single, rho, DEFAULT_F)
    }

    /// Another fingerprint width.
    pub fn with_fingerprint_bits(mut self, f: u32) -> Result<Self> {
        self.f = FingerprintBits::new(f)
            .map_err(|_| Error::invalid("fingerprint bits must be in 1..=64"))?;
        Ok(self)
    }

    /// Total placement attempts before the build fails with [`Error::Build`], each under a fresh derived seed
    /// (default [`DEFAULT_MAX_ATTEMPTS`]). This replaces the earlier `with_max_reseeds(n)`, which counted the
    /// attempts after the first: `with_max_attempts(n + 1)`.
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

    /// Keep the key-to-lane map `mu(k)` in `Private` (4 bytes per key; for the tracer).
    #[must_use]
    pub fn keep_lane_map(mut self, on: bool) -> Self {
        self.keep_lane_map = on;
        self
    }

    /// The structure.
    pub fn structure(&self) -> &S {
        &self.structure
    }

    /// The placement policy.
    pub fn policy(&self) -> PlacementPolicy {
        self.policy
    }

    fn fail_what(&self) -> &'static str {
        match self.policy {
            PlacementPolicy::HashLane { .. } => "hashlane placement",
            _ => "lane placement",
        }
    }

    /// Run the placer at `rho`, its lanes checked against `limits` before they are allocated; returns the lane count
    /// (plus one if a key is unplaced, the oracle convention of `core::lane`), whether anything was unplaced, and
    /// the placement.
    fn run_placer(
        &self,
        items: &[S::Item],
        public_lanes: &[u32],
        rho: u32,
        max_lanes: u32,
        limits: &Limits,
    ) -> Result<(u32, bool, Placement)> {
        let mut p = Placer::with_limits(&self.structure, self.policy, rho, max_lanes, limits)?;
        let mut unplaced = false;
        for (id, it) in items.iter().enumerate() {
            let id32 = u32::try_from(id).map_err(|_| Error::invalid("too many keys"))?;
            let hl = public_lanes.get(id).copied().unwrap_or(0);
            if let Offer::Unplaced { .. } = p.offer(&self.structure, it, id32, hl)? {
                unplaced = true;
            }
        }
        let lanes = p.lane_count();
        Ok((lanes + u32::from(unplaced), unplaced, p.finish()))
    }

    /// The rho model of `plan`: `(rho, lanes)` for `m` keys of `w`-element records.
    fn model(&self, m: u64, w: u32) -> (u32, u32) {
        let min = self.structure.min_rows();
        let mf = m.max(1) as f64;
        let target = lane_target(&self.policy);
        // The fill a lane reaches: the fit's own target for `fit_square`, else [`MODEL_FILL`] (D94).
        let fill = match self.rho {
            RhoPolicy::FitSquare { fill } => fill,
            _ => MODEL_FILL,
        };
        let rho = match self.rho {
            RhoPolicy::Explicit(r) => r,
            RhoPolicy::FitSquare { fill } => {
                let l = (mf / (fill * f64::from(w.max(1)))).sqrt().round().max(1.0);
                (mf / (fill * l)).ceil() as u32
            }
            RhoPolicy::TargetLoadNoBump { load, .. } => {
                (mf / (f64::from(target.unwrap_or(1).max(1)) * load)).ceil() as u32
            }
        }
        .max(min);
        let lanes = match self.policy {
            PlacementPolicy::HashLane { lanes } => lanes,
            PlacementPolicy::FirstFit { cap: Some(c) } => c,
            PlacementPolicy::Single => 1,
            PlacementPolicy::AnyLane { l0, .. } => {
                l0.max((mf / (fill * f64::from(rho))).ceil().max(1.0) as u32)
            }
            PlacementPolicy::FirstFit { cap: None } => {
                (mf / (fill * f64::from(rho))).ceil().max(1.0) as u32
            }
        };
        (rho, lanes)
    }

    /// `(delta_R, xi_R)` of a decode that walks (or hashes to) `lanes` lanes with `f` fingerprint bits.
    fn walk_bounds(&self, rule: LaneRule, lanes: u32, f: u32) -> AdapterBounds {
        let f = f64::from(f);
        let l = f64::from(lanes.max(1));
        let p = |v: f64| Log2Prob::new(v).unwrap_or(Log2Prob::ZERO);
        match rule {
            LaneRule::Hash => AdapterBounds {
                log2_delta: Log2Prob::ZERO,
                log2_xi: p(-f),
                basis: Basis::Derived,
            },
            LaneRule::Walk => AdapterBounds {
                log2_delta: if lanes <= 1 {
                    Log2Prob::ZERO
                } else {
                    p((l - 1.0).log2() - f)
                },
                log2_xi: p(l.log2() - f),
                basis: if matches!(self.policy, PlacementPolicy::AnyLane { .. }) {
                    Basis::Proven("Prop. 5")
                } else {
                    Basis::Derived
                },
            },
        }
    }

    fn describe(&self) -> String {
        let p = match self.policy {
            PlacementPolicy::AnyLane { eta, l0 } => format!("anylane{{eta={eta};l0={l0}}}"),
            PlacementPolicy::HashLane { lanes } => format!("hashlane{{lanes={lanes}}}"),
            PlacementPolicy::FirstFit { cap } => match cap {
                Some(c) => format!("firstfit{{cap={c}}}"),
                None => "firstfit".to_string(),
            },
            PlacementPolicy::Single => "single".to_string(),
        };
        let r = match self.rho {
            RhoPolicy::Explicit(r) => format!("explicit({r})"),
            RhoPolicy::FitSquare { fill } => format!("fit_square({fill})"),
            RhoPolicy::TargetLoadNoBump {
                load,
                step,
                max_retries,
            } => format!("target_load({load};{step};{max_retries})"),
        };
        format!("{p}[rho={r}]({})", self.structure.name())
    }
}

impl<S: LaneStructure> LinearAdapter for LanePlacement<S> {
    type Public = LanePublic<S::Public>;
    /// The key-to-lane map `mu(k)`, empty unless `keep_lane_map` (never sent).
    type Private = Vec<u32>;

    fn name(&self) -> String {
        self.describe()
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
    ) -> Result<LinearEncoded<Self>> {
        if codec.fingerprint_bits() != self.f.get() {
            return Err(Error::invalid("the codec's fingerprint bits differ from f"));
        }
        if kv.is_empty() {
            return Err(Error::invalid("empty store"));
        }
        if u32::try_from(kv.value_len()).ok() != Some(codec.value_bytes()) {
            return Err(Error::ShapeMismatch {
                what: "value length",
                expected: u64::from(codec.value_bytes()),
                got: u64_of(kv.value_len()),
            });
        }
        let m32 = u32::try_from(kv.len()).map_err(|_| Error::invalid("too many keys"))?;
        let m = m32 as usize;
        let limits = *ctx.limits();
        let mut keys: Vec<Vec<u8>> = Vec::with_capacity(m);
        for i in 0..m {
            let mut k = Vec::new();
            kv.key_into(i, &mut k)?;
            keys.push(k);
        }
        // Borrowed keys: no second copy of them for the duplicate check.
        if let Some((first, second)) = first_duplicate(&keys) {
            return Err(duplicate_key(first, second));
        }
        let initial = match self.policy {
            PlacementPolicy::AnyLane { l0, .. } => l0,
            PlacementPolicy::HashLane { lanes } => lanes,
            PlacementPolicy::FirstFit { cap } => cap.unwrap_or(0),
            PlacementPolicy::Single => 1,
        };
        let max_lanes = m32.saturating_add(initial).saturating_add(1);
        let (w, space) = (codec.width(), codec.space());
        let min_rows = self.structure.min_rows();
        let mut last = Error::Build {
            what: self.fail_what(),
            attempts: 0,
        };
        for reseed in 0..self.max_attempts {
            let seed = ctx.seed().derive_indexed(ATTEMPT_LABEL, u64::from(reseed));
            let fp_seed = seed.derive(FINGERPRINT_LABEL);
            let pp_s = self.structure.derive_public(&seed);
            let public_lanes: Vec<u32> = match self.policy {
                PlacementPolicy::HashLane { lanes } => keys
                    .iter()
                    .map(|k| self.structure.lane_hash(&pp_s, k, lanes))
                    .collect(),
                _ => Vec::new(),
            };
            let items_at = |rho: u32| -> Vec<S::Item> {
                keys.iter()
                    .map(|k| self.structure.item(&pp_s, rho, k))
                    .collect()
            };
            // What the fit evaluates is a placement at a candidate rho. The rho it returns is always a candidate it
            // evaluated (the first for `target_load`, the last feasible one for `fit_square`), and placement is a
            // pure function of (items, public lanes, rho, max_lanes), so the placement of the smallest feasible
            // candidate is kept and reused instead of placing every key a second time. Feasible means the fit's own
            // test: at most its lane budget.
            let budget = match self.rho {
                RhoPolicy::Explicit(_) => None,
                RhoPolicy::FitSquare { fill } => {
                    Some(u32::try_from(square_target_lanes(m as u64, w, fill)).unwrap_or(u32::MAX))
                }
                RhoPolicy::TargetLoadNoBump { .. } => Some(lane_target(&self.policy).unwrap_or(1)),
            };
            let mut best: Option<Fitted<S::Item>> = None;
            let mut fit_calls = 0u32;
            let fitted = ctx.phase("fit", || -> Result<u32> {
                let mut oracle = |rho: u32| -> Result<u32> {
                    fit_calls += 1;
                    let items = items_at(rho);
                    let (lanes, unplaced, placement) =
                        self.run_placer(&items, &public_lanes, rho, max_lanes, &limits)?;
                    if budget.is_some_and(|b| lanes <= b)
                        && best.as_ref().is_none_or(|b| rho < b.rho)
                    {
                        best = Some(Fitted {
                            rho,
                            items,
                            unplaced,
                            placement,
                        });
                    }
                    Ok(lanes)
                };
                match self.rho {
                    RhoPolicy::Explicit(r) => Ok(r),
                    RhoPolicy::FitSquare { fill } => {
                        fit_square(m as u64, w, fill, min_rows, &mut oracle)
                            .map(|r| r.chosen.rho)
                            .map_err(Error::from)
                    }
                    RhoPolicy::TargetLoadNoBump {
                        load,
                        step,
                        max_retries,
                    } => target_load_no_bump(
                        m as u64,
                        lane_target(&self.policy).unwrap_or(1),
                        load,
                        step,
                        max_retries,
                        min_rows,
                        &mut oracle,
                    )
                    .map(|r| r.chosen.rho)
                    .map_err(Error::from),
                }
            });
            let rho = match fitted {
                Ok(r) => r,
                Err(e) if e.kind() == ErrorKind::Build => {
                    last = e;
                    continue;
                }
                Err(e) => return Err(e),
            };
            let reused = best.take().filter(|b| b.rho == rho);
            let place_reused = reused.is_some();
            let (items, unplaced, placement) = match reused {
                Some(b) => ctx.phase("place", move || (b.items, b.unplaced, b.placement)),
                None => {
                    let items = items_at(rho);
                    let (_, unplaced, placement) = ctx.phase("place", || {
                        self.run_placer(&items, &public_lanes, rho, max_lanes, &limits)
                    })?;
                    (items, unplaced, placement)
                }
            };
            if unplaced {
                last = Error::Build {
                    what: self.fail_what(),
                    attempts: reseed.saturating_add(1),
                };
                continue;
            }
            let lanes = u32::try_from(placement.lanes.len())
                .map_err(|_| Error::invariant("lane count exceeds u32"))?;
            // `u32` words live at once from here on, two `u16` elements per word: the payloads (`m * w`), the
            // per-lane solutions (`rho * lanes * w` in all) and the matrix they are copied into (`rho * lanes * w`).
            let matrix_elems = u128::from(rho) * u128::from(lanes) * u128::from(w);
            let payload_elems = u128::from(m32) * u128::from(w);
            let words = (payload_elems + 2 * matrix_elems).div_ceil(2);
            limits.check("lane matrix", u64::try_from(words).unwrap_or(u64::MAX))?;
            let payload_len = m
                .checked_mul(w as usize)
                .ok_or(Error::invalid("too many payload cells"))?;
            let mut payloads = vec![0u16; payload_len];
            // Values are read here, one at a time, not held for the whole build.
            let mut value = vec![0u8; kv.value_len()];
            for (i, chunk) in payloads.chunks_mut(w as usize).enumerate() {
                kv.value_into(i, &mut value)?;
                let fp = fingerprint_with(fp_seed.as_bytes(), &keys[i], self.f);
                codec.encode(fp, &value, chunk)?;
            }
            let free_root = ctx.seed().derive(FREE_ROWS_LABEL);
            let wz = w as usize;
            let solve_lane = |mu: usize| -> Result<Vec<u16>> {
                let ids = &placement.lanes[mu];
                let its: Vec<S::Item> = ids.iter().map(|&i| items[i as usize].clone()).collect();
                let mut data = Vec::with_capacity(ids.len() * wz);
                for &i in ids {
                    data.extend_from_slice(&payloads[i as usize * wz..(i as usize + 1) * wz]);
                }
                let recs = Recs { space, w, data };
                self.structure.solve(
                    &pp_s,
                    rho,
                    &its,
                    &recs,
                    &free_root.derive_indexed(LANE_LABEL, mu as u64),
                )
            };
            let n_lanes = placement.lanes.len();
            let threads = ctx.threads();
            let sols = ctx.phase("solve", || par_map(n_lanes, threads, &solve_lane));
            if sols.len() != n_lanes {
                return Err(Error::invariant("a lane solver thread failed"));
            }
            let mut mat = CellMatrix::zeros(space, rho, lanes, w)?;
            for (mu, sol) in sols.into_iter().enumerate() {
                let sol = sol?;
                if sol.len() != rho as usize * wz {
                    return Err(Error::invariant("a lane solution has the wrong size"));
                }
                let mut lane = mat
                    .lane_mut(u32::try_from(mu).unwrap_or(u32::MAX))
                    .ok_or(Error::invariant("lane index"))?;
                for r in 0..rho as usize {
                    lane.row_mut(r).copy_from_slice(&sol[r * wz..(r + 1) * wz]);
                }
            }
            let private = if self.keep_lane_map {
                let mut map = vec![0u32; m];
                for (mu, ids) in placement.lanes.iter().enumerate() {
                    for &i in ids {
                        map[i as usize] = u32::try_from(mu).unwrap_or(u32::MAX);
                    }
                }
                map
            } else {
                Vec::new()
            };
            let s = &placement.stats;
            let metrics = vec![
                ("rho", f64::from(rho)),
                ("lanes", f64::from(lanes)),
                ("fit_calls", f64::from(fit_calls)),
                ("walks", s.walks as f64),
                ("full_skips", s.full_skips as f64),
                ("lanes_opened", s.lanes_opened as f64),
                ("max_walks_per_key", f64::from(s.max_walks_per_key)),
                // Timing only: 1 if the fit's placement at the chosen rho was reused (no second placement).
                ("place_reused", f64::from(u8::from(place_reused))),
            ];
            return Ok(LinearEncoded {
                db: mat,
                public: LanePublic {
                    rule: rule_of(&self.policy),
                    rho,
                    lanes,
                    codec: *codec,
                    fp_seed,
                    inner: pp_s,
                },
                private,
                report: EncodeReport {
                    attempts: reseed.saturating_add(1),
                    metrics,
                },
            });
        }
        match last {
            Error::Build { what, .. } => Err(Error::Build {
                what,
                attempts: self.max_attempts,
            }),
            e => Err(e),
        }
    }

    fn codec(&self, pp: &Self::Public) -> PayloadCodec {
        pp.codec
    }

    fn geometry(&self, pp: &Self::Public) -> LinearGeometry {
        LinearGeometry {
            rows: pp.rho,
            lanes: pp.lanes,
            cell_width: pp.codec.width(),
        }
    }

    fn locate(&self, pp: &Self::Public, key: &[u8]) -> QueryVector {
        // R1: a `Public` of another structure gives a row the PIR rejects, never another key's row.
        if !self.structure.check_public(&pp.inner) {
            return QueryVector::Unit(u32::MAX);
        }
        let item = self.structure.item(&pp.inner, pp.rho, key);
        self.structure.query_of(&item)
    }

    fn decode(&self, pp: &Self::Public, key: &[u8], y: &[u16]) -> Option<Vec<u8>> {
        // R1/P8: the rule and the fingerprint width in pp must be the ones this configuration produces.
        if pp.rule != rule_of(&self.policy)
            || pp.codec.fingerprint_bits() != self.f.get()
            || !self.structure.check_public(&pp.inner)
        {
            return None;
        }
        let w = pp.codec.width() as usize;
        let lanes = pp.lanes as usize;
        if lanes == 0 || y.len() != lanes.checked_mul(w)? {
            return None;
        }
        let fp = fingerprint_with(pp.fp_seed.as_bytes(), key, self.f);
        let cell = |mu: usize| &y[mu * w..(mu + 1) * w];
        let chosen = match pp.rule {
            LaneRule::Hash => {
                let mu = self.structure.lane_hash(&pp.inner, key, pp.lanes) as usize;
                (mu < lanes && ct_eq_u64_mask(pp.codec.fingerprint(cell(mu)), fp) != 0)
                    .then_some(mu)
            }
            LaneRule::Walk => {
                // Branchless selection of the first matching lane: the comparison never branches on a match.
                let (mut chosen, mut found) = (0u64, 0u64);
                for mu in 0..lanes {
                    let m = ct_eq_u64_mask(pp.codec.fingerprint(cell(mu)), fp);
                    let take = m & !found;
                    chosen = (mu as u64 & take) | (chosen & !take);
                    found |= m;
                }
                (found != 0).then_some(usize::try_from(chosen).ok()?)
            }
        }?;
        let mut v = vec![0u8; pp.codec.value_bytes() as usize];
        pp.codec.value_into(cell(chosen), &mut v);
        Some(v)
    }

    fn bounds(&self, pp: &Self::Public) -> AdapterBounds {
        self.walk_bounds(pp.rule, pp.lanes, pp.codec.fingerprint_bits())
    }

    fn plan(&self, shape: StoreShape, codec: &PayloadCodec) -> LinearPlan {
        let (rho, lanes) = self.model(shape.m, codec.width());
        let pp = self.structure.derive_public(&Seed::from_u64(0));
        let bounds = self.walk_bounds(rule_of(&self.policy), lanes, self.f.get());
        LinearPlan {
            rows: rho,
            lanes,
            cell_width: codec.width(),
            expansion: f64::from(rho) * f64::from(lanes) / shape.m.max(1) as f64,
            bounds,
            seed_bytes: (1 + 4 + 4 + 16 + 32 + pp.payload_len()) as u64,
            map_bytes: 0,
            aux_bytes: 0,
            basis: PlanBasis::Model,
        }
    }
}

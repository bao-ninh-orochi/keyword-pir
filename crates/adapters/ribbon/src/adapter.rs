//! The plain Ribbon adapter `Ribbon<W>` (`05` section 3.2, D26): one array of `rho` cells, `beta`
//! probes at the band rows, decoded by a sum with the band's coefficients.
//!
//! Capabilities: `Adapter + Windowed + UnitWindowed + SumDecode`. It is **not** `Mergeable`: its
//! coefficients `theta_u(k)` are key dependent and not all 1 (Def. 5, D26), so `Interleave<Ribbon>`
//! must permute coefficients together with cells.
//!
//! Sizing uses core's lane machinery: `target_load_no_bump(m, l0 = 1, load, step, max_retries)`
//! with the `Single` policy as the oracle (a `Single` placer never opens a second lane, so the
//! oracle reports 2 lanes when a key is unplaced), then one solve of the single lane.
//!
//! **Setup phases** (`BuildCtx::phase`, D13/D55; the bench maps these names to the `setup.csv`
//! columns, so they are fixed): `fit` is every `rho` candidate of the fit, *including* the placement
//! at each candidate (the placement at the chosen `rho` is cached); `place` only reorders the cached
//! bands into acceptance order (the plain Ribbon's placement is in `fit`, unlike `LanePlacement`,
//! whose `place` reruns the placer); `solve` is the fingerprint hashing, the record encoding
//! (including the `KvSource` reads) and the `kappa`-pass solve. The value buffer of the records is
//! allocated once per attempt, not per record.
use std::cell::RefCell;
use std::marker::PhantomData;

use keyword_pir_core::lane::{
    FitError, LaneRecords, LaneStructure, Offer, PlacementPolicy, Placer, target_load_no_bump,
};
use keyword_pir_core::{
    Adapter, AdapterBounds, AdapterPlan, BuildCtx, CellArray, EncodeReport, Encoded, Error,
    Geometry, KvSource, Log2Prob, PayloadCodec, PlainSpace, PlanBasis, Probe, RelaxedDb, Result,
    StoreShape, SumDecode, UnitWindowed, Window, Windowed, sum_decode, wire_struct,
};
use keyword_pir_core::{Basis, ct::ct_eq_u64_mask, duplicate_key, first_duplicate};

use crate::band::Band;
use crate::error::RibbonError;
use crate::lanes::{BAND_LABEL, RibbonLanes, RibbonLanesPublic};
use crate::word::{BandWord, supported_beta};

/// `derive` label of a build attempt: `ctx.seed().derive_indexed(ATTEMPT_LABEL, a)`.
pub const ATTEMPT_LABEL: &str = "ribbon/attempt";
/// `derive` label of the fingerprint seed (inside an attempt seed); the XOF domain is core's
/// reserved `fingerprint` domain.
pub const FINGERPRINT_LABEL: &str = "ribbon/fingerprint";
/// `derive` label of the solve seed (`ctx.seed().derive(SOLVE_LABEL)`), independent of the attempt.
pub const SOLVE_LABEL: &str = "ribbon/solve";

/// The default load of the plain Ribbon, `1 / 1.037` (valid for `beta >= 64`).
pub const DEFAULT_LOAD: f64 = 1.0 / 1.037;
/// Smallest `beta` with a default load (D80 (3)).
pub const MIN_DEFAULT_BETA: u32 = 64;

/// Growth step of the sizing fit's row count per retry.
const DEFAULT_STEP: f64 = 0.0025;
/// Growth rounds of the sizing fit within one attempt (not the build's attempts).
const DEFAULT_MAX_RETRIES: u32 = 8;
/// Total build attempts, one per derived seed; `Ribbon::with_max_attempts` changes it.
const DEFAULT_MAX_ATTEMPTS: u32 = 8;

/// `pp_R` of the plain Ribbon: the codec, `beta`, `rho` and the two seeds. 88 bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RibbonPublic {
    /// The payload codec (16 bytes).
    pub codec: PayloadCodec,
    /// The band width; re-checked by `decode` (R1).
    pub beta: u32,
    /// Rows of the array.
    pub rho: u32,
    /// The seed of the band hash.
    pub band_seed: [u8; 32],
    /// The seed of the fingerprint hash.
    pub fp_seed: [u8; 32],
}
wire_struct!(RibbonPublic {
    codec,
    beta,
    rho,
    band_seed,
    fp_seed
});

impl RibbonPublic {
    fn lanes_public(&self) -> RibbonLanesPublic {
        RibbonLanesPublic {
            beta: self.beta,
            band_seed: self.band_seed,
        }
    }
}

/// The plain Ribbon over band words of type `W` (`beta = W::BITS`).
#[derive(Clone, Debug)]
pub struct Ribbon<W: BandWord> {
    fingerprint_bits: u32,
    load: f64,
    step: f64,
    max_retries: u32,
    max_attempts: u32,
    _w: PhantomData<fn() -> W>,
}

impl<W: BandWord> Ribbon<W> {
    /// A Ribbon with fingerprint width `f` and the default load `1 / 1.037`.
    ///
    /// # Errors
    /// [`Error::InvalidParams`] if `f` is outside `1..=64`, or if `beta < 64`: there is no default
    /// load for narrow bands (D80 (3)); use [`Ribbon::with_load`].
    pub fn new(fingerprint_bits: u32) -> Result<Self> {
        if W::BITS < MIN_DEFAULT_BETA {
            return Err(Error::invalid(
                "ribbon with beta < 64 has no default load: give one with `with_load`",
            ));
        }
        Self::with_load(fingerprint_bits, DEFAULT_LOAD)
    }

    /// A Ribbon with fingerprint width `f` and an explicit target load in `(0, 1]`.
    ///
    /// # Errors
    /// [`Error::InvalidParams`] if `W::BITS` is not a supported band width (`32`, `64`, `128` or
    /// `256`), if `f` is outside `1..=64`, or if the load is outside `(0, 1]`.
    pub fn with_load(fingerprint_bits: u32, load: f64) -> Result<Self> {
        if !supported_beta(W::BITS) {
            return Err(RibbonError::UnsupportedBeta { beta: W::BITS }.into());
        }
        if !(1..=64).contains(&fingerprint_bits) {
            return Err(Error::invalid("fingerprint bits must be in 1..=64"));
        }
        if !(load > 0.0 && load <= 1.0) {
            return Err(Error::invalid("ribbon load must be in (0, 1]"));
        }
        Ok(Ribbon {
            fingerprint_bits,
            load,
            step: DEFAULT_STEP,
            max_retries: DEFAULT_MAX_RETRIES,
            max_attempts: DEFAULT_MAX_ATTEMPTS,
            _w: PhantomData,
        })
    }

    /// Total attempts, each under a fresh derived seed, before the build fails with a build error (default 8).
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

    /// The target load of the sizing fit.
    #[must_use]
    pub fn load(&self) -> f64 {
        self.load
    }

    fn lanes() -> RibbonLanes<W> {
        RibbonLanes::new()
    }

    fn fingerprint(pp: &RibbonPublic, key: &[u8]) -> u64 {
        keyword_pir_hash::fingerprint_with(&pp.fp_seed, key, pp.codec.fp_bits())
    }
}

/// Rejects duplicate keys with their positions (A7, D80 (6)).
fn check_distinct(keys: &[Vec<u8>]) -> Result<()> {
    match first_duplicate(keys) {
        Some((first, second)) => Err(duplicate_key(first, second)),
        None => Ok(()),
    }
}

/// The records `fp(k) || v` of one lane, encoded on demand in acceptance order. A key-value
/// error cannot be returned from `write_record`; it is parked and re-raised after the solve.
struct PayloadRecords<'a> {
    kv: &'a dyn KvSource,
    codec: &'a PayloadCodec,
    fp_seed: &'a [u8; 32],
    keys: &'a [Vec<u8>],
    order: &'a [u32],
    /// One value buffer for every record (`write_record` takes `&self`), so the solve phase does
    /// not allocate per record.
    value: RefCell<Vec<u8>>,
    error: RefCell<Option<Error>>,
}

impl LaneRecords for PayloadRecords<'_> {
    fn len(&self) -> usize {
        self.order.len()
    }
    fn record_cells(&self) -> u32 {
        self.codec.width()
    }
    fn space(&self) -> PlainSpace {
        self.codec.space()
    }
    fn write_record(&self, pos: usize, out: &mut [u16]) {
        let result = (|| -> Result<()> {
            let idx = usize::try_from(self.order[pos])
                .map_err(|_| Error::invariant("record index exceeds usize"))?;
            let mut value = self.value.borrow_mut();
            self.kv.value_into(idx, &mut value)?;
            let fp = keyword_pir_hash::fingerprint_with(
                self.fp_seed,
                &self.keys[idx],
                self.codec.fp_bits(),
            );
            self.codec.encode(fp, &value, out)
        })();
        if let Err(e) = result {
            out.fill(0);
            let mut slot = self.error.borrow_mut();
            if slot.is_none() {
                *slot = Some(e);
            }
        }
    }
}

/// The estimated peak of the solve in `u32` words (records, `D`, bit planes, `rhs`, `x`, pivots).
fn solve_words(m: u64, rho: u64, w: u64, beta: u64) -> u64 {
    let w64 = w.div_ceil(64);
    let u16_cells = m.saturating_mul(w).saturating_add(rho.saturating_mul(w));
    let u64_words = m
        .saturating_mul(w64)
        .saturating_add(rho.saturating_mul(w64).saturating_mul(2));
    (u16_cells / 2)
        .saturating_add(u64_words.saturating_mul(2))
        .saturating_add(rho.saturating_mul(beta) / 32)
}

/// The largest `rho` the fit can reach: `target_load_no_bump`'s first row count
/// `max(ceil(m / load), beta)` grown `max_retries` times by `ceil(rho (1 + step))` (at least
/// `rho + 1`), saturating at `u32::MAX`. The fit allocates a `rho`-word pivot table per oracle call,
/// so the limit is checked at this `rho` before the first call.
fn max_fit_rho(m: u64, load: f64, step: f64, max_retries: u32, beta: u32) -> u32 {
    let first = (to_f64(m) / load).ceil();
    let mut rho = u32::try_from(f64_to_u64(first))
        .unwrap_or(u32::MAX)
        .max(beta);
    for _ in 0..max_retries {
        if rho == u32::MAX {
            break;
        }
        let grown =
            u32::try_from(f64_to_u64((f64::from(rho) * (1.0 + step)).ceil())).unwrap_or(u32::MAX);
        rho = grown.max(rho.saturating_add(1));
    }
    rho
}

/// A count as `f64`; sizes far below 2^53.
#[allow(clippy::cast_precision_loss)]
fn to_f64(x: u64) -> f64 {
    x as f64
}

impl<W: BandWord> Adapter for Ribbon<W> {
    type Public = RibbonPublic;
    type Private = ();

    fn name(&self) -> String {
        format!("ribbon{{beta={},f={}}}", W::BITS, self.fingerprint_bits)
    }

    fn probes(&self) -> usize {
        W::BITS as usize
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
        if u32::try_from(m).is_err() {
            return Err(Error::TooLarge {
                what: "ribbon keys",
                words: m64,
                max: u64::from(u32::MAX),
            });
        }
        let mut keys = Vec::with_capacity(m);
        for i in 0..m {
            let mut k = Vec::new();
            kv.key_into(i, &mut k)?;
            keys.push(k);
        }
        check_distinct(&keys)?;

        let lanes = Self::lanes();
        let beta = W::BITS;
        let w = codec.width();
        // Every fit oracle call allocates the `m` bands and a `rho`-word pivot table, so the limit
        // is checked at the largest `rho` the fit can reach before the first call.
        let rho_max = max_fit_rho(m64, self.load, self.step, self.max_retries, beta);
        ctx.limits().check(
            "ribbon solve",
            solve_words(m64, u64::from(rho_max), u64::from(w), u64::from(beta)),
        )?;
        for attempt in 0..self.max_attempts {
            let aseed = ctx.seed().derive_indexed(ATTEMPT_LABEL, u64::from(attempt));
            let band_seed = *aseed.derive(BAND_LABEL).as_bytes();
            let fp_seed = *aseed.derive(FINGERPRINT_LABEL).as_bytes();
            let solve_seed = ctx.seed().derive(SOLVE_LABEL);
            let lp = RibbonLanesPublic { beta, band_seed };

            // fit: smallest-effort rho at which the Single placer places every key.
            let (load, step, retries) = (self.load, self.step, self.max_retries);
            let fit = ctx.phase("fit", || {
                let mut cached: Option<(u32, Vec<Band<W>>, Vec<u32>)> = None;
                let result = target_load_no_bump(m64, 1, load, step, retries, beta, |rho| {
                    let items: Vec<Band<W>> =
                        keys.iter().map(|k| lanes.item(&lp, rho, k)).collect();
                    let mut placer = Placer::new(&lanes, PlacementPolicy::Single, rho, 1)?;
                    for (i, item) in items.iter().enumerate() {
                        let id = u32::try_from(i).map_err(|_| Error::invariant("id"))?;
                        if let Offer::Unplaced { .. } = placer.offer(&lanes, item, id, 0)? {
                            return Ok::<u32, Error>(2);
                        }
                    }
                    let ids = placer.finish().lanes.into_iter().next().unwrap_or_default();
                    cached = Some((rho, items, ids));
                    Ok(1)
                });
                (result, cached)
            });
            let (chosen, cached) = match fit {
                (Ok(r), c) => (r, c),
                (Err(FitError::NoFeasibleRho { .. }), _) => continue,
                (Err(e), _) => return Err(e.into()),
            };
            let (rho, items, ids) = match cached {
                Some((rho, items, ids)) if rho == chosen.chosen.rho => (rho, items, ids),
                _ => {
                    return Err(Error::invariant(
                        "the fit did not keep its chosen placement",
                    ));
                }
            };

            // place: the accepted bands in acceptance order (every key was placed).
            let ordered: Vec<Band<W>> =
                ctx.phase("place", || ids.iter().map(|&i| items[i as usize]).collect());
            if ordered.len() != m {
                return Err(Error::invariant("the chosen placement lost a key"));
            }

            // solve: one Z_{2^kappa} system for the single lane.
            ctx.limits().check(
                "ribbon solve",
                solve_words(m64, u64::from(rho), u64::from(w), u64::from(beta)),
            )?;
            let records = PayloadRecords {
                kv,
                codec,
                fp_seed: &fp_seed,
                keys: &keys,
                order: &ids,
                value: RefCell::new(vec![0u8; kv.value_len()]),
                error: RefCell::new(None),
            };
            let data = ctx.phase("solve", || {
                lanes.solve(&lp, rho, &ordered, &records, &solve_seed)
            })?;
            if let Some(e) = records.error.into_inner() {
                return Err(e);
            }

            let array = CellArray::new(codec.space(), w, data)?;
            let public = RibbonPublic {
                codec: *codec,
                beta,
                rho,
                band_seed,
                fp_seed,
            };
            let expansion = f64::from(rho) / f64::from(u32::try_from(m).unwrap_or(u32::MAX));
            return Ok(Encoded {
                db: RelaxedDb::single(array),
                public,
                private: (),
                report: EncodeReport {
                    attempts: attempt + 1,
                    metrics: vec![
                        ("rho", f64::from(rho)),
                        ("expansion", expansion),
                        (
                            "fit_probes",
                            f64::from(u32::try_from(chosen.candidates.len()).unwrap_or(u32::MAX)),
                        ),
                    ],
                },
            });
        }
        Err(Error::Build {
            what: "ribbon placement",
            attempts: self.max_attempts,
        })
    }

    fn codec(&self, pp: &RibbonPublic) -> PayloadCodec {
        pp.codec
    }

    fn geometry(&self, pp: &RibbonPublic) -> Geometry {
        Geometry {
            part_lens: vec![u64::from(pp.rho)],
            cell_width: pp.codec.width(),
        }
    }

    fn part_len(&self, pp: &RibbonPublic, part: u32) -> u64 {
        if part == 0 { u64::from(pp.rho) } else { 0 }
    }

    /// Total: all `beta` cells `[s, s + beta)`, including those with a zero coefficient.
    fn locate(&self, pp: &RibbonPublic, key: &[u8], out: &mut Vec<Probe>) {
        out.clear();
        let band = Self::lanes().band(&pp.lanes_public(), pp.rho, key);
        let start = u64::from(band.start());
        out.extend((0..u64::from(W::BITS)).map(|j| Probe {
            part: 0,
            pos: start + j,
        }));
    }

    fn decode(&self, pp: &RibbonPublic, key: &[u8], cells: &[&[u16]]) -> Option<Vec<u8>> {
        if pp.beta != W::BITS
            || pp.codec.fingerprint_bits() != self.fingerprint_bits
            || cells.len() != W::BITS as usize
        {
            return None;
        }
        sum_decode(self, pp, key, cells)
    }

    fn bounds(&self, pp: &RibbonPublic) -> AdapterBounds {
        AdapterBounds {
            log2_delta: Log2Prob::ZERO,
            log2_xi: Log2Prob::new(-f64::from(pp.codec.fingerprint_bits()))
                .unwrap_or(Log2Prob::ZERO),
            basis: Basis::Derived,
        }
    }

    fn plan(&self, shape: StoreShape, codec: &PayloadCodec) -> AdapterPlan {
        // rho = max(ceil(m / load), beta); the load 1/1.037 gives the paper's e = 1.037.
        let m = shape.m;
        let rho = (m as f64 / self.load).ceil();
        let rho = f64_to_u64(rho).max(u64::from(W::BITS));
        let segments = rho;
        AdapterPlan {
            d: W::BITS,
            parts: vec![rho],
            cell_width: codec.width(),
            expansion: rho as f64 / m.max(1) as f64,
            bounds: AdapterBounds {
                log2_delta: Log2Prob::ZERO,
                log2_xi: Log2Prob::new(-f64::from(self.fingerprint_bits)).unwrap_or(Log2Prob::ZERO),
                basis: Basis::Derived,
            },
            seed_bytes: 88,
            map_bytes: 0,
            aux_bytes: 0,
            // The built rho comes from a placement fit (it can grow by a retry step), so the plan is a
            // fitted number within a few percent, not an exact formula.
            basis: PlanBasis::Fitted,
            window: Some(Window {
                segments,
                tau: 1,
                d: W::BITS,
            }),
        }
    }
}

/// A non-negative `f64` as `u64`, saturating.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn f64_to_u64(x: f64) -> u64 {
    x as u64
}

impl<W: BandWord> Windowed for Ribbon<W> {
    fn window(&self, pp: &RibbonPublic) -> Window {
        // The window width is this type's `beta`, never the untrusted `pp.beta`; a `pp` of another
        // band width gets the empty window (as `Bff::window` does for another arity).
        Window {
            segments: if pp.beta == W::BITS {
                u64::from(pp.rho)
            } else {
                0
            },
            tau: 1,
            d: W::BITS,
        }
    }
}

impl<W: BandWord> UnitWindowed for Ribbon<W> {}

impl<W: BandWord> SumDecode for Ribbon<W> {
    /// `out[j]` is bit `j` of the band's coefficient word (0 or 1).
    fn coefficients(&self, pp: &RibbonPublic, key: &[u8], out: &mut [u16]) {
        out.fill(0);
        let band = Self::lanes().band(&pp.lanes_public(), pp.rho, key);
        for j in band.coeffs().set_bits() {
            if let Some(c) = out.get_mut(j as usize) {
                *c = 1;
            }
        }
    }

    fn check(&self, pp: &RibbonPublic, key: &[u8], merged: &[u16]) -> Option<Vec<u8>> {
        if pp.beta != W::BITS
            || pp.codec.fingerprint_bits() != self.fingerprint_bits
            || merged.len() != pp.codec.width() as usize
        {
            return None;
        }
        let want = Self::fingerprint(pp, key);
        let got = pp.codec.fingerprint(merged);
        if ct_eq_u64_mask(got, want) != u64::MAX {
            return None;
        }
        let mut value = vec![0u8; pp.codec.value_bytes() as usize];
        pp.codec.value_into(merged, &mut value);
        Some(value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn max_fit_rho_bounds_every_row_count_the_fit_tries() {
        // Replays core's growth for a few loads: the last row count the fit can try is `max_fit_rho`.
        for (m, load) in [(10u64, 0.5f64), (1_000, 1.0 / 1.037), (100_000, 0.9)] {
            let mut rho = u32::try_from((m as f64 / load).ceil() as u64)
                .unwrap()
                .max(128);
            let mut tried = vec![rho];
            for _ in 0..DEFAULT_MAX_RETRIES {
                rho = ((f64::from(rho) * (1.0 + DEFAULT_STEP)).ceil() as u32).max(rho + 1);
                tried.push(rho);
            }
            assert_eq!(
                max_fit_rho(m, load, DEFAULT_STEP, DEFAULT_MAX_RETRIES, 128),
                *tried.last().unwrap()
            );
            assert_eq!(max_fit_rho(m, load, DEFAULT_STEP, 0, 128), tried[0]);
        }
        assert_eq!(max_fit_rho(10, 1e-9, 0.0025, 8, 128), u32::MAX);
    }

    /// #122: the solve estimate in `u32` words is checked at the largest `rho` the fit can reach before the fit
    /// runs. A ceiling of exactly that builds; one word less is refused before any phase runs.
    #[test]
    fn the_ceiling_is_exact_in_words() {
        use keyword_pir_core::{BuildCtx, ErrorKind, Limits, Seed, VecKv};
        let a = Ribbon::<u128>::new(32).unwrap();
        let c = PayloadCodec::new(32, 8, PlainSpace::pow2(9).unwrap()).unwrap();
        let pairs = (0..300u32)
            .map(|i| (i.to_le_bytes().to_vec(), vec![7u8; 8]))
            .collect();
        let kv = VecKv::new(8, pairs).unwrap();
        let rho_max = max_fit_rho(300, a.load(), a.step, a.max_retries, 128);
        let need = solve_words(300, u64::from(rho_max), u64::from(c.width()), 128);
        let build = |max: u64| {
            let mut ctx = BuildCtx::new(Seed::from_u64(1)).with_limits(Limits {
                max_buffer_words: max,
            });
            let r = a.encode(&kv, &c, &mut ctx).map(|_| ());
            (r, ctx.phases().len())
        };
        assert!(build(need).0.is_ok());
        let (err, phases) = build(need - 1);
        assert_eq!(err.err().map(|e| e.kind()), Some(ErrorKind::TooLarge));
        assert_eq!(phases, 0);
    }
}

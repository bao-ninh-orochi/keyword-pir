// PORTED-FROM: LanePIR crates/lanepir-bench/src/placement_study/lanes_study.rs @ 13b6a5a4cc3f17970893baf998638be9bd0509ad (Apache-2.0)
// Changed: merged with `placement_study/engine.rs` (key hashing) and `csv_rows.rs`; the study runs `core::lane::Placer` over `keyword_pir_ribbon::RibbonLanes<W>` (items and the hash lane come from the structure, seeded by `Seed::from_u64`), the policy of the any-lane variant is `PlacementPolicy::AnyLane { eta, l0: 0 }`, rows are built by column name for `expansion.csv` (09 section 5) and the `lanes` list, seeds, eta, beta and jobs come from the command line; the search (`robust_min`, WINDOW 6, MAX_ROUNDS 12) is unchanged.

//! `expand`: the smallest expansion `e = L_used * rho / m` at which every key is placed, as a function of the lane
//! count `L`, for the any-lane layout (Construction 2) and the hash-lane layout (09 section 7, Fig. expansion).
//!
//! # Procedure
//!
//! For each `(variant, L, seed)` one search over `rho` finds the smallest row count at which the placement
//! succeeds:
//!
//! - **any-lane** (`AnyLane { eta, l0 = 0 }`, lanes open on demand): feasible(`rho`) iff placing all `m` keys opens
//!   at most `L` lanes (the run aborts the moment lane `L + 1` would open). `e = lanes_used * rho / m`.
//! - **hash-lane** (`HashLane { L }`, lane = public keyed hash mod `L`, no bump): feasible(`rho`) iff no key is
//!   unplaced. The most loaded lane decides; `e = L * rho / m`.
//! - **single** (`Single`): the `L = 1` reference (D70: it runs only at `L = 1`). It equals both other variants at
//!   `L = 1`; a test pins that.
//!
//! Feasibility is only approximately monotone in `rho` (another `rho` re-draws every band start), so
//! [`robust_min`] bisects to a boundary `r`, verifies a window of [`WINDOW`] probes above it (stride
//! `max(1, r / 2000)`, +0.05 percent each) and a window below, and re-bisects with a moved bracket until both
//! pass (or after [`MAX_ROUNDS`] rounds, flagged `search_stable = 0`). The result is a deterministic function of
//! `(variant, L, seed, m, beta, eta)`.
//!
//! The study is untimed, so independent `(variant, L, seed)` runs fan out over `jobs` threads, one fresh placer
//! per run (`setup_mode = none`).

use std::collections::HashMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use keyword_pir_core::Seed;
use keyword_pir_core::lane::{LaneStructure, Offer, Placement, PlacementPolicy, Placer};
use keyword_pir_recipe::ResolvedRecipe;
use keyword_pir_recipe::result::Bench;
use keyword_pir_ribbon::{BandWord, RibbonLanes, U256};

use crate::csv::{Kind, RowBuilder};
use crate::env::{RunMeta, SetupMode};
use crate::error::BenchError;
use crate::workload::key_bytes;

/// Probes verified above (and below) a found boundary.
pub const WINDOW: u32 = 6;
/// Bracket-moving rounds before the search gives up on stability.
pub const MAX_ROUNDS: u32 = 12;
/// The paper's lane grid (09 section 7: 33 and 66 are the lane counts of the shipped shapes).
pub const LANES: [u32; 8] = [1, 2, 4, 8, 16, 33, 66, 128];

/// Which placement layout a run uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Variant {
    /// `Single`: the `L = 1` reference.
    Single,
    /// Construction 2, the server's choice.
    Any,
    /// A public keyed hash picks the lane, no bump.
    Hash,
}

impl Variant {
    /// The `policy` column: `single`, `any-lane` or `hash-lane`.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Single => "single",
            Self::Any => "any-lane",
            Self::Hash => "hash-lane",
        }
    }

    /// Parse `any-lane`, `hash-lane` (or `single`).
    ///
    /// # Errors
    /// [`BenchError::InvalidArgs`] for another name.
    pub fn parse(s: &str) -> Result<Self, BenchError> {
        match s {
            "any-lane" | "anylane" => Ok(Self::Any),
            "hash-lane" | "hashlane" => Ok(Self::Hash),
            "single" => Ok(Self::Single),
            other => Err(BenchError::InvalidArgs {
                what: format!("unknown placement variant `{other}` (any-lane, hash-lane)"),
            }),
        }
    }
}

/// The parameters of one study run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Study {
    /// Keys.
    pub m: u64,
    /// Ribbon band width (32, 64, 128 or 256).
    pub beta: u32,
    /// The any-lane window.
    pub eta: u32,
}

/// One `(variant, L, seed)` job.
#[derive(Clone, Copy, Debug)]
pub struct Job {
    /// Layout.
    pub variant: Variant,
    /// Lane count.
    pub lanes: u32,
    /// Placement seed.
    pub seed: u64,
}

/// One finished job.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Outcome {
    /// The job.
    pub variant: Variant,
    /// Lanes asked for.
    pub lanes_requested: u32,
    /// Lanes opened.
    pub lanes_used: u32,
    /// The seed.
    pub seed: u64,
    /// The smallest rho found.
    pub rho: u32,
    /// `lanes_used * rho / m`.
    pub expansion: f64,
    /// Distinct oracle evaluations.
    pub evals: u32,
    /// Window failures that moved the bracket.
    pub repairs: u32,
    /// Both windows passed within [`MAX_ROUNDS`].
    pub stable: bool,
    /// Mean elimination steps per key.
    pub steps_per_key: f64,
    /// Fill of the last lane.
    pub last_lane_fill: f64,
    /// Largest lane load `keys / rho`.
    pub max_lane_load: f64,
    /// Smallest lane load.
    pub min_lane_load: f64,
    /// Wall-clock seconds.
    pub wall_s: f64,
}

/// What a robust search found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Search {
    /// The smallest feasible rho found.
    pub rho: u32,
    /// Distinct oracle evaluations.
    pub evals: u32,
    /// Window failures that moved the bracket.
    pub repairs: u32,
    /// Both windows passed within [`MAX_ROUNDS`].
    pub stable: bool,
}

fn grow(p: u32) -> u32 {
    // +1 percent; f64 is exact for every rho of this study (below 2^31).
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let g = (f64::from(p) * 1.01).ceil() as u32;
    g.max(p.saturating_add(1))
}

/// The robust smallest-feasible search (module docs). `lo` is a value known to be infeasible (never probed),
/// `hi0` a first guess at a feasible one.
///
/// # Errors
/// The oracle's errors; [`BenchError::Invariant`] if no feasible rho is found after 200 growth steps.
pub fn robust_min(
    lo: u32,
    hi0: u32,
    mut feasible: impl FnMut(u32) -> Result<bool, BenchError>,
) -> Result<Search, BenchError> {
    let mut memo: HashMap<u32, bool> = HashMap::new();
    let mut evals = 0u32;
    let mut probe = |rho: u32| -> Result<bool, BenchError> {
        if let Some(&v) = memo.get(&rho) {
            return Ok(v);
        }
        let v = feasible(rho)?;
        memo.insert(rho, v);
        evals += 1;
        Ok(v)
    };
    let grow_until_feasible =
        |start: u32, probe: &mut dyn FnMut(u32) -> Result<bool, BenchError>| {
            let mut p = start;
            for _ in 0..200 {
                if probe(p)? {
                    return Ok(p);
                }
                p = grow(p);
            }
            Err(BenchError::Invariant {
                what: format!("expand: no feasible rho found up to {p}"),
            })
        };

    let mut lo = lo;
    let mut hi = grow_until_feasible(hi0.max(lo + 1), &mut probe)?;
    let mut repairs = 0u32;
    let mut stable = false;
    for _ in 0..MAX_ROUNDS {
        while hi - lo > 1 {
            let mid = lo + (hi - lo) / 2;
            if probe(mid)? {
                hi = mid;
            } else {
                lo = mid;
            }
        }
        let r = hi;
        let stride = (r / 2000).max(1);
        let mut failed = None;
        for k in 1..=WINDOW {
            let p = r + k * stride;
            if !probe(p)? {
                failed = Some(p);
                break;
            }
        }
        if let Some(p) = failed {
            repairs += 1;
            lo = p;
            hi = grow_until_feasible(grow(p), &mut probe)?;
            continue;
        }
        let mut better = None;
        for k in 1..=WINDOW {
            let d = k * stride;
            if r <= lo + d {
                break;
            }
            if probe(r - d)? {
                better = Some(r - d);
            }
        }
        if let Some(p) = better {
            repairs += 1;
            hi = p;
            continue;
        }
        stable = true;
        break;
    }
    Ok(Search {
        rho: hi,
        evals,
        repairs,
        stable,
    })
}

fn core_err(what: &str, e: &keyword_pir_core::Error) -> BenchError {
    BenchError::core(what, e)
}

fn saturating_u32(x: u64) -> u32 {
    u32::try_from(x).unwrap_or(u32::MAX)
}

/// The key hashing and placement of one study seed over the structure `RibbonLanes<W>`.
struct Run<W: BandWord> {
    s: RibbonLanes<W>,
    pp: <RibbonLanes<W> as LaneStructure>::Public,
    policy: PlacementPolicy,
    variant: Variant,
    lanes: u32,
    m: u64,
}

impl<W: BandWord> Run<W> {
    fn new(job: &Job, study: &Study) -> Self {
        let s = RibbonLanes::<W>::new();
        let pp = s.derive_public(&Seed::from_u64(job.seed));
        let policy = match job.variant {
            Variant::Single => PlacementPolicy::Single,
            Variant::Any => PlacementPolicy::AnyLane {
                eta: study.eta,
                l0: 0,
            },
            Variant::Hash => PlacementPolicy::HashLane { lanes: job.lanes },
        };
        Self {
            s,
            pp,
            policy,
            variant: job.variant,
            lanes: job.lanes,
            m: study.m,
        }
    }

    /// Place `m` keys at `rho`; `None` as soon as the run is infeasible (an unplaced key, or more than `L`
    /// lanes opened), else the finished placement.
    fn place(&self, rho: u32) -> Result<Option<Placement>, BenchError> {
        let max_lanes = saturating_u32(self.m).saturating_add(1).max(self.lanes);
        let mut placer = Placer::new(&self.s, self.policy, rho, max_lanes)
            .map_err(|e| core_err("Placer::new", &e))?;
        for i in 0..self.m {
            let key = key_bytes(i);
            let item = self.s.item(&self.pp, rho, &key);
            let lane = if self.variant == Variant::Hash {
                self.s.lane_hash(&self.pp, &key, self.lanes)
            } else {
                0
            };
            let offer = placer
                .offer(&self.s, &item, saturating_u32(i), lane)
                .map_err(|e| core_err("Placer::offer", &e))?;
            let over = match offer {
                Offer::Unplaced { .. } => true,
                Offer::Placed { .. } => {
                    self.variant == Variant::Any && placer.lane_count() > self.lanes
                }
            };
            if over {
                return Ok(None);
            }
        }
        Ok(Some(placer.finish()))
    }

    /// Keys per hash lane (independent of rho).
    fn hash_loads(&self) -> Vec<u64> {
        let mut loads = vec![0u64; self.lanes as usize];
        for i in 0..self.m {
            let l = self.s.lane_hash(&self.pp, &key_bytes(i), self.lanes) as usize;
            if let Some(x) = loads.get_mut(l) {
                *x += 1;
            }
        }
        loads
    }

    fn outcome(&self, job: &Job, beta: u32) -> Result<Outcome, BenchError> {
        let t0 = std::time::Instant::now();
        let l = u64::from(self.lanes);
        let per_lane = match self.variant {
            Variant::Hash => self.hash_loads().into_iter().max().unwrap_or(0),
            _ => self.m.div_ceil(l),
        };
        let lo = saturating_u32(per_lane.max(u64::from(beta)) - 1);
        // 1 / 0.97 of the per-lane load as the first guess (f64 is exact for these magnitudes).
        #[allow(
            clippy::cast_precision_loss,
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss
        )]
        let hi0 = ((per_lane as f64 / 0.97).ceil() as u32).max(beta);
        let search = robust_min(lo, hi0, |rho| Ok(self.place(rho)?.is_some()))?;
        let placement = self
            .place(search.rho)?
            .ok_or_else(|| BenchError::Invariant {
                what: "expand: the chosen rho is infeasible on re-run".into(),
            })?;
        let wall_s = t0.elapsed().as_secs_f64();
        let rho = search.rho;
        let lanes_used = saturating_u32(placement.lanes.len() as u64);
        #[allow(clippy::cast_precision_loss)]
        let loads: Vec<f64> = placement
            .lanes
            .iter()
            .map(|x| x.len() as f64 / f64::from(rho))
            .collect();
        let max = loads.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        let min = loads.iter().copied().fold(f64::INFINITY, f64::min);
        #[allow(clippy::cast_precision_loss)]
        let (expansion, steps) = (
            f64::from(lanes_used) * f64::from(rho) / self.m as f64,
            placement.stats.accepted_steps as f64 / self.m as f64,
        );
        Ok(Outcome {
            variant: job.variant,
            lanes_requested: job.lanes,
            lanes_used,
            seed: job.seed,
            rho,
            expansion,
            evals: search.evals,
            repairs: search.repairs,
            stable: search.stable,
            steps_per_key: steps,
            last_lane_fill: loads.last().copied().unwrap_or(0.0),
            max_lane_load: max,
            min_lane_load: min,
            wall_s,
        })
    }
}

/// Run one job at the concrete band word `study.beta` selects.
///
/// # Errors
/// [`BenchError::InvalidArgs`] for an unsupported `beta`, `m == 0` or `L == 0`; otherwise the search and
/// placement errors.
pub fn run_job(job: &Job, study: &Study) -> Result<Outcome, BenchError> {
    if study.m == 0 || job.lanes == 0 || study.eta == 0 {
        return Err(BenchError::InvalidArgs {
            what: "expand: m, L and eta must be at least 1".into(),
        });
    }
    match study.beta {
        32 => Run::<u32>::new(job, study).outcome(job, study.beta),
        64 => Run::<u64>::new(job, study).outcome(job, study.beta),
        128 => Run::<u128>::new(job, study).outcome(job, study.beta),
        256 => Run::<U256>::new(job, study).outcome(job, study.beta),
        other => Err(BenchError::InvalidArgs {
            what: format!("unsupported beta {other} (must be 32, 64, 128 or 256)"),
        }),
    }
}

/// The job list for `lanes` x `seeds`: `single` once at `L = 1` (D70), `any-lane` and `hash-lane` at every `L`
/// that the `variants` ask for.
#[must_use]
pub fn jobs_for(lanes: &[u32], seeds: &[u64], variants: &[Variant]) -> Vec<Job> {
    let mut out = Vec::new();
    for &seed in seeds {
        for &l in lanes {
            if l == 1 {
                out.push(Job {
                    variant: Variant::Single,
                    lanes: 1,
                    seed,
                });
            }
            for &v in variants {
                if v != Variant::Single {
                    out.push(Job {
                        variant: v,
                        lanes: l,
                        seed,
                    });
                }
            }
        }
    }
    out
}

/// Run every job, `jobs`-way parallel over a shared queue, returning the outcomes in job order.
///
/// # Errors
/// The first job error, in job order.
pub fn run(list: &[Job], study: &Study, jobs: u32) -> Result<Vec<Outcome>, BenchError> {
    let n = list.len();
    let next = AtomicUsize::new(0);
    let slots: Mutex<Vec<Option<Result<Outcome, BenchError>>>> =
        Mutex::new((0..n).map(|_| None).collect());
    // Heaviest first (large L), so the tail is short.
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by_key(|&i| std::cmp::Reverse(list[i].lanes));
    let workers = (jobs.max(1) as usize).min(n.max(1));
    std::thread::scope(|s| {
        for _ in 0..workers {
            s.spawn(|| {
                loop {
                    let k = next.fetch_add(1, Ordering::Relaxed);
                    if k >= n {
                        break;
                    }
                    let i = order[k];
                    let r = run_job(&list[i], study);
                    if let Ok(o) = &r {
                        eprintln!(
                            "expand: {} L={} seed={} -> rho={} e={:.6}",
                            o.variant.name(),
                            o.lanes_requested,
                            o.seed,
                            o.rho,
                            o.expansion
                        );
                    }
                    if let Ok(mut g) = slots.lock() {
                        g[i] = Some(r);
                    }
                }
            });
        }
    });
    let slots = slots.into_inner().map_err(|_| BenchError::Invariant {
        what: "expand: a worker panicked".into(),
    })?;
    slots
        .into_iter()
        .map(|r| {
            r.unwrap_or_else(|| {
                Err(BenchError::Invariant {
                    what: "expand: a job did not run".into(),
                })
            })
        })
        .collect()
}

/// The `expansion.csv` row of an outcome.
///
/// # Errors
/// [`BenchError::Schema`] / [`BenchError::CsvField`] from the row.
pub fn row_of(
    o: &Outcome,
    study: &Study,
    jobs: u32,
    meta: &RunMeta,
    r: &ResolvedRecipe,
    table: &str,
) -> Result<RowBuilder, BenchError> {
    let mut row = RowBuilder::new(Kind::Bench(Bench::Expansion));
    let variant = format!("{}@L{}", o.variant.name(), o.lanes_requested);
    row.set("bench", "expansion")?;
    row.set("recipe", r.base_id())?;
    row.set("variant", variant)?;
    row.set("config", r.hash().short())?;
    row.set("schema", Kind::Bench(Bench::Expansion).schema_id())?;
    row.set("table", table)?;
    row.set("run_id", &meta.run_id)?;
    row.set("git_commit", &meta.git_commit)?;
    row.set("machine", &meta.machine)?;
    row.set("rustc", &meta.rustc)?;
    row.set("rustflags", &meta.rustflags)?;
    row.set("target_features", &meta.target_features)?;
    row.set("setup_mode", SetupMode::None)?;
    row.set("profile", r.profile.as_str())?;
    row.set("path", "typed")?;
    row.set("insecure", 0)?;
    row.set("policy", o.variant.name())?;
    row.set("m", study.m)?;
    row.set("beta", study.beta)?;
    row.set("eta", study.eta)?;
    row.set("lanes_requested", o.lanes_requested)?;
    row.set("lanes_used", o.lanes_used)?;
    row.set("seed", o.seed)?;
    row.set("rho", o.rho)?;
    row.set("expansion", o.expansion)?;
    row.set("search_evals", o.evals)?;
    row.set("search_repairs", o.repairs)?;
    row.set("search_stable", u8::from(o.stable))?;
    row.set("steps_per_key", o.steps_per_key)?;
    row.set("last_lane_fill", o.last_lane_fill)?;
    row.set("max_lane_load", o.max_lane_load)?;
    row.set("min_lane_load", o.min_lane_load)?;
    row.set("wall_s", o.wall_s)?;
    row.set("jobs", jobs)?;
    Ok(row)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn robust_min_finds_the_threshold_of_a_monotone_oracle() {
        let s = robust_min(99, 200, |r| Ok(r >= 1234)).unwrap();
        assert_eq!(s.rho, 1234);
        assert!(s.stable);
        assert_eq!(s.repairs, 0);
    }

    #[test]
    fn robust_min_survives_a_flaky_boundary() {
        // Feasible from 1000 except an infeasible island at 1003..1100: the window above the first boundary
        // catches it.
        let oracle = |r: u32| Ok(r >= 1000 && !(1003..1100).contains(&r));
        let s = robust_min(99, 5000, oracle).unwrap();
        assert!(s.stable);
        let stride = (s.rho / 2000).max(1);
        for k in 0..=WINDOW {
            assert!(oracle(s.rho + k * stride).unwrap());
        }
    }

    #[test]
    fn robust_min_moves_down_when_a_lower_value_is_feasible() {
        let oracle = |r: u32| Ok(r >= 1000 || r == 996);
        let s = robust_min(99, 5000, oracle).unwrap();
        assert!(s.rho <= 996 || s.rho == 1000);
        assert!(s.stable);
    }

    #[test]
    fn single_is_scheduled_only_at_one_lane() {
        let j = jobs_for(&[1, 2], &[1, 2], &[Variant::Any, Variant::Hash]);
        assert_eq!(j.iter().filter(|j| j.variant == Variant::Single).count(), 2);
        assert_eq!(j.len(), 2 * (3 + 2));
        let only_any = jobs_for(&[1, 4], &[1], &[Variant::Any]);
        assert_eq!(only_any.len(), 3);
    }

    const STUDY: Study = Study {
        m: 6000,
        beta: 64,
        eta: 4,
    };

    fn job(v: Variant, l: u32, seed: u64) -> Job {
        Job {
            variant: v,
            lanes: l,
            seed,
        }
    }

    #[test]
    fn every_key_is_placed_at_the_reported_rho() {
        for (v, l) in [(Variant::Any, 4), (Variant::Hash, 4), (Variant::Single, 1)] {
            let j = job(v, l, 1);
            let o = run_job(&j, &STUDY).unwrap();
            let run = Run::<u64>::new(&j, &STUDY);
            let p = run.place(o.rho).unwrap().expect("feasible");
            assert_eq!(p.stats.placed, STUDY.m);
            assert_eq!(p.stats.unplaced, 0);
            let total: usize = p.lanes.iter().map(Vec::len).sum();
            assert_eq!(total as u64, STUDY.m);
            assert!(p.lanes.len() as u32 <= l);
            let e = f64::from(o.lanes_used) * f64::from(o.rho) / STUDY.m as f64;
            assert!((e - o.expansion).abs() < 1e-12);
        }
    }

    #[test]
    fn one_row_less_is_infeasible_and_the_search_is_deterministic() {
        for (v, l) in [(Variant::Any, 4), (Variant::Hash, 4)] {
            let j = job(v, l, 2);
            let a = run_job(&j, &STUDY).unwrap();
            let b = run_job(&j, &STUDY).unwrap();
            assert_eq!(
                (a.rho, a.evals, a.expansion.to_bits()),
                (b.rho, b.evals, b.expansion.to_bits())
            );
            let run = Run::<u64>::new(&j, &STUDY);
            assert!(run.place(a.rho - 1).unwrap().is_none());
        }
    }

    #[test]
    fn single_equals_any_and_hash_at_one_lane() {
        let s = run_job(&job(Variant::Single, 1, 3), &STUDY).unwrap();
        let a = run_job(&job(Variant::Any, 1, 3), &STUDY).unwrap();
        let h = run_job(&job(Variant::Hash, 1, 3), &STUDY).unwrap();
        assert_eq!((s.rho, a.rho), (a.rho, h.rho));
    }

    #[test]
    fn run_preserves_job_order_and_the_jobs_flag_changes_nothing() {
        let list = jobs_for(&[1, 2], &[1], &[Variant::Any, Variant::Hash]);
        let seq = run(&list, &STUDY, 1).unwrap();
        let par = run(&list, &STUDY, 3).unwrap();
        let rho = |o: &[Outcome]| o.iter().map(|x| x.rho).collect::<Vec<_>>();
        assert_eq!(rho(&seq), rho(&par));
        assert_eq!(seq[0].variant, Variant::Single);
        assert_eq!(seq.len(), list.len());
    }

    #[test]
    fn unsupported_inputs_are_refused() {
        let j = job(Variant::Any, 2, 1);
        assert!(run_job(&j, &Study { beta: 100, ..STUDY }).is_err());
        assert!(run_job(&j, &Study { m: 0, ..STUDY }).is_err());
        assert!(Variant::parse("bogus").is_err());
    }
}

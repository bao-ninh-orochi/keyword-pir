// PORTED-FROM: LanePIR crates/lanepir-ribbon/src/placement.rs @ 13b6a5a4cc3f17970893baf998638be9bd0509ad (Apache-2.0)
// Changed: generic over `LaneStructure` instead of `Band<W>`/`Lane<W>`; the offer takes `(s, item, id, public_lane)` and no `shape` check (D80); `Policy` becomes `PlacementPolicy` with `AnyLane{eta, l0}`, a separate `Single` variant and `RhoPolicy`; the placer keeps the accepted ids itself (lanes hold no key list or statistics, D80 (4)); `RibbonError` variants map to core `Error` (`LaneLimit` to `TooLarge`, public lane to `IndexOutOfRange`); `Placement` has no per-lane statistics; statistics, window semantics and offer outcomes are unchanged; `Placer::with_limits` checks the lanes' memory (`LaneStructure::lane_words`) against `Limits` before every lane is allocated, and `Placer::new` is `with_limits` under `Limits::DEFAULT`.

//! The multi-lane [`Placer`] and its policies (D61).
//!
//! A placement policy decides, key by key, which lane an item is offered to and in what order.
//! `AnyLane` is the any-lane Ribbon placement (paper Fig. 6; LanePIR's Construction 2): newest first over the `eta` newest lane positions
//! (a full lane inside that window is skipped without a test), opening a new lane when none
//! accepts. `FirstFit`, `HashLane` and `Single` are the comparison arms.
//!
//! Design notes carried over from the source:
//!
//! - **Placement sees an item only.** [`Placer::offer`] takes an `&S::Item` and an id; there is
//!   no parameter for a fingerprint or a payload, so "placement never reads a fingerprint"
//!   (proof of Prop. 5, claim 1) is a signature fact.
//! - **A full lane is skipped without a test.** Every loop checks `is_full` before `try_insert`;
//!   a full lane only adds to `full_skips`, never to `walks`. This is the "at most `eta` tests per
//!   key" half of the any-lane bound.
//! - **`tests_total` is the paper's "lanes tested per key".** `walks` counts lanes actually tried;
//!   `tests_total` adds the one unconditional insert into a freshly opened lane, matching the
//!   original placement simulation. `tests_hist` grows on demand.
//! - **Opening a lane cannot fail.** A fresh lane is empty, so its first offer is accepted; if it
//!   is not, that is a bug in the structure and is reported as [`Error::Invariant`].
use super::structure::{Insertion, LaneStructure};
use crate::cells::Limits;
use crate::error::{Error, Result};

/// Which lane a key goes to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlacementPolicy {
    /// The server picks: offer the key to the `eta` newest lane positions, newest first, skipping
    /// full lanes inside that window; open a lane if none accepts; start with `l0` empty lanes.
    /// Decode tests every lane (D80 (1)).
    AnyLane {
        /// Test depth: the window of newest lanes.
        eta: u32,
        /// Initial lanes.
        l0: u32,
    },
    /// The lane is a public hash of the key: one attempt at the lane `lane_hash` named.
    HashLane {
        /// Number of lanes.
        lanes: u32,
    },
    /// Ascending over the lanes; `cap = Some(l)` pre-opens exactly `l` lanes (a rejected key is
    /// unplaced), `None` opens lanes on demand.
    FirstFit {
        /// Lane cap, or `None` to open lanes on demand.
        cap: Option<u32>,
    },
    /// Plain Ribbon: one lane, tried on every offer. Behaves like `FirstFit { cap: Some(1) }`.
    Single,
}

/// How rho is chosen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum RhoPolicy {
    /// A given rho.
    Explicit(u32),
    /// `fit_square` with the given fill.
    FitSquare {
        /// Target fill of a lane.
        fill: f64,
    },
    /// `target_load_no_bump`.
    TargetLoadNoBump {
        /// Target load.
        load: f64,
        /// Growth step per retry.
        step: f64,
        /// Maximum retries.
        max_retries: u32,
    },
}

impl RhoPolicy {
    /// Reject a setting that can never work: `fill` outside `(0, 1]` (or NaN), `load` outside `(0, 1]`, or a `step`
    /// that is not positive and finite. These are the conditions `fit_square` and `target_load_no_bump` check at fit
    /// time, raised here at construction as [`Error::InvalidParams`] so no plan ever reports a nonsense shape.
    /// `Explicit` needs the structure's minimum row count and is checked by the caller.
    ///
    /// # Errors
    /// [`Error::InvalidParams`] as above.
    pub fn validate(&self) -> Result<()> {
        match *self {
            RhoPolicy::FitSquare { fill } if !(fill > 0.0 && fill <= 1.0) => {
                Err(Error::invalid("fit_square needs a fill in (0, 1]"))
            }
            RhoPolicy::TargetLoadNoBump { load, step, .. }
                if !(load > 0.0 && load <= 1.0 && step > 0.0 && step.is_finite()) =>
            {
                Err(Error::invalid(
                    "target_load needs a load in (0, 1] and a positive finite step",
                ))
            }
            _ => Ok(()),
        }
    }
}

/// Result of offering one key to the placer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Offer {
    /// The key was placed.
    Placed {
        /// The lane.
        lane: u32,
        /// Existing lanes tested for this key (excludes the insert into a freshly opened lane).
        walks: u32,
        /// Full lanes skipped without a test.
        skips: u32,
        /// True if the key opened a new lane.
        opened: bool,
    },
    /// No lane accepted the key (capped policies and `HashLane` only).
    Unplaced {
        /// Existing lanes tested.
        walks: u32,
        /// Full lanes skipped without a test.
        skips: u32,
    },
}

/// Placement statistics.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PlacementStats {
    /// Keys offered.
    pub keys: u64,
    /// Keys placed.
    pub placed: u64,
    /// Keys unplaced.
    pub unplaced: u64,
    /// Lane tests (insert attempts against existing lanes) in total.
    pub walks: u64,
    /// Full lanes skipped without a test.
    pub full_skips: u64,
    /// Lanes opened after construction (pre-opened lanes are not counted).
    pub lanes_opened: u64,
    /// `sum over keys of (walks + opened)`: the "Tests" column of the paper's placement table.
    pub tests_total: u64,
    /// `tests_hist[t]` = keys that needed `t` tests (`walks + opened`); grown on demand.
    pub tests_hist: Vec<u64>,
    /// Most lane tests (`walks`) for one key.
    pub max_walks_per_key: u32,
    /// Elimination steps of accepted insertions.
    pub accepted_steps: u64,
    /// Elimination steps of rejected insertions.
    pub rejected_steps: u64,
    /// Longest accepted insertion.
    pub max_accepted_walk: u64,
    /// Longest rejected insertion.
    pub max_rejected_walk: u64,
}

/// The finished placement: ids per lane in acceptance order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Placement {
    /// Rows per lane.
    pub rho: u32,
    /// Item ids of each lane, in acceptance order.
    pub lanes: Vec<Vec<u32>>,
    /// Statistics.
    pub stats: PlacementStats,
}

/// Places items into lanes. Placement sees an `Item` only: "placement is independent of
/// fingerprints" is a signature fact (proof of Prop. 5).
pub struct Placer<S: LaneStructure> {
    policy: PlacementPolicy,
    rho: u32,
    max_lanes: u32,
    limits: Limits,
    lanes: Vec<S::Lane>,
    ids: Vec<Vec<u32>>,
    stats: PlacementStats,
}

/// Prints the policy, the sizes and the statistics; the lanes and the item ids are not printed.
impl<S: LaneStructure> std::fmt::Debug for Placer<S> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Placer")
            .field("policy", &self.policy)
            .field("rho", &self.rho)
            .field("max_lanes", &self.max_lanes)
            .field("lanes", &self.lanes.len())
            .field("stats", &self.stats)
            .finish_non_exhaustive()
    }
}

fn lane_index(i: usize) -> Result<u32> {
    u32::try_from(i).map_err(|_| Error::invariant("lane index exceeds u32"))
}

/// `lanes` lanes of `rho` rows must fit `limits` (checked, before anything is allocated).
fn check_lane_memory<S: LaneStructure>(s: &S, rho: u32, lanes: u64, limits: &Limits) -> Result<()> {
    let words = lanes.checked_mul(s.lane_words(rho)).unwrap_or(u64::MAX);
    limits.check("lane state", words)
}

impl<S: LaneStructure> Placer<S> {
    /// [`Placer::with_limits`] under [`Limits::DEFAULT`].
    ///
    /// # Errors
    /// As [`Placer::with_limits`].
    pub fn new(s: &S, policy: PlacementPolicy, rho: u32, max_lanes: u32) -> Result<Self> {
        Self::with_limits(s, policy, rho, max_lanes, &Limits::DEFAULT)
    }

    /// Pre-opens the lanes the policy calls for (`l0`, `lanes`, `cap`, or 1 for `Single`). The memory of the lanes
    /// (`s.lane_words(rho)` each) is checked against `limits` before any lane is allocated, here and whenever a
    /// lane is opened later.
    ///
    /// # Errors
    /// - [`Error::InvalidParams`] if `rho` is zero or below `s.min_rows()`, if `AnyLane` has
    ///   `eta == 0`, `HashLane` has no lanes or `FirstFit` has `cap = Some(0)`.
    /// - [`Error::TooLarge`] if the pre-opened lanes exceed `max_lanes`, or if the lanes' memory exceeds
    ///   `limits`.
    pub fn with_limits(
        s: &S,
        policy: PlacementPolicy,
        rho: u32,
        max_lanes: u32,
        limits: &Limits,
    ) -> Result<Self> {
        if rho == 0 {
            return Err(Error::invalid("rho must be positive"));
        }
        if rho < s.min_rows() {
            return Err(Error::invalid(
                "rho is below the structure's minimum number of rows",
            ));
        }
        let initial = match policy {
            PlacementPolicy::AnyLane { eta, l0 } => {
                if eta == 0 {
                    return Err(Error::invalid("AnyLane needs eta >= 1"));
                }
                l0
            }
            PlacementPolicy::HashLane { lanes } => {
                if lanes == 0 {
                    return Err(Error::invalid("HashLane needs at least one lane"));
                }
                lanes
            }
            PlacementPolicy::FirstFit { cap: Some(0) } => {
                return Err(Error::invalid("FirstFit cap must be positive"));
            }
            PlacementPolicy::FirstFit { cap: Some(l) } => l,
            PlacementPolicy::FirstFit { cap: None } => 0,
            PlacementPolicy::Single => 1,
        };
        if initial > max_lanes {
            return Err(Error::TooLarge {
                what: "lane count",
                words: u64::from(initial),
                max: u64::from(max_lanes),
            });
        }
        check_lane_memory(s, rho, u64::from(initial), limits)?;
        let lanes = (0..initial)
            .map(|_| s.new_lane(rho))
            .collect::<Result<Vec<_>>>()?;
        let ids = vec![Vec::new(); lanes.len()];
        Ok(Placer {
            policy,
            rho,
            max_lanes,
            limits: *limits,
            lanes,
            ids,
            stats: PlacementStats::default(),
        })
    }

    /// Calls `try_insert` on lane `idx` and folds the step count into the statistics. Every
    /// candidate-lane attempt of every policy goes through here, so the accounting cannot drift
    /// between policies.
    fn try_lane(&mut self, s: &S, idx: usize, item: &S::Item, id: u32) -> bool {
        match s.try_insert(&mut self.lanes[idx], item, id) {
            Insertion::Accepted { steps } => {
                self.stats.accepted_steps += steps;
                self.stats.max_accepted_walk = self.stats.max_accepted_walk.max(steps);
                self.ids[idx].push(id);
                true
            }
            Insertion::Rejected { steps } => {
                self.stats.rejected_steps += steps;
                self.stats.max_rejected_walk = self.stats.max_rejected_walk.max(steps);
                false
            }
        }
    }

    /// Opens a lane and inserts unconditionally; returns its index.
    fn open_and_insert(&mut self, s: &S, item: &S::Item, id: u32) -> Result<u32> {
        let next = lane_index(self.lanes.len())?;
        if next >= self.max_lanes {
            return Err(Error::TooLarge {
                what: "lane count",
                words: u64::from(next) + 1,
                max: u64::from(self.max_lanes),
            });
        }
        check_lane_memory(s, self.rho, u64::from(next) + 1, &self.limits)?;
        self.lanes.push(s.new_lane(self.rho)?);
        self.ids.push(Vec::new());
        if !self.try_lane(s, self.lanes.len() - 1, item, id) {
            return Err(Error::invariant(
                "a freshly opened, empty lane rejected an item",
            ));
        }
        self.stats.lanes_opened += 1;
        Ok(next)
    }

    fn record_offer(&mut self, offer: &Offer) {
        self.stats.keys += 1;
        let (walks, skips, opened) = match *offer {
            Offer::Placed {
                walks,
                skips,
                opened,
                ..
            } => {
                self.stats.placed += 1;
                (walks, skips, opened)
            }
            Offer::Unplaced { walks, skips } => {
                self.stats.unplaced += 1;
                (walks, skips, false)
            }
        };
        self.stats.walks += u64::from(walks);
        self.stats.full_skips += u64::from(skips);
        let tests_k = walks + u32::from(opened);
        self.stats.tests_total += u64::from(tests_k);
        let idx = usize::try_from(tests_k).unwrap_or(usize::MAX - 1);
        if idx >= self.stats.tests_hist.len() {
            self.stats.tests_hist.resize(idx + 1, 0);
        }
        self.stats.tests_hist[idx] += 1;
        self.stats.max_walks_per_key = self.stats.max_walks_per_key.max(walks);
    }

    /// Newest first over the `eta` newest lane positions; a full lane in the window is skipped
    /// without a test; open a lane when none accepts.
    fn offer_any_lane(&mut self, s: &S, item: &S::Item, id: u32, eta: u32) -> Result<Offer> {
        let l = self.lanes.len();
        let lo = l.saturating_sub(usize::try_from(eta).unwrap_or(usize::MAX));
        let (mut walks, mut skips) = (0u32, 0u32);
        for j in (lo..l).rev() {
            if s.is_full(&self.lanes[j]) {
                skips += 1;
                continue;
            }
            walks += 1;
            if self.try_lane(s, j, item, id) {
                return Ok(Offer::Placed {
                    lane: lane_index(j)?,
                    walks,
                    skips,
                    opened: false,
                });
            }
        }
        let lane = self.open_and_insert(s, item, id)?;
        Ok(Offer::Placed {
            lane,
            walks,
            skips,
            opened: true,
        })
    }

    /// Ascending first fit; a capped policy reports `Unplaced`, an uncapped one opens a lane.
    fn offer_first_fit(&mut self, s: &S, item: &S::Item, id: u32, capped: bool) -> Result<Offer> {
        let (mut walks, mut skips) = (0u32, 0u32);
        for j in 0..self.lanes.len() {
            if s.is_full(&self.lanes[j]) {
                skips += 1;
                continue;
            }
            walks += 1;
            if self.try_lane(s, j, item, id) {
                return Ok(Offer::Placed {
                    lane: lane_index(j)?,
                    walks,
                    skips,
                    opened: false,
                });
            }
        }
        if capped {
            Ok(Offer::Unplaced { walks, skips })
        } else {
            let lane = self.open_and_insert(s, item, id)?;
            Ok(Offer::Placed {
                lane,
                walks,
                skips,
                opened: true,
            })
        }
    }

    /// Exactly one attempt at `public_lane`; no retry, no bump.
    fn offer_hash_lane(
        &mut self,
        s: &S,
        item: &S::Item,
        id: u32,
        public_lane: u32,
        lanes: u32,
    ) -> Result<Offer> {
        if public_lane >= lanes {
            return Err(Error::IndexOutOfRange {
                what: "public lane",
                index: u64::from(public_lane),
                bound: u64::from(lanes),
            });
        }
        let j = usize::try_from(public_lane).map_err(|_| Error::invariant("lane index"))?;
        if s.is_full(&self.lanes[j]) {
            return Ok(Offer::Unplaced { walks: 0, skips: 1 });
        }
        if self.try_lane(s, j, item, id) {
            Ok(Offer::Placed {
                lane: public_lane,
                walks: 1,
                skips: 0,
                opened: false,
            })
        } else {
            Ok(Offer::Unplaced { walks: 1, skips: 0 })
        }
    }

    /// Offer item `id`; `public_lane` is `s.lane_hash(..)` and is read by `HashLane` only (any
    /// value is accepted by the other policies).
    ///
    /// - `AnyLane`: the `eta` newest lane positions, newest first, skipping full lanes; else open
    ///   a lane (a fresh lane always accepts, else [`Error::Invariant`]). Never unplaced.
    /// - `FirstFit { cap }`: ascending over the non-full lanes; `cap = None` opens a lane when
    ///   none accepts, a cap leaves the key unplaced.
    /// - `HashLane`: one attempt at `public_lane`.
    /// - `Single`: as `FirstFit { cap: Some(1) }`: the one lane is retried on every offer.
    ///
    /// # Errors
    /// [`Error::IndexOutOfRange`] (`HashLane`, `public_lane >= lanes`), [`Error::TooLarge`] if the
    /// key would open a lane beyond `max_lanes`, [`Error::Invariant`] if a fresh lane rejects.
    pub fn offer(&mut self, s: &S, item: &S::Item, id: u32, public_lane: u32) -> Result<Offer> {
        let offer = match self.policy {
            PlacementPolicy::AnyLane { eta, .. } => self.offer_any_lane(s, item, id, eta)?,
            PlacementPolicy::FirstFit { cap } => {
                self.offer_first_fit(s, item, id, cap.is_some())?
            }
            PlacementPolicy::Single => self.offer_first_fit(s, item, id, true)?,
            PlacementPolicy::HashLane { lanes } => {
                self.offer_hash_lane(s, item, id, public_lane, lanes)?
            }
        };
        self.record_offer(&offer);
        Ok(offer)
    }

    /// The lanes open now.
    #[must_use]
    pub fn lanes(&self) -> &[S::Lane] {
        &self.lanes
    }

    /// Lanes open now.
    #[must_use]
    pub fn lane_count(&self) -> u32 {
        u32::try_from(self.lanes.len()).unwrap_or(u32::MAX)
    }

    /// Statistics so far.
    #[must_use]
    pub fn stats(&self) -> &PlacementStats {
        &self.stats
    }

    /// This placer's rows per lane.
    #[must_use]
    pub fn rho(&self) -> u32 {
        self.rho
    }

    /// This placer's policy.
    #[must_use]
    pub fn policy(&self) -> PlacementPolicy {
        self.policy
    }

    /// Finish: ids per lane in acceptance order, plus statistics. The lanes (pivot tables) are
    /// dropped.
    #[must_use]
    pub fn finish(self) -> Placement {
        Placement {
            rho: self.rho,
            lanes: self.ids,
            stats: self.stats,
        }
    }
}

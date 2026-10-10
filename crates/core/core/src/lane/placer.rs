use super::structure::{Insertion, LaneStructure};
use crate::error::{Error, Result};

/// Which lane a key goes to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlacementPolicy {
    /// The server picks: offer the key to the `eta` newest non-full lanes, newest first; open a lane if none
    /// accepts; start with `l0` empty lanes. Decode tests every lane.
    AnyLane {
        /// Test depth.
        eta: u32,
        /// Initial lanes.
        l0: u32,
    },
    /// The lane is a public hash of the key: one attempt at `lane_hash % lanes`.
    HashLane {
        /// Number of lanes.
        lanes: u32,
    },
    /// Ascending over the lanes; `cap = Some(l)` pre-opens exactly `l` lanes (a rejected key is unplaced).
    FirstFit {
        /// Lane cap, or `None` to open lanes on demand.
        cap: Option<u32>,
    },
    /// Plain Ribbon: `FirstFit { cap: Some(1) }`.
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

/// Result of offering one key to the placer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Offer {
    /// The key was placed.
    Placed {
        /// The lane.
        lane: u32,
        /// Lanes tested for this key.
        walks: u32,
        /// Full lanes skipped.
        skips: u32,
        /// True if the key opened a new lane.
        opened: bool,
    },
    /// No lane accepted the key (capped policies only).
    Unplaced {
        /// Lanes tested.
        walks: u32,
        /// Full lanes skipped.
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
    /// Lane tests (insert attempts) in total.
    pub walks: u64,
    /// Full lanes skipped.
    pub full_skips: u64,
    /// Lanes opened after construction.
    pub lanes_opened: u64,
    /// Total tests (equals `walks`; kept for the ported report columns).
    pub tests_total: u64,
    /// `tests_hist[t]` = keys that needed `t` tests (last bucket collects the tail).
    pub tests_hist: Vec<u64>,
    /// Most lane tests for one key.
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

const HIST_BUCKETS: usize = 16;

/// Places items into lanes. Placement sees an `Item` only: "placement is independent of fingerprints" is a
/// signature fact (proof of Prop. 4).
pub struct Placer<S: LaneStructure> {
    policy: PlacementPolicy,
    rho: u32,
    max_lanes: u32,
    lanes: Vec<S::Lane>,
    ids: Vec<Vec<u32>>,
    stats: PlacementStats,
}

impl<S: LaneStructure> Placer<S> {
    /// Pre-opens the lanes the policy calls for (`l0`, `lanes`, `cap`, or 1 for `Single`). Errors if they exceed
    /// `max_lanes` or `rho < s.min_rows()`.
    pub fn new(s: &S, policy: PlacementPolicy, rho: u32, max_lanes: u32) -> Result<Self> {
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
                what: "lanes",
                words: u64::from(initial),
                max: u64::from(max_lanes),
            });
        }
        let lanes = (0..initial)
            .map(|_| s.new_lane(rho))
            .collect::<Result<Vec<_>>>()?;
        let ids = vec![Vec::new(); lanes.len()];
        let stats = PlacementStats {
            tests_hist: vec![0; HIST_BUCKETS],
            ..PlacementStats::default()
        };
        Ok(Placer {
            policy,
            rho,
            max_lanes,
            lanes,
            ids,
            stats,
        })
    }

    fn try_lane(&mut self, s: &S, lane: usize, item: &S::Item, id: u32) -> bool {
        self.stats.walks += 1;
        self.stats.tests_total += 1;
        let ins = s.try_insert(&mut self.lanes[lane], item, id);
        match ins {
            Insertion::Accepted { steps } => {
                self.stats.accepted_steps += steps;
                self.stats.max_accepted_walk = self.stats.max_accepted_walk.max(steps);
                self.ids[lane].push(id);
                true
            }
            Insertion::Rejected { steps } => {
                self.stats.rejected_steps += steps;
                self.stats.max_rejected_walk = self.stats.max_rejected_walk.max(steps);
                false
            }
        }
    }

    fn open(&mut self, s: &S, item: &S::Item, id: u32) -> Result<u32> {
        let next = u32::try_from(self.lanes.len())
            .map_err(|_| Error::invariant("lane count exceeds u32"))?;
        if next >= self.max_lanes {
            return Err(Error::Build {
                what: "lane limit reached",
                attempts: 0,
            });
        }
        self.lanes.push(s.new_lane(self.rho)?);
        self.ids.push(Vec::new());
        self.stats.lanes_opened += 1;
        let last = self.lanes.len() - 1;
        if !self.try_lane(s, last, item, id) {
            return Err(Error::invariant("a fresh lane rejected an item"));
        }
        Ok(next)
    }

    fn record(&mut self, offer: Offer, tests: u32) {
        self.stats.keys += 1;
        match offer {
            Offer::Placed { .. } => self.stats.placed += 1,
            Offer::Unplaced { .. } => self.stats.unplaced += 1,
        }
        self.stats.max_walks_per_key = self.stats.max_walks_per_key.max(tests);
        let bucket = (tests as usize).min(HIST_BUCKETS - 1);
        self.stats.tests_hist[bucket] += 1;
    }

    /// Offer item `id`; `public_lane` is `s.lane_hash(..)` and is read by `HashLane` only.
    ///
    /// - `AnyLane`: the `eta` newest non-full lanes, newest first, else open a lane (a fresh lane always accepts,
    ///   else [`Error::Invariant`]).
    /// - `FirstFit { cap }`: ascending over the non-full lanes; `cap = None` opens a lane when none accepts, a cap
    ///   leaves the key unplaced.
    /// - `HashLane`: one attempt at `public_lane % lanes`.
    pub fn offer(&mut self, s: &S, item: &S::Item, id: u32, public_lane: u32) -> Result<Offer> {
        let (mut walks, mut skips) = (0u32, 0u32);
        let offer = match self.policy {
            PlacementPolicy::AnyLane { eta, .. } => {
                let mut found = None;
                for lane in (0..self.lanes.len()).rev() {
                    if walks >= eta {
                        break;
                    }
                    if s.is_full(&self.lanes[lane]) {
                        skips += 1;
                        continue;
                    }
                    walks += 1;
                    if self.try_lane(s, lane, item, id) {
                        found = Some(lane);
                        break;
                    }
                }
                self.stats.full_skips += u64::from(skips);
                match found {
                    Some(l) => Offer::Placed {
                        lane: u32::try_from(l)
                            .map_err(|_| Error::invariant("lane index exceeds u32"))?,
                        walks,
                        skips,
                        opened: false,
                    },
                    None => {
                        let lane = self.open(s, item, id)?;
                        walks += 1;
                        Offer::Placed {
                            lane,
                            walks,
                            skips,
                            opened: true,
                        }
                    }
                }
            }
            PlacementPolicy::HashLane { lanes } => {
                let lane = (public_lane % lanes) as usize;
                walks = 1;
                if self.try_lane(s, lane, item, id) {
                    Offer::Placed {
                        lane: public_lane % lanes,
                        walks,
                        skips,
                        opened: false,
                    }
                } else {
                    Offer::Unplaced { walks, skips }
                }
            }
            PlacementPolicy::FirstFit { .. } | PlacementPolicy::Single => {
                let mut found = None;
                for lane in 0..self.lanes.len() {
                    if s.is_full(&self.lanes[lane]) {
                        skips += 1;
                        continue;
                    }
                    walks += 1;
                    if self.try_lane(s, lane, item, id) {
                        found = Some(lane);
                        break;
                    }
                }
                self.stats.full_skips += u64::from(skips);
                match (found, self.policy) {
                    (Some(l), _) => Offer::Placed {
                        lane: u32::try_from(l)
                            .map_err(|_| Error::invariant("lane index exceeds u32"))?,
                        walks,
                        skips,
                        opened: false,
                    },
                    (None, PlacementPolicy::FirstFit { cap: None }) => {
                        let lane = self.open(s, item, id)?;
                        walks += 1;
                        Offer::Placed {
                            lane,
                            walks,
                            skips,
                            opened: true,
                        }
                    }
                    (None, _) => Offer::Unplaced { walks, skips },
                }
            }
        };
        self.record(offer, walks);
        Ok(offer)
    }

    /// Lanes open now.
    pub fn lane_count(&self) -> u32 {
        u32::try_from(self.lanes.len()).unwrap_or(u32::MAX)
    }

    /// Statistics so far.
    pub fn stats(&self) -> &PlacementStats {
        &self.stats
    }

    /// Finish: ids per lane in acceptance order, plus statistics.
    pub fn finish(self) -> Placement {
        Placement {
            rho: self.rho,
            lanes: self.ids,
            stats: self.stats,
        }
    }
}

//! `LanePlacement::encode`: one placement at the chosen rho (the fit's placement is reused, #35/#110), the
//! allocation limit is checked before any lane is allocated (#37, #56), and the structure's `check_public` hook is
//! applied on every client path (#55). A counting wrapper around the toy Ribbon lane observes the placer runs.
#![allow(clippy::err_expect)]
mod support;
use keyword_pir_compose::*;
use keyword_pir_core::lane::{
    Insertion, LaneRecords, LaneStructure, PlacementPolicy, Placer, RhoPolicy,
};
use keyword_pir_core::*;
use keyword_pir_testkit::toys::*;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use support::*;

/// The toy Ribbon lane with a record of how often each rho was placed (`try_insert` of id 0 happens once per
/// placer run) and a strict `check_public`.
#[derive(Clone)]
struct Probe {
    inner: ToyRibbonLane,
    beta: u32,
    runs: Arc<Mutex<HashMap<u32, u32>>>,
}

impl Probe {
    fn new(beta: u32) -> Self {
        Probe {
            inner: ToyRibbonLane::new().with_beta(beta),
            beta,
            runs: Arc::default(),
        }
    }
    fn runs_at(&self, rho: u32) -> u32 {
        self.runs.lock().unwrap().get(&rho).copied().unwrap_or(0)
    }
}

impl LaneStructure for Probe {
    type Public = RibPublic;
    type Item = RBand;
    type Lane = (u32, RLane);

    fn name(&self) -> String {
        "probe".into()
    }
    fn derive_public(&self, seed: &Seed) -> RibPublic {
        self.inner.derive_public(seed)
    }
    fn min_rows(&self) -> u32 {
        self.inner.min_rows()
    }
    fn item(&self, pp: &RibPublic, rho: u32, key: &[u8]) -> RBand {
        self.inner.item(pp, rho, key)
    }
    fn query_of(&self, item: &RBand) -> QueryVector {
        self.inner.query_of(item)
    }
    fn lane_hash(&self, pp: &RibPublic, key: &[u8], lanes: u32) -> u32 {
        self.inner.lane_hash(pp, key, lanes)
    }
    fn new_lane(&self, rho: u32) -> Result<Self::Lane> {
        Ok((rho, self.inner.new_lane(rho)?))
    }
    fn try_insert(&self, lane: &mut Self::Lane, item: &RBand, id: u32) -> Insertion {
        if id == 0 {
            *self.runs.lock().unwrap().entry(lane.0).or_default() += 1;
        }
        self.inner.try_insert(&mut lane.1, item, id)
    }
    fn is_full(&self, lane: &Self::Lane) -> bool {
        self.inner.is_full(&lane.1)
    }
    fn solve(
        &self,
        pp: &RibPublic,
        rho: u32,
        items: &[RBand],
        recs: &dyn LaneRecords,
        seed: &Seed,
    ) -> Result<Vec<u16>> {
        self.inner.solve(pp, rho, items, recs, seed)
    }
    fn check_public(&self, pp: &RibPublic) -> bool {
        pp.beta == self.beta
    }
}

fn codec() -> PayloadCodec {
    PayloadCodec::new(64, 16, PlainSpace::pow2(8).unwrap()).unwrap()
}

fn metric(e: &LinearEncoded<LanePlacement<Probe>>, name: &str) -> f64 {
    e.report
        .metrics
        .iter()
        .find(|m| m.0 == name)
        .map_or(f64::NAN, |m| m.1)
}

#[test]
fn encode_places_once_at_the_chosen_rho() {
    let kv = store(900, "reuse");
    for (name, rho, policy_lanes) in [
        ("fit_square", RhoPolicy::FitSquare { fill: 0.9 }, 0),
        (
            "target_load with bumps",
            RhoPolicy::TargetLoadNoBump {
                load: 0.99,
                step: 0.01,
                max_retries: 60,
            },
            2,
        ),
    ] {
        let probe = Probe::new(32);
        let a = LanePlacement::any_lane(probe.clone(), 3, policy_lanes, rho).unwrap();
        let e = a
            .encode(&kv, &codec(), &mut BuildCtx::new(Seed::from_u64(5)))
            .unwrap();
        assert!(
            metric(&e, "fit_calls") >= 2.0,
            "{name}: the fit tried several rho"
        );
        assert_eq!(
            probe.runs_at(e.public.rho),
            1,
            "{name}: one placement at the chosen rho"
        );
        assert_eq!(metric(&e, "place_reused"), 1.0, "{name}");
    }
    // An explicit rho is placed once and reports no reuse.
    let probe = Probe::new(32);
    let a = LanePlacement::any_lane(probe.clone(), 3, 0, RhoPolicy::Explicit(300)).unwrap();
    let e = a
        .encode(&kv, &codec(), &mut BuildCtx::new(Seed::from_u64(5)))
        .unwrap();
    assert_eq!((probe.runs_at(300), metric(&e, "place_reused")), (1, 0.0));
}

#[test]
fn a_huge_rho_is_too_large_before_any_lane_is_allocated() {
    let kv = store(10, "big");
    let ctx = || BuildCtx::new(Seed::from_u64(1));
    let probe = Probe::new(32);
    for rho in [
        RhoPolicy::Explicit(u32::MAX),
        // load 1e-9 saturates the first candidate to u32::MAX
        RhoPolicy::TargetLoadNoBump {
            load: 1e-9,
            step: 0.1,
            max_retries: 2,
        },
    ] {
        let a = LanePlacement::any_lane(probe.clone(), 4, 4096, rho).unwrap();
        let e = a.encode(&kv, &codec(), &mut ctx()).err().unwrap();
        assert_eq!(e.kind(), ErrorKind::TooLarge, "{rho:?}: {e:?}");
        assert_eq!(probe.runs_at(u32::MAX), 0, "no lane was opened");
    }
    // A limit set on the context is the one that applies.
    let a = LanePlacement::any_lane(probe, 2, 0, RhoPolicy::Explicit(5000)).unwrap();
    let e = a
        .encode(
            &kv,
            &codec(),
            &mut ctx().with_limits(Limits {
                max_buffer_words: 4999,
            }),
        )
        .err()
        .unwrap();
    assert!(
        matches!(
            e,
            Error::TooLarge {
                what: "lane state",
                ..
            }
        ),
        "{e:?}"
    );
}

#[test]
fn the_placer_refuses_lanes_beyond_the_limit_before_allocating() {
    // The repro of #37 on a structure whose lane is one word per row: 4096 lanes of u32::MAX rows.
    let s = ToyRibbonLane::new();
    let policy = PlacementPolicy::AnyLane { eta: 4, l0: 4096 };
    let e = Placer::new(&s, policy, u32::MAX, u32::MAX).err().unwrap();
    assert_eq!(e.kind(), ErrorKind::TooLarge, "{e:?}");
    // A lane opened later is checked too: room for exactly two lanes of 40 rows.
    let lim = Limits {
        max_buffer_words: 80,
    };
    let mut p = Placer::with_limits(
        &s,
        PlacementPolicy::AnyLane { eta: 1, l0: 1 },
        40,
        100,
        &lim,
    )
    .unwrap();
    let pp = s.derive_public(&Seed::from_u64(1));
    let mut got = Ok(());
    for i in 0u32..400 {
        let it = s.item(&pp, 40, &i.to_le_bytes());
        if let Err(e) = p.offer(&s, &it, i, 0) {
            got = Err(e);
            break;
        }
    }
    let e = got.err().expect("a third lane is needed within 400 keys");
    assert!(
        matches!(
            e,
            Error::TooLarge {
                what: "lane state",
                words: 120,
                max: 80
            }
        ),
        "{e:?}"
    );
    assert_eq!(p.lane_count(), 2);
}

#[test]
fn a_public_of_another_width_gives_none_and_an_out_of_range_query() {
    let probe = Probe::new(32);
    let a = LanePlacement::any_lane(probe, 2, 0, RhoPolicy::FitSquare { fill: 0.9 }).unwrap();
    let kv = store(300, "hook");
    let e = a
        .encode(&kv, &codec(), &mut BuildCtx::new(Seed::from_u64(3)))
        .unwrap();
    let g = a.geometry(&e.public);
    let hit = |pp: &LanePublic<RibPublic>, key: &[u8]| {
        // The answer of the right lane: one row of the stored matrix per lane.
        let x = a.locate(pp, key);
        let y: Vec<u16> = (0..g.lanes)
            .flat_map(|mu| {
                let mut cell = vec![0u16; g.cell_width as usize];
                if let QueryVector::Sparse(rows) = &x {
                    for &(r, c) in rows {
                        let row = e.db.lane(mu).unwrap().row(r as usize).to_vec();
                        for (o, v) in cell.iter_mut().zip(row) {
                            *o = (*o + c * v) & 255;
                        }
                    }
                }
                cell
            })
            .collect();
        (x, a.decode(pp, key, &y))
    };
    let key = keyword_pir_testkit::SyntheticKv::key(7);
    let (_, ok) = hit(&e.public, &key);
    assert_eq!(
        ok.as_deref(),
        Some(&kv_value(&kv, 7)[..]),
        "control: the right pp decodes"
    );
    let mut bad = e.public.clone();
    bad.inner.beta = 16;
    for i in 0..300 {
        let key = keyword_pir_testkit::SyntheticKv::key(i);
        let (x, got) = hit(&bad, &key);
        assert_eq!(x, QueryVector::Unit(u32::MAX), "locate is out of range");
        assert_eq!(got, None, "key {i}");
    }
}

fn kv_value(kv: &keyword_pir_testkit::SyntheticKv, i: usize) -> Vec<u8> {
    kv.value(i)
}

/// #122: the lane matrix check sums what is live at once, in `u32` words (two `u16` elements per word): the payloads
/// (`m * w`), the per-lane solutions and the matrix (`rho * lanes * w` each). A ceiling of exactly that builds; one
/// word less is refused as `lane matrix`.
#[test]
fn the_lane_matrix_limit_is_exact_in_words() {
    let kv = store(100, "words");
    let c = codec();
    let a = LanePlacement::any_lane(Probe::new(32), 2, 0, RhoPolicy::Explicit(300)).unwrap();
    let e = a
        .encode(&kv, &c, &mut BuildCtx::new(Seed::from_u64(5)))
        .unwrap();
    let w = u64::from(c.width());
    let matrix = u64::from(e.public.rho) * u64::from(e.public.lanes) * w;
    let need = (100 * w + 2 * matrix).div_ceil(2);
    let build = |max: u64| {
        a.encode(
            &kv,
            &c,
            &mut BuildCtx::new(Seed::from_u64(5)).with_limits(Limits {
                max_buffer_words: max,
            }),
        )
    };
    assert!(build(need).is_ok());
    let e = build(need - 1).err().expect("one word less is refused");
    assert!(
        matches!(
            e,
            Error::TooLarge {
                what: "lane matrix",
                ..
            }
        ),
        "{e:?}"
    );
}

/// #171: settings that could never work are refused at construction, not at the first `plan` or `encode`.
#[test]
fn construction_refuses_settings_that_could_never_work() {
    let s = ToyRibbonLane::new();
    for fill in [0.0, -1.0, 1.5, f64::NAN] {
        let e = LanePlacement::any_lane(s.clone(), 4, 0, RhoPolicy::FitSquare { fill })
            .err()
            .expect("fill outside (0, 1]");
        assert_eq!(e.kind(), ErrorKind::InvalidParams, "fill {fill}");
    }
    for (load, step) in [
        (0.0, 0.1),
        (1.5, 0.1),
        (f64::NAN, 0.1),
        (0.9, 0.0),
        (0.9, f64::NAN),
        (0.9, f64::INFINITY),
    ] {
        let r = RhoPolicy::TargetLoadNoBump {
            load,
            step,
            max_retries: 4,
        };
        assert_eq!(
            r.validate().err().map(|e| e.kind()),
            Some(ErrorKind::InvalidParams)
        );
        let e = LanePlacement::any_lane(s.clone(), 4, 4, r)
            .err()
            .expect("bad load or step");
        assert_eq!(
            e.kind(),
            ErrorKind::InvalidParams,
            "load {load} step {step}"
        );
    }
    // zero attempts is refused, one is enough
    let a = LanePlacement::any_lane(s, 4, 0, RhoPolicy::FitSquare { fill: 0.9 }).unwrap();
    assert_eq!(
        a.clone().with_max_attempts(0).err().map(|e| e.kind()),
        Some(ErrorKind::InvalidParams)
    );
    assert!(a.with_max_attempts(1).is_ok());
}

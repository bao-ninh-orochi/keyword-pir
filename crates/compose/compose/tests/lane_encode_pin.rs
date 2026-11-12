//! Pins the complete output of `LanePlacement::encode` (solved cells, `Public` bytes, lane map, attempts and the
//! placement metrics) for several configurations, so a change to how `encode` fits and places (reusing the fitted
//! placement, dropping copies of the keys and values) is shown to be output-identical. Each digest was recorded
//! from the code before the change (issues #35 and #110). Setup is a pure function of `(config, db, seed)` (S1),
//! so a digest changes only if the output changes.
//!
//! The phases are part of the digest. The `place_reused` metric reports whether `encode` reused the fit's placement; it is a statement about timing,
//! not an output, and is left out of the digest.
#![allow(clippy::err_expect)]
mod support;
use keyword_pir_compose::*;
use keyword_pir_core::lane::{LaneStructure, RhoPolicy};
use keyword_pir_core::*;
use keyword_pir_testkit::SyntheticKv;
use keyword_pir_testkit::toys::*;
use support::*;

/// FNV-1a over a stream of length-prefixed fields; a pin, not a security hash.
struct Fnv(u64);

impl Fnv {
    fn new() -> Self {
        Fnv(0xcbf2_9ce4_8422_2325)
    }
    fn bytes(&mut self, b: &[u8]) {
        for &x in b {
            self.0 ^= u64::from(x);
            self.0 = self.0.wrapping_mul(0x0100_0000_01b3);
        }
    }
    fn field(&mut self, b: &[u8]) {
        self.bytes(&(b.len() as u64).to_le_bytes());
        self.bytes(b);
    }
}

/// The digest of everything `encode` returns, and the number of attempts.
fn digest<S: LaneStructure>(
    a: &LanePlacement<S>,
    kv: &SyntheticKv,
    codec: &PayloadCodec,
    seed: u64,
) -> (u64, u32) {
    let mut ctx = BuildCtx::new(Seed::from_u64(seed));
    let e = a.encode(kv, codec, &mut ctx).expect("encode");
    let mut h = Fnv::new();
    let cells: Vec<u8> =
        e.db.as_slice()
            .iter()
            .flat_map(|c| c.to_le_bytes())
            .collect();
    h.field(&cells);
    h.field(&e.db.rows().to_le_bytes());
    h.field(&e.db.lanes().to_le_bytes());
    h.field(&e.public.to_bytes());
    let private: Vec<u8> = e.private.iter().flat_map(|x| x.to_le_bytes()).collect();
    h.field(&private);
    h.field(&e.report.attempts.to_le_bytes());
    for (name, v) in &e.report.metrics {
        if *name != "place_reused" {
            h.field(name.as_bytes());
            h.field(&v.to_bits().to_le_bytes());
        }
    }
    let names: Vec<&str> = ctx.phases().iter().map(|p| p.name).collect();
    h.field(names.join(",").as_bytes());
    (h.0, e.report.attempts)
}

fn target(load: f64, step: f64, max_retries: u32) -> RhoPolicy {
    RhoPolicy::TargetLoadNoBump {
        load,
        step,
        max_retries,
    }
}

fn codec(f: u32) -> PayloadCodec {
    PayloadCodec::new(f, 16, PlainSpace::pow2(8).unwrap()).unwrap()
}

fn cases() -> Vec<(&'static str, u64, u32)> {
    let mut out = Vec::new();
    let kv = store(300, "pin-a");
    let kv_big = store(900, "pin-b");
    let c64 = codec(64);
    let c16 = codec(16);
    let toy = ToyRibbonLane::new;
    let wide = || ToyRibbonLane::new().with_beta(32);

    // AnyLane with a squared fit, eta > 1, no initial lanes.
    let a = LanePlacement::any_lane(toy(), 2, 0, RhoPolicy::FitSquare { fill: 0.95 }).unwrap();
    let (d, n) = digest(&a, &kv, &c64, 2);
    out.push(("anylane eta2 l0=0 fit_square", d, n));
    // AnyLane, eta 4, initial lanes, with the lane map kept.
    let a = LanePlacement::any_lane(toy(), 4, 3, RhoPolicy::FitSquare { fill: 0.9 })
        .unwrap()
        .keep_lane_map(true);
    let (d, n) = digest(&a, &kv_big, &c64, 7);
    out.push(("anylane eta4 l0=3 fit_square map", d, n));
    // AnyLane with a target load: the fit grows rho (bump path).
    let a = LanePlacement::any_lane(wide(), 3, 2, target(0.99, 0.01, 60)).unwrap();
    let (d, n) = digest(&a, &kv_big, &c64, 5);
    out.push(("anylane eta3 l0=2 target_load", d, n));
    // The rank-one structure.
    let a = LanePlacement::any_lane(ToyLaneStruct::new(), 2, 1, RhoPolicy::Explicit(40))
        .unwrap()
        .with_fingerprint_bits(16)
        .unwrap();
    let (d, n) = digest(&a, &kv, &c16, 3);
    out.push(("toylane eta2 l0=1 explicit", d, n));
    // Explicit rho: no fit.
    let a = LanePlacement::any_lane(toy(), 2, 0, RhoPolicy::Explicit(48)).unwrap();
    let (d, n) = digest(&a, &kv, &c64, 4);
    out.push(("anylane eta2 explicit", d, n));
    // First fit, uncapped, squared fit.
    let a = LanePlacement::first_fit(wide(), None, RhoPolicy::FitSquare { fill: 0.9 }).unwrap();
    let (d, n) = digest(&a, &kv, &c64, 8);
    out.push(("firstfit fit_square", d, n));
    // First fit with a cap and a target load.
    let a = LanePlacement::first_fit(wide(), Some(4), target(0.9, 0.05, 40)).unwrap();
    let (d, n) = digest(&a, &kv_big, &c64, 9);
    out.push(("firstfit cap4 target_load", d, n));
    // Plain single lane.
    let a = LanePlacement::single(wide(), RhoPolicy::Explicit(600)).unwrap();
    let (d, n) = digest(&a, &kv, &c64, 6);
    out.push(("single explicit", d, n));
    // HashLane with a target load.
    let a = LanePlacement::hash_lane(toy(), 3, target(0.6, 0.1, 20)).unwrap();
    let (d, n) = digest(&a, &kv, &c64, 11);
    out.push(("hashlane3 target_load", d, n));
    // HashLane with a squeezed target load: attempt 0 fails and the build reseeds (found by search: seeds 1 and 4
    // succeed at attempts 2 and 3).
    for seed in [1, 4] {
        let a = LanePlacement::hash_lane(wide(), 4, target(0.95, 0.01, 2))
            .unwrap()
            .with_max_attempts(41)
            .unwrap();
        let (d, n) = digest(&a, &kv_big, &c64, seed);
        assert!(n > 1, "the reseed path is taken");
        out.push(("hashlane4 target_load reseed", d, n));
    }
    // HashLane with an explicit rho that fails on the first seeds: the placement itself is unplaced and the build
    // reseeds (found by search).
    let a = LanePlacement::hash_lane(wide(), 4, RhoPolicy::Explicit(240))
        .unwrap()
        .with_max_attempts(41)
        .unwrap();
    let (d, n) = digest(&a, &kv_big, &c64, 6);
    assert!(n > 1, "the placement-failure reseed path is taken");
    out.push(("hashlane4 explicit reseed", d, n));
    out
}

/// Digests recorded from the code before issues #35 and #110 were fixed.
const PINS: [(&str, u64, u32); 12] = [
    ("anylane eta2 l0=0 fit_square", 0xdcc0_e3e2_24e1_1a33, 1),
    ("anylane eta4 l0=3 fit_square map", 0xd95e_41c4_92d5_1bfc, 1),
    ("anylane eta3 l0=2 target_load", 0x11f5_6105_5025_7b10, 1),
    ("toylane eta2 l0=1 explicit", 0xa9fd_43a1_03ee_050c, 1),
    ("anylane eta2 explicit", 0x838e_f9c7_12df_5d9e, 1),
    ("firstfit fit_square", 0x30d7_d313_1020_8063, 1),
    ("firstfit cap4 target_load", 0x8031_8144_0d1c_236a, 1),
    ("single explicit", 0xedde_e528_b790_c30b, 1),
    ("hashlane3 target_load", 0x901a_9cc8_0294_0c6d, 1),
    ("hashlane4 target_load reseed", 0x8770_adb1_5094_1e69, 2),
    ("hashlane4 target_load reseed", 0xf688_5008_c151_fc26, 3),
    ("hashlane4 explicit reseed", 0xc5fd_84a9_0f99_f312, 4),
];

#[test]
fn encode_output_is_pinned() {
    let got = cases();
    assert_eq!(got.len(), PINS.len());
    for ((name, d, n), (pname, pd, pn)) in got.iter().zip(PINS) {
        assert_eq!(*name, pname);
        assert_eq!((*d, *n), (pd, pn), "{name}: encode output changed");
    }
}

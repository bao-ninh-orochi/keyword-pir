//! The compilers under the capability macros of the testkit.
mod support;
use keyword_pir_compose::*;
use keyword_pir_core::lane::{PlacementPolicy, RhoPolicy};
use keyword_pir_testkit::toys::*;
use keyword_pir_testkit::*;

fn bff() -> ToyBff {
    ToyBff::new(3, 32)
}
fn ribbon() -> ToyRibbon {
    ToyRibbon::new(32)
}

// Interleave: partite; pass-through of the decode capabilities.
adapter_conformance!(
    il_bff,
    Interleave::new(bff()),
    small_f = Interleave::new(ToyBff::new(3, 8)),
    mismatch = Interleave::new(ToyBff::new(4, 32))
);
adapter_conformance!(
    il_ribbon,
    Interleave::new(ribbon()),
    small_f = Interleave::new(ToyRibbon::new(8)),
    mismatch = Interleave::new(ToyRibbon::new(16))
);
adapter_conformance!(
    il_unitpick,
    Interleave::new(ToyUnitPick::new(4, 32)),
    small_f = Interleave::new(ToyUnitPick::new(4, 8)),
    mismatch = Interleave::new(ToyUnitPick::new(3, 32)),
    min_store = 11
);
partite_conformance!(il_bff_partite, Interleave::new(bff()));
partite_conformance!(il_ribbon_partite, Interleave::new(ribbon()));
sum_decode_conformance!(
    il_ribbon_sum,
    Interleave::new(ribbon()),
    small_f = Interleave::new(ToyRibbon::new(8)),
    mergeable = false
);
sum_decode_conformance!(
    il_bff_sum,
    Interleave::new(bff()),
    small_f = Interleave::new(ToyBff::new(3, 8))
);
mergeable_conformance!(il_bff_merge, Interleave::new(bff()));
pick_decode_conformance!(
    il_unitpick_pick,
    Interleave::new(ToyUnitPick::new(4, 32)),
    small_f = Interleave::new(ToyUnitPick::new(4, 8))
);
compiler_conformance!(
    il_bff_like_inner,
    Interleave::new(bff()),
    inner = bff(),
    kind = interleave
);
compiler_conformance!(
    il_ribbon_like_inner,
    Interleave::new(ribbon()),
    inner = ribbon(),
    kind = interleave
);

// Stack.
adapter_conformance!(
    stack_bff,
    Stack::new(bff()),
    small_f = Stack::new(ToyBff::new(3, 8)),
    mismatch = Stack::new(ToyBff::new(4, 32))
);
adapter_conformance!(
    stack_il,
    Stack::new(Interleave::new(bff())),
    small_f = Stack::new(Interleave::new(ToyBff::new(3, 8))),
    mismatch = Stack::new(Interleave::new(ToyBff::new(4, 32)))
);
adapter_conformance!(
    stack_cuckoo,
    Stack::new(ToyCuckoo::new(3, 32)),
    small_f = Stack::new(ToyCuckoo::new(3, 8)),
    mismatch = Stack::new(ToyCuckoo::new(4, 32))
);
compiler_conformance!(
    stack_like_inner,
    Stack::new(Interleave::new(ribbon())),
    inner = Interleave::new(ribbon()),
    kind = stack
);

// OneLane.
linear_adapter_conformance!(
    onelane_bff,
    OneLane::new(bff()),
    small_f = OneLane::new(ToyBff::new(3, 8)),
    mismatch = OneLane::new(ToyBff::new(4, 32)),
    max_support = 3
);
linear_adapter_conformance!(
    onelane_il,
    OneLane::new(Interleave::new(bff())),
    small_f = OneLane::new(Interleave::new(ToyBff::new(3, 8))),
    mismatch = OneLane::new(Interleave::new(ToyBff::new(4, 32)))
);
linear_adapter_conformance!(
    onelane_ribbon,
    OneLane::new(ribbon()),
    small_f = OneLane::new(ToyRibbon::new(8)),
    mismatch = OneLane::new(ToyRibbon::new(16)),
    max_support = 32
);
compiler_conformance!(
    onelane_x,
    OneLane::new(ribbon()),
    inner = ribbon(),
    kind = onelane,
    inner_pp = |pp: &OneLanePublic<_>| &pp.inner
);
compiler_conformance!(
    onelane_il_x,
    OneLane::new(Interleave::new(ribbon())),
    inner = Interleave::new(ribbon()),
    kind = onelane,
    inner_pp = |pp: &OneLanePublic<_>| &pp.inner
);

// WholeRows.
fn wr(shape: RowShape, slack: u32) -> WholeRows<ToyRibbon> {
    WholeRows::new(ribbon(), shape, slack).unwrap()
}
linear_adapter_conformance!(
    wr_kpir,
    wr(RowShape::Kpir, 1),
    small_f = WholeRows::new(ToyRibbon::new(8), RowShape::Kpir, 1).unwrap(),
    mismatch = wr(RowShape::Tight, 0)
);
linear_adapter_conformance!(
    wr_tight,
    wr(RowShape::Tight, 0),
    small_f = WholeRows::new(ToyRibbon::new(8), RowShape::Tight, 0).unwrap(),
    mismatch = wr(RowShape::Kpir, 0)
);
linear_adapter_conformance!(
    wr_explicit,
    wr(
        RowShape::Explicit {
            rows: support::explicit_rows(),
            stride: 16
        },
        0
    ),
    small_f = WholeRows::new(
        ToyRibbon::new(8),
        RowShape::Explicit {
            rows: support::explicit_rows(),
            stride: 16
        },
        0
    )
    .unwrap(),
    mismatch = wr(
        RowShape::Explicit {
            rows: support::explicit_rows(),
            stride: 8
        },
        0
    )
);
linear_adapter_conformance!(
    wr_pick,
    WholeRows::new(ToyUnitPick::new(4, 32), RowShape::Kpir, 1).unwrap(),
    small_f = WholeRows::new(ToyUnitPick::new(4, 8), RowShape::Kpir, 1).unwrap(),
    mismatch = WholeRows::new(ToyUnitPick::new(3, 32), RowShape::Kpir, 1).unwrap(),
    min_store = 11
);
compiler_conformance!(
    wr_window,
    wr(RowShape::Kpir, 1),
    inner = ribbon(),
    kind = wholerows,
    stride = |pp: &WholeRowsPublic<_>| u64::from(pp.stride)
);
compiler_conformance!(
    wr_tight_window,
    wr(RowShape::Tight, 0),
    inner = ribbon(),
    kind = wholerows,
    stride = |pp: &WholeRowsPublic<_>| u64::from(pp.stride)
);

// LanePlacement. The plan tolerances (#204) are the measured drift of the planned `rho * L` from the built one
// (seeds fixed by the testkit, measured at m = 50 and the tier's store size, all three tiers), rounded up:
//   any-lane    0.0741 (tiny) 0.0684 (small) 0.0581 (heavy)              -> 0.10
//   first-fit   0.0854 (tiny) 0.0973 (small) 0.0995 (heavy)              -> 0.13
//   hash-lane   0.3333 (tiny: the 8-bit toy band bumps rho) 0 above tiny  -> 0.40 / 0.02
//   rank-one    0.5000 to 0.6626 at every tier (the toy structure needs ~3x the modelled rows) -> 0.72
fn tol(tiny: f64, above_tiny: f64) -> f64 {
    Tier::from_env().pick(tiny, above_tiny, above_tiny)
}

fn any(l: ToyRibbonLane) -> LanePlacement<ToyRibbonLane> {
    LanePlacement::any_lane(l, 2, 0, RhoPolicy::FitSquare { fill: 0.9 })
        .unwrap()
        .with_fingerprint_bits(32)
        .unwrap()
}
fn any8(l: ToyRibbonLane) -> LanePlacement<ToyRibbonLane> {
    any(l).with_fingerprint_bits(8).unwrap()
}
fn hash(lanes: u32, f: u32) -> LanePlacement<ToyRibbonLane> {
    LanePlacement::hash_lane(
        support::lane(),
        lanes,
        RhoPolicy::TargetLoadNoBump {
            load: 0.6,
            step: 0.1,
            max_retries: 20,
        },
    )
    .unwrap()
    .with_fingerprint_bits(f)
    .unwrap()
}
linear_adapter_conformance!(
    lane_any,
    any(support::lane()),
    small_f = any8(support::lane()),
    mismatch = hash(4, 32),
    plan_tolerance = 0.10
);
linear_adapter_conformance!(
    lane_hash,
    hash(4, 32),
    small_f = hash(4, 8),
    mismatch = any(support::lane()),
    plan_tolerance = tol(0.40, 0.02)
);
linear_adapter_conformance!(
    lane_first_fit,
    LanePlacement::first_fit(support::lane(), None, RhoPolicy::FitSquare { fill: 0.9 })
        .unwrap()
        .with_fingerprint_bits(32)
        .unwrap(),
    small_f = LanePlacement::first_fit(support::lane(), None, RhoPolicy::FitSquare { fill: 0.9 })
        .unwrap()
        .with_fingerprint_bits(8)
        .unwrap(),
    mismatch = hash(4, 32),
    plan_tolerance = 0.13
);
linear_adapter_conformance!(
    lane_single,
    LanePlacement::single(support::lane(), RhoPolicy::Explicit(support::single_rho()))
        .unwrap()
        .with_fingerprint_bits(32)
        .unwrap(),
    small_f = LanePlacement::single(support::lane(), RhoPolicy::Explicit(support::single_rho()))
        .unwrap()
        .with_fingerprint_bits(8)
        .unwrap(),
    mismatch = hash(4, 32)
);
linear_adapter_conformance!(
    lane_rank1,
    LanePlacement::any_lane(ToyLaneStruct::new(), 2, 1, RhoPolicy::Explicit(32))
        .unwrap()
        .with_fingerprint_bits(32)
        .unwrap(),
    small_f = LanePlacement::any_lane(ToyLaneStruct::new(), 2, 1, RhoPolicy::Explicit(32))
        .unwrap()
        .with_fingerprint_bits(8)
        .unwrap(),
    mismatch = LanePlacement::hash_lane(
        ToyLaneStruct::new(),
        4,
        RhoPolicy::TargetLoadNoBump {
            load: 0.6,
            step: 0.1,
            max_retries: 20
        }
    )
    .unwrap()
    .with_fingerprint_bits(32)
    .unwrap(),
    plan_tolerance = 0.72
);
compiler_conformance!(lane_any_decodes, any(support::lane()), kind = laneplacement);

#[test]
fn lane_placement_validates_its_configuration() {
    let r = || support::lane();
    assert!(LanePlacement::hash_lane(r(), 4, RhoPolicy::FitSquare { fill: 0.9 }).is_err());
    assert!(
        LanePlacement::any_lane(
            r(),
            4,
            0,
            RhoPolicy::TargetLoadNoBump {
                load: 0.9,
                step: 0.1,
                max_retries: 2
            }
        )
        .is_err()
    );
    assert!(LanePlacement::any_lane(r(), 0, 1, RhoPolicy::Explicit(30)).is_err());
    assert!(LanePlacement::new(r(), PlacementPolicy::Single, RhoPolicy::Explicit(30), 65).is_err());
    assert!(
        LanePlacement::single(
            r(),
            RhoPolicy::TargetLoadNoBump {
                load: 0.9,
                step: 0.1,
                max_retries: 2
            }
        )
        .is_ok()
    );
}

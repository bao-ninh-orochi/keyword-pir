//! The matrix test (design `08` section 6): every valid (construction, PIR, adapter expression) combination
//! that the capability bounds allow, on MockPir, under `keyword_pir_conformance!`. The excluded combinations are
//! the compile-fail cases CF1-CF12. The LWE column and the catalogue iteration arrive with the LWE port and F2.
use keyword_pir_compose::*;
use keyword_pir_core::lane::RhoPolicy;
use keyword_pir_testkit::toys::*;
use keyword_pir_testkit::wrappers::Counting;
use keyword_pir_testkit::*;

fn mock(kappa: u32, lanes: u32) -> Counting<MockPir> {
    Counting::new(MockPir::new(kappa).with_lanes(lanes))
}

macro_rules! combo {
    ($name:ident, $ctor:expr) => {
        keyword_pir_conformance!($name, $ctor, counters = |r| r.pir().counters());
    };
    // Lane placements plan their shape from a model, so the byte columns drift within `tol`.
    ($name:ident, $ctor:expr, tol = $tol:expr) => {
        keyword_pir_conformance!(
            $name,
            $ctor,
            counters = |r| r.pir().counters(),
            plan_tolerance = $tol
        );
    };
}

// Sigma_gen: any adapter.
combo!(
    gen_bff,
    GenericReduction::new(mock(8, 1), ToyBff::default())
);
combo!(
    gen_il_bff,
    GenericReduction::new(mock(8, 1), Interleave::new(ToyBff::default()))
);
combo!(
    gen_stack_il_bff,
    GenericReduction::new(mock(8, 1), Stack::new(Interleave::new(ToyBff::default())))
);
combo!(
    gen_cuckoo,
    GenericReduction::new(mock(8, 1), ToyCuckoo::default())
);
combo!(
    gen_stack_cuckoo,
    GenericReduction::new(mock(8, 1), Stack::new(ToyCuckoo::default()))
);
combo!(
    gen_ribbon,
    GenericReduction::new(mock(8, 1), ToyRibbon::default())
);
combo!(
    gen_il_ribbon,
    GenericReduction::new(mock(8, 1), Interleave::new(ToyRibbon::default()))
);
combo!(
    gen_unitpick,
    GenericReduction::new(mock(8, 1), ToyUnitPick::default())
);
combo!(
    gen_bff_k16_lanes4,
    GenericReduction::new(mock(16, 4), ToyBff::default())
);
combo!(
    gen_il_ribbon_k9_lanes4,
    GenericReduction::new(mock(9, 4), Interleave::new(ToyRibbon::default()))
);

// Sigma_part: partite adapters.
combo!(
    part_il_bff,
    PartiteReduction::new(mock(8, 1), Interleave::new(ToyBff::default()))
);
combo!(
    part_il_bff4,
    PartiteReduction::new(mock(8, 1), Interleave::new(ToyBff::new(4, 32)))
);
combo!(
    part_il_ribbon,
    PartiteReduction::new(mock(8, 1), Interleave::new(ToyRibbon::default()))
);
combo!(
    part_cuckoo,
    PartiteReduction::new(mock(8, 1), ToyCuckoo::default())
);
combo!(
    part_il_bff_lanes4,
    PartiteReduction::new(mock(8, 4), Interleave::new(ToyBff::default()))
);
combo!(
    part_il_bff_equal_parts,
    PartiteReduction::new(
        Counting::new(MockPir::new(8).with_equal_parts(true)),
        Interleave::new(ToyBff::default())
    )
);

// Sigma_hom: one-record-per-answer PIR, partite mergeable adapter.
combo!(
    hom_il_bff,
    HomomorphicReduction::new(mock(8, 1), Interleave::new(ToyBff::default())).unwrap()
);
combo!(
    hom_il_bff_k12,
    HomomorphicReduction::new(mock(12, 1), Interleave::new(ToyBff::new(4, 32))).unwrap()
);

// Sigma_lane.
combo!(
    lane_onelane_bff,
    LinearReduction::new(mock(8, 1), OneLane::new(ToyBff::default())).unwrap()
);
combo!(
    lane_onelane_il_bff,
    LinearReduction::new(mock(8, 1), OneLane::new(Interleave::new(ToyBff::default()))).unwrap()
);
combo!(
    lane_onelane_ribbon,
    LinearReduction::new(mock(8, 1), OneLane::new(ToyRibbon::default())).unwrap()
);
combo!(
    lane_wholerows_ribbon,
    LinearReduction::new(
        mock(8, 1),
        WholeRows::new(ToyRibbon::default(), RowShape::Kpir, 1).unwrap()
    )
    .unwrap()
);
combo!(
    lane_wholerows_tight_ribbon,
    LinearReduction::new(
        mock(8, 1),
        WholeRows::new(ToyRibbon::default(), RowShape::Tight, 0).unwrap()
    )
    .unwrap()
);
combo!(
    lane_wholerows_unitpick,
    LinearReduction::new(
        mock(8, 1),
        WholeRows::new(ToyUnitPick::default(), RowShape::Kpir, 1).unwrap()
    )
    .unwrap()
);
combo!(
    lane_anylane,
    LinearReduction::new(
        mock(8, 1),
        LanePlacement::any_lane(
            ToyRibbonLane::new(),
            2,
            0,
            RhoPolicy::FitSquare { fill: 0.9 }
        )
        .unwrap()
    )
    .unwrap(),
    tol = 0.5
);
combo!(
    lane_hashlane,
    LinearReduction::new(
        mock(8, 1),
        LanePlacement::hash_lane(
            ToyRibbonLane::new(),
            4,
            RhoPolicy::TargetLoadNoBump {
                load: 0.6,
                step: 0.1,
                max_retries: 20
            }
        )
        .unwrap()
    )
    .unwrap(),
    tol = 0.5
);
combo!(
    lane_firstfit,
    LinearReduction::new(
        mock(8, 1),
        LanePlacement::first_fit(
            ToyRibbonLane::new(),
            None,
            RhoPolicy::FitSquare { fill: 0.9 }
        )
        .unwrap()
    )
    .unwrap(),
    tol = 0.5
);
combo!(
    lane_single,
    LinearReduction::new(
        mock(8, 1),
        LanePlacement::single(ToyRibbonLane::new(), RhoPolicy::Explicit(400)).unwrap()
    )
    .unwrap()
);
keyword_pir_conformance!(
    lane_anylane_k16_lanes4,
    LinearReduction::new(
        mock(16, 4),
        LanePlacement::any_lane(ToyLaneStruct::new(), 2, 1, RhoPolicy::Explicit(40)).unwrap()
    )
    .unwrap(),
    counters = |r| r.pir().counters(),
    skip = [(
        "plan_vs_built",
        "the rank-one structure fills lanes far below the model"
    )]
);

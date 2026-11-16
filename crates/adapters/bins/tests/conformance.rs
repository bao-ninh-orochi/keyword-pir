//! Conformance macros of the testkit for every capability `HashBins` declares, and the MockPir compositions.
use keyword_pir_bins::HashBins;
use keyword_pir_compose::*;
use keyword_pir_testkit::wrappers::Counting;
use keyword_pir_testkit::*;

fn hb() -> HashBins {
    HashBins::new(8.0, 64).unwrap()
}
fn hb_small() -> HashBins {
    HashBins::new(8.0, 8).unwrap()
}
fn mock(lanes: u32) -> Counting<MockPir> {
    Counting::new(MockPir::new(8).with_lanes(lanes))
}

// `plan_matches_build` is skipped: the plan models `b_max` (an integer) by the Poisson median of the maximum, and at
// test scale one slot of `b_max` moves the expansion by more than the check's 5 percent. `plan_matches_the_built_sizes`
// in `hashbins.rs` checks the exact columns and a 12 percent model band.
adapter_conformance!(
    adapter,
    hb(),
    small_f = hb_small(),
    mismatch = HashBins::new(8.0, 32).unwrap(),
    empty_store_ok = true,
    skip = [(
        "plan_matches_build",
        "b_max is modelled by the Poisson median; one slot exceeds 5 percent at test scale"
    )]
);
// A second instance at kappa = 9 and 32-byte values (#196), with the exact-law window on `xi`.
adapter_conformance!(
    adapter_k9,
    hb(),
    small_f = hb_small(),
    mismatch = HashBins::new(8.0, 32).unwrap(),
    empty_store_ok = true,
    kappa = 9,
    value_len = 32,
    exact_xi = true,
    skip = [(
        "plan_matches_build",
        "b_max is modelled by the Poisson median; one slot exceeds 5 percent at test scale"
    )]
);
partite_conformance!(partite, hb());
windowed_conformance!(windowed, hb(), sum_decode = true);
unit_windowed_conformance!(unit_windowed, hb());
pick_decode_conformance!(pick_decode, hb(), small_f = hb_small());
sum_decode_conformance!(sum_decode, hb(), small_f = hb_small());
mergeable_conformance!(mergeable, hb());

// The planned answer bytes use the modelled `b_max`; the built ones the real one.
macro_rules! combo {
    ($name:ident, $ctor:expr) => {
        keyword_pir_conformance!(
            $name,
            $ctor,
            counters = |r| r.pir().counters(),
            plan_tolerance = 0.3
        );
    };
}

combo!(generic, GenericReduction::new(mock(1), hb()));
combo!(
    onelane,
    LinearReduction::new(mock(1), OneLane::new(hb())).unwrap()
);
combo!(
    wholerows_tight,
    LinearReduction::new(mock(1), WholeRows::new(hb(), RowShape::Tight, 0).unwrap()).unwrap()
);

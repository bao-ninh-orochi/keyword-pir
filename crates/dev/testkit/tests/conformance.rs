//! Every PIR macro runs on `MockPir`; every adapter macro runs on its toy.
use keyword_pir_testkit::rlwe::ToyRlwe;
use keyword_pir_testkit::toys::*;
use keyword_pir_testkit::*;

index_pir_conformance!(mock8, MockPir::new(8));
index_pir_conformance!(mock16_lanes4, MockPir::new(16).with_lanes(4));
index_pir_conformance!(mock9_stateful, MockPir::new(9).stateful(40), stateful = 40);
// A failure model is present so that `log2_correctness` is not zero, but `roundtrip` and the other exact laws
// need a PIR that essentially never fails: at 0.01 per recovered cell about 150 queries fail at least once with
// probability 0.78, and the suite passed only because the old random stream happened to miss.
index_pir_conformance!(
    mock8_lwe_like,
    MockPir::new(8)
        .sizes(SizeModel::LweLike { n: 64 })
        .with_failure(FailureModel::Constant(1e-9))
);
// Client-keyed mocks (D144): the keyed variants of `setup_is_pure` and `client_secrets_from_rng_only`, and
// `upload_matches_caps` with an upload. A keyed mock declares neither `AdditivePir` nor `LinearAnswerPir`.
index_pir_conformance!(mock8_keyed, MockPir::new(8).keyed());
index_pir_conformance!(mock16_lanes4_keyed, MockPir::new(16).with_lanes(4).keyed());
additive_conformance!(mock8_add, MockPir::new(8));
additive_conformance!(mock9_lanes4_add, MockPir::new(9).with_lanes(4));
additive_conformance!(
    mock8_perrow_add,
    MockPir::new(8)
        .with_failure(FailureModel::PerRow(1e-4))
        .with_equal_parts(true)
);
additive_conformance!(toy_rlwe_add, ToyRlwe::new(8), hand_sum = ToyRlwe::rlwe_sum);
index_pir_conformance!(toy_rlwe, ToyRlwe::new(8));
linear_answer_conformance!(mock8_lin, MockPir::new(8));
linear_answer_conformance!(mock11_lanes3_lin, MockPir::new(11).with_lanes(3));

// `exact_xi`: the toy filters accept an absent key with probability exactly 2^-f, so the two-sided law
// (rate within [xi/4, xi]) also runs and an over-pessimistic claim is caught.
adapter_conformance!(
    bff3,
    ToyBff::new(3, 32),
    small_f = ToyBff::new(3, 8),
    mismatch = ToyBff::new(4, 32),
    exact_xi = true
);
adapter_conformance!(
    bff4,
    ToyBff::new(4, 32),
    small_f = ToyBff::new(4, 8),
    mismatch = ToyBff::new(3, 32),
    exact_xi = true
);
adapter_conformance!(
    ribbon,
    ToyRibbon::new(32),
    small_f = ToyRibbon::new(8),
    mismatch = ToyRibbon::new(16),
    exact_xi = true
);
// The paper runs kappa 9 and 10 with 256-byte and 1 KiB values; the default suites use kappa 8 and 16 bytes
// (byte-aligned). The same adapters at a non-byte-aligned `kappa` and a longer value.
adapter_conformance!(
    bff3_k9_v32,
    ToyBff::new(3, 32),
    small_f = ToyBff::new(3, 8),
    mismatch = ToyBff::new(4, 32),
    kappa = 9,
    value_len = 32
);
adapter_conformance!(
    ribbon_k9_v32,
    ToyRibbon::new(32),
    small_f = ToyRibbon::new(8),
    mismatch = ToyRibbon::new(16),
    kappa = 9,
    value_len = 32
);
windowed_conformance!(
    ribbon_window_k9_v32,
    ToyRibbon::new(32),
    sum_decode = true,
    kappa = 9,
    value_len = 32
);
sum_decode_conformance!(
    ribbon_sum_k9_v32,
    ToyRibbon::new(32),
    small_f = ToyRibbon::new(8),
    mergeable = false,
    kappa = 9,
    value_len = 32
);
adapter_conformance!(
    cuckoo,
    ToyCuckoo::new(3, 32),
    small_f = ToyCuckoo::new(3, 8),
    mismatch = ToyCuckoo::new(4, 32)
);
adapter_conformance!(
    unitpick,
    ToyUnitPick::new(4, 32),
    small_f = ToyUnitPick::new(4, 8),
    mismatch = ToyUnitPick::new(5, 32),
    min_store = 11
);

partite_conformance!(cuckoo_partite, ToyCuckoo::new(3, 32));
windowed_conformance!(bff_window, ToyBff::new(3, 32), sum_decode = true);
windowed_conformance!(ribbon_window, ToyRibbon::new(32), sum_decode = true);
windowed_conformance!(unitpick_window, ToyUnitPick::new(4, 32));
unit_windowed_conformance!(ribbon_unit, ToyRibbon::new(32));
unit_windowed_conformance!(unitpick_unit, ToyUnitPick::new(4, 32));
pick_decode_conformance!(
    cuckoo_pick,
    ToyCuckoo::new(3, 32),
    small_f = ToyCuckoo::new(3, 8)
);
pick_decode_conformance!(
    unitpick_pick,
    ToyUnitPick::new(4, 32),
    small_f = ToyUnitPick::new(4, 8)
);
sum_decode_conformance!(bff_sum, ToyBff::new(3, 32), small_f = ToyBff::new(3, 8));
sum_decode_conformance!(
    ribbon_sum,
    ToyRibbon::new(32),
    small_f = ToyRibbon::new(8),
    mergeable = false
);
mergeable_conformance!(bff_merge, ToyBff::new(3, 32));

lane_structure_conformance!(
    ribbon_lane,
    ToyRibbonLane::new(),
    digest = |l: &RLane| format!("{l:?}").into_bytes()
);
lane_structure_conformance!(
    rank1_lane,
    ToyLaneStruct::new(),
    digest = |l: &ULane| format!("{l:?}").into_bytes()
);

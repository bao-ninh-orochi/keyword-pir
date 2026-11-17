//! Tests of the tests: every check function must return the specific `Failure` kind
//! for its deliberately broken subject, and pass for the honest one. A suite that cannot fail is worthless.
use keyword_pir_testkit::checks::{
    adapter, additive, capability, index_pir, lane_structure, linear,
};
use keyword_pir_testkit::mock::{Flaw, MockAnswer};
use keyword_pir_testkit::rlwe::ToyRlwe;
use keyword_pir_testkit::toys::*;
use keyword_pir_testkit::*;

fn knobs(name: &str) -> Knobs {
    Knobs::new(name, Tier::Tiny)
}

/// The check must fail with exactly `want`.
#[track_caller]
fn trips(r: Check, want: FailureKind) {
    match r {
        Err(f) => assert_eq!(f.kind, want, "wrong kind: {f}"),
        Ok(()) => panic!("expected a failure of kind {want:?}, but the check passed"),
    }
}

/// The check must fail with exactly `want`, and the failure must name `needle`: a control of one half of a
/// multi-part check must not be satisfied by another half.
#[track_caller]
fn trips_with(r: Check, want: FailureKind, needle: &str) {
    match r {
        Err(f) => {
            assert_eq!(f.kind, want, "wrong kind: {f}");
            assert!(
                f.detail.contains(needle),
                "tripped, but not on {needle:?}: {f}"
            );
        }
        Ok(()) => panic!("expected a failure of kind {want:?}, but the check passed"),
    }
}

#[track_caller]
fn passes(r: Check) {
    if let Err(f) = r {
        panic!("{f}");
    }
}

fn mock() -> MockPir {
    MockPir::new(8)
}

#[test]
fn index_pir_controls() {
    let k = knobs("ctl-index");
    let flawed = |f| mock().with_flaw(f);
    trips(
        index_pir::roundtrip(&flawed(Flaw::OffByOneLast), &k),
        FailureKind::Roundtrip,
    );
    trips(
        index_pir::edge_errors(&flawed(Flaw::NoIndexCheck), &k),
        FailureKind::EdgeError,
    );
    trips(
        index_pir::edge_errors(&flawed(Flaw::UncheckedQuery), &k),
        FailureKind::EdgeError,
    );
    passes(index_pir::edge_errors(&mock(), &k));
    trips(
        index_pir::setup_is_pure(&flawed(Flaw::ImpureSetup), &k),
        FailureKind::SetupImpure,
    );
    trips(
        index_pir::client_secrets_from_rng_only(&flawed(Flaw::SecretReuse), &k),
        FailureKind::SecretFromSeed,
    );
    trips(
        index_pir::client_secrets_from_rng_only(&flawed(Flaw::SecretFromCounter), &k),
        FailureKind::SecretFromSeed,
    );
    passes(index_pir::client_secrets_from_rng_only(&mock(), &k));
    trips(
        index_pir::wire(&flawed(Flaw::WireLenLiar), &k),
        FailureKind::Wire,
    );
    trips(
        index_pir::server_pure(&flawed(Flaw::NondetAnswer), &k),
        FailureKind::ServerImpure,
    );
    trips(
        index_pir::query_shape_independent(&flawed(Flaw::LeakyLength), &k),
        FailureKind::QueryShape,
    );
    let mut ks = knobs("ctl-stateful");
    ks.stateful = Some(10);
    let stateful = MockPir::new(8).stateful(10);
    passes(index_pir::stateful_budget(&stateful, &ks));
    trips(
        index_pir::stateful_budget(&stateful.with_flaw(Flaw::WrongAfterBudget), &ks),
        FailureKind::BudgetWrongCell,
    );
    trips(
        index_pir::metadata_total(&flawed(Flaw::PanicOnEmptyPlan), &k),
        FailureKind::MetadataPanic,
    );
    trips(
        index_pir::plan_matches_pp(&flawed(Flaw::BadPlan), &k),
        FailureKind::PlanMismatch,
    );
    trips(
        index_pir::client_init_ok(&flawed(Flaw::ClientNeedsSetupState), &k),
        FailureKind::ClientInit,
    );
    // Two outstanding queries recover in either order: a client that reads the lane of its last query instead of
    // the one in the state fails on a PIR that packs lanes (a one-lane mock never reads the state).
    let packing = || MockPir::new(8).with_lanes(4);
    trips(
        index_pir::state_single_use(&packing().with_flaw(Flaw::RecoverUsesLastQuery), &k),
        FailureKind::Roundtrip,
    );
    passes(index_pir::state_single_use(&packing(), &k));
    // The honest mock passes the same checks.
    passes(index_pir::roundtrip(&mock(), &k));
    passes(index_pir::metadata_total(&mock(), &k));
}

/// D144: the keyed variants of `setup_is_pure` and `client_secrets_from_rng_only`, and `upload_matches_caps`.
#[test]
fn keyed_index_pir_controls() {
    use keyword_pir_core::{Caps, IndexPir};
    let k = knobs("ctl-keyed");
    let keyed = || MockPir::new(8).keyed();
    let flawed = |f| keyed().with_flaw(f);
    // The honest keyed mock passes the three laws; the unkeyed one passes `upload_matches_caps` with no upload.
    assert!(keyed().info().caps.contains(Caps::CLIENT_KEYS));
    assert!(!mock().info().caps.contains(Caps::CLIENT_KEYS));
    passes(index_pir::setup_is_pure(&keyed(), &k));
    passes(index_pir::client_secrets_from_rng_only(&keyed(), &k));
    passes(index_pir::upload_matches_caps(&keyed(), &k));
    passes(index_pir::upload_matches_caps(&mock(), &k));
    // The key derived from the public seed instead of the setup rng: two setups with another rng give the same
    // first query (the keyed half (ii)).
    trips_with(
        index_pir::client_secrets_from_rng_only(&flawed(Flaw::KeyFromSeed), &k),
        FailureKind::SecretFromSeed,
        "do not come from the setup rng",
    );
    // The key in `Public`: it depends on the setup rng, so `Public` differs across two setup rngs.
    trips_with(
        index_pir::setup_is_pure(&flawed(Flaw::KeyInPublic), &k),
        FailureKind::SetupImpure,
        "Public differs",
    );
    // `CLIENT_KEYS` without an upload.
    trips_with(
        index_pir::upload_matches_caps(&flawed(Flaw::UploadZero), &k),
        FailureKind::PlanMismatch,
        "CLIENT_KEYS",
    );
    // The unkeyed flaws still trip their laws on a keyed mock.
    trips(
        index_pir::setup_is_pure(&flawed(Flaw::ImpureSetup), &k),
        FailureKind::SetupImpure,
    );
    trips(
        index_pir::client_secrets_from_rng_only(&flawed(Flaw::SecretReuse), &k),
        FailureKind::SecretFromSeed,
    );
}

/// D144: a `STATEFUL_CLIENT` PIR draws its client secrets in `setup` (Piano, RMS24), so the keyed variant of
/// `client_secrets_from_rng_only` applies to it although it uploads nothing; `setup_is_pure` stays unkeyed because
/// `DB~` is client-independent.
#[test]
fn stateful_index_pir_secrets_come_from_the_setup_rng() {
    let mut k = knobs("ctl-stateful-secrets");
    k.stateful = Some(10);
    let stateful = || MockPir::new(8).stateful(10);
    passes(index_pir::client_secrets_from_rng_only(&stateful(), &k));
    passes(index_pir::setup_is_pure(&stateful(), &k));
    passes(index_pir::upload_matches_caps(&stateful(), &k));
    // A client secret derived from the public seed: two clients set up from another rng give the same query.
    trips_with(
        index_pir::client_secrets_from_rng_only(&stateful().with_flaw(Flaw::KeyFromSeed), &k),
        FailureKind::SecretFromSeed,
        "do not come from the setup rng",
    );
    // The older flaws still trip their law on the keyed branch.
    trips(
        index_pir::client_secrets_from_rng_only(&stateful().with_flaw(Flaw::SecretReuse), &k),
        FailureKind::SecretFromSeed,
    );
}

/// D144: the keys really live in `DB~`. A server holding the evaluation key of another client answers wrongly, and
/// the unkeyed laws would fail a keyed PIR (this is why the keyed variants exist).
#[test]
fn a_keyed_server_answers_only_its_own_client() {
    use keyword_pir_core::rand_core::SeedableRng;
    use keyword_pir_core::{BuildCtx, CellArray, IndexPir, Seed, Wire};
    let pir = MockPir::new(8).keyed();
    let src = CellArray::new(
        pir.plain_space(),
        3,
        (0..21).map(|i| (i * 7 % 256) as u16).collect(),
    )
    .unwrap();
    let setup = |rng_seed: u64| {
        let mut ctx = BuildCtx::new(Seed::from_u64(5));
        let mut rng = rand_chacha::ChaCha20Rng::seed_from_u64(rng_seed);
        pir.setup(src.clone(), &mut ctx, &mut rng).unwrap()
    };
    let (mut a, same, other) = (setup(1), setup(1), setup(2));
    assert_eq!(
        a.public.to_bytes(),
        other.public.to_bytes(),
        "Public is a function of the seed"
    );
    let mut qr = rand_chacha::ChaCha20Rng::seed_from_u64(9);
    let (q, st) = pir.query(&a.public, &mut a.client, 4, &mut qr).unwrap();
    let ok = pir.answer(&a.public, &same.server, &q).unwrap();
    let bad = pir.answer(&a.public, &other.server, &q).unwrap();
    let want = src.cell(4).unwrap().to_vec();
    assert_ne!(ok, bad);
    let mut qr = rand_chacha::ChaCha20Rng::seed_from_u64(9);
    let (_, st2) = pir.query(&a.public, &mut a.client, 4, &mut qr).unwrap();
    assert_eq!(
        pir.recover(&a.public, &mut a.client, st, &ok).unwrap(),
        want
    );
    assert_ne!(
        pir.recover(&a.public, &mut a.client, st2, &bad).unwrap(),
        want
    );
    // The upload is the evaluation key, counted once at setup and in the resident bytes of `DB~`.
    let plan = pir.plan_for(&a.public).unwrap();
    assert_eq!(plan.sizes.upload, 8);
    assert!(plan.sizes.server_resident >= plan.sizes.upload);
    // `client_init` cannot rebuild a keyed client: its keys are not in `pp`.
    assert!(pir.client_init(&a.public).is_err());
}

#[test]
fn additive_controls() {
    let k = knobs("ctl-additive");
    let flawed = |f| mock().with_flaw(f);
    trips(
        additive::answer_eq_finalize(&flawed(Flaw::FinalizeMismatch), &k),
        FailureKind::AnswerNeFinalize,
    );
    trips(
        additive::agg_sum(&ToyRlwe::new(8).broken_aggregate(), &k),
        FailureKind::AggSum,
    );
    passes(additive::agg_sum(&ToyRlwe::new(8), &k));
    trips(
        additive::d_one(&flawed(Flaw::AggD1), &k),
        FailureKind::AggD1,
    );
    trips(
        additive::order_free(&flawed(Flaw::OrderDependentAgg), &k),
        FailureKind::OrderDependent,
    );
    // A "RLWE-like" declaration on a PIR whose answers add exactly: the hand-sum recovers, so it is flagged.
    let hand = |a: &MockAnswer, b: &MockAnswer| {
        MockAnswer(a.0.iter().zip(&b.0).map(|(x, y)| (x + y) & 0xFF).collect())
    };
    trips(
        additive::sum_before_finalize(&mock(), &k, Some(&hand)),
        FailureKind::SumBeforeFinalize,
    );
    passes(additive::sum_before_finalize(
        &ToyRlwe::new(8),
        &k,
        Some(&ToyRlwe::rlwe_sum),
    ));
    let packing = MockPir::new(8).with_lanes(4);
    trips(
        additive::alignment(&packing.clone().with_flaw(Flaw::LyingAlignment), &k),
        FailureKind::Alignment,
    );
    trips(
        additive::alignment(&packing.with_flaw(Flaw::LyingHint), &k),
        FailureKind::Alignment,
    );
    let noisy = MockPir::new(8).with_failure(FailureModel::PerRow(1e-4));
    trips(
        additive::sum_bound(&noisy.with_flaw(Flaw::SumBoundLow), &k),
        FailureKind::SumBound,
    );
    passes(additive::sum_bound(
        &MockPir::new(8).with_failure(FailureModel::PerRow(1e-4)),
        &k,
    ));
    // sizes_match: an aggregate longer than the plan says.
    trips(
        additive::sizes_match(&flawed(Flaw::AggregateLenLiar), &k),
        FailureKind::PlanMismatch,
    );
    passes(additive::sizes_match(&mock(), &k));
    // sum_bound, the halves the plan-equality half would otherwise hide: the flaw is the same in the plan and in
    // the built bound.
    let noisy = || MockPir::new(8).with_failure(FailureModel::PerRow(1e-4));
    trips_with(
        additive::sum_bound(&noisy().with_flaw(Flaw::SumBoundShrinks), &k),
        FailureKind::SumBound,
        "below the single bound",
    );
    trips_with(
        additive::sum_bound(&noisy().with_flaw(Flaw::SumBoundNotMonotone), &k),
        FailureKind::SumBound,
        "decreased",
    );
    trips(
        additive::available(&flawed(Flaw::LyingCaps), &k),
        FailureKind::Available,
    );
    trips(
        additive::available(&flawed(Flaw::LyingAvailable), &k),
        FailureKind::Available,
    );
}

#[test]
fn linear_controls() {
    let k = knobs("ctl-linear");
    let flawed = |f| mock().with_flaw(f);
    trips(
        linear::matvec(&flawed(Flaw::DropsColumns), &k),
        FailureKind::MatVec,
    );
    trips(
        linear::setup_law(&flawed(Flaw::SetupLawBroken), &k),
        FailureKind::SetupLaw,
    );
    trips(
        linear::unit_is_row(&flawed(Flaw::UnitOffByOne), &k),
        FailureKind::UnitRow,
    );
    trips(
        linear::coefficient_range(&flawed(Flaw::SilentReduce), &k),
        FailureKind::CoeffRange,
    );
    trips(
        linear::sparse_normal_form(&flawed(Flaw::AcceptsUnsorted), &k),
        FailureKind::SparseNormalForm,
    );
    trips(
        linear::query_len_support_independent(&flawed(Flaw::SupportLeak), &k),
        FailureKind::SupportLeak,
    );
    trips(
        linear::edge_values(&flawed(Flaw::ShapeLiar), &k),
        FailureKind::EdgeValues,
    );
    let noisy = MockPir::new(8).with_failure(FailureModel::PerRow(1e-4));
    trips(
        linear::bound_all_columns(&noisy.with_flaw(Flaw::ColumnBoundLow), &k),
        FailureKind::ColumnBound,
    );
    passes(linear::bound_all_columns(
        &MockPir::new(8).with_failure(FailureModel::PerRow(1e-4)),
        &k,
    ));
}

#[test]
fn adapter_controls() {
    let k = knobs("ctl-adapter");
    let bff = |f| ToyBff::new(3, 32).with_flaw(f);
    trips(
        adapter::present_decode(&bff(BffFlaw::DropsKey), &k),
        FailureKind::PresentDecode,
    );
    let small = ToyBff::new(3, 8).with_flaw(BffFlaw::SloppyFp);
    trips(
        adapter::absent_fp_rate(&bff(BffFlaw::SloppyFp), Some(&small), &k),
        FailureKind::AbsentFp,
    );
    // exact_xi: a claimed xi eight times too large passes the one-sided law and fails the exact one.
    let pessimistic = |f| ToyBff::new(3, f).with_flaw(BffFlaw::PessimisticXi);
    passes(adapter::absent_fp_rate(
        &pessimistic(32),
        Some(&pessimistic(8)),
        &k,
    ));
    let mut exact = knobs("ctl-adapter-exact");
    exact.exact_xi = true;
    trips(
        adapter::absent_fp_rate(&pessimistic(32), Some(&pessimistic(8)), &exact),
        FailureKind::AbsentFp,
    );
    passes(adapter::absent_fp_rate(
        &ToyBff::new(3, 32),
        Some(&ToyBff::new(3, 8)),
        &exact,
    ));
    trips(
        adapter::public_only(
            &bff(BffFlaw::LeakMasterSeed),
            &bff(BffFlaw::LeakMasterSeed),
            &k,
        ),
        FailureKind::PublicLeak,
    );
    trips(
        adapter::public_only(&bff(BffFlaw::HiddenState), &bff(BffFlaw::HiddenState), &k),
        FailureKind::PublicNotPublic,
    );
    trips(
        adapter::deterministic(&bff(BffFlaw::Nondeterministic), &k),
        FailureKind::Nondeterministic,
    );
    trips(
        adapter::deterministic(&bff(BffFlaw::UndeclaredPhase), &k),
        FailureKind::PhaseLog,
    );
    trips(
        adapter::locate_total(&bff(BffFlaw::ShortLocate), &k),
        FailureKind::LocateTotal,
    );
    trips(
        adapter::plan_matches_build(&bff(BffFlaw::BadPlan), &k),
        FailureKind::PlanMismatch,
    );
    trips(
        adapter::edge_stores(&bff(BffFlaw::PanicOnDup), &k),
        FailureKind::EdgeStore,
    );
    trips(
        adapter::no_panic_lite(&bff(BffFlaw::PanickyDecode), &k),
        FailureKind::Panic,
    );
    // edge_stores: each half on its own.
    for (flaw, needle) in [
        (BffFlaw::PanicOnEmptyStore, "empty store panicked"),
        (BffFlaw::PanicOnLongKey, "empty or 4 KiB key panicked"),
        (
            BffFlaw::AcceptsWrongValueLen,
            "wrong value length was accepted",
        ),
        (BffFlaw::FailsRobust, "encode failed for m = 13"),
    ] {
        trips_with(
            adapter::edge_stores(&bff(flaw), &k),
            FailureKind::EdgeStore,
            needle,
        );
    }
    // deterministic: the thread half and the other-seed half.
    trips_with(
        adapter::deterministic(&bff(BffFlaw::ThreadDependent), &k),
        FailureKind::Nondeterministic,
        "threads 1 and 4",
    );
    trips_with(
        adapter::deterministic(&bff(BffFlaw::SeedIgnored), &k),
        FailureKind::Nondeterministic,
        "another seed",
    );
    // no_panic_lite: a corrupt Public that panics a method.
    trips_with(
        adapter::no_panic_lite(&bff(BffFlaw::PanicOnBadPublic), &k),
        FailureKind::Panic,
        "corrupt Public",
    );
    // ... and ragged cells, one element short or too long.
    trips_with(
        adapter::no_panic_lite(&bff(BffFlaw::PanicOnShortCells), &k),
        FailureKind::Panic,
        "one element short",
    );
    trips_with(
        adapter::no_panic_lite(&bff(BffFlaw::PanicOnLongCells), &k),
        FailureKind::Panic,
        "one element too long",
    );
    passes(adapter::no_panic_lite(&ToyBff::new(3, 32), &k));
    let other = ToyBff::new(4, 32).with_flaw(BffFlaw::IgnoreArity);
    trips(
        adapter::config_mismatch(&bff(BffFlaw::IgnoreArity), Some(&other), &k),
        FailureKind::ConfigMismatch,
    );
    passes(adapter::config_mismatch(
        &ToyBff::new(3, 32),
        Some(&ToyBff::new(4, 32)),
        &k,
    ));
}

#[test]
fn capability_controls() {
    let k = knobs("ctl-capability");
    let cuckoo = |f| ToyCuckoo::new(3, 32).with_flaw(f);
    trips(
        capability::partite(&cuckoo(CuckooFlaw::BrokenProbePart), &k),
        FailureKind::PartiteProbe,
    );
    trips(
        capability::partite(&cuckoo(CuckooFlaw::UnequalPartsLie), &k),
        FailureKind::PartiteSizes,
    );
    trips(
        capability::windowed(
            &ToyBff::new(3, 32).with_flaw(BffFlaw::NonConsecutiveWindow),
            &k,
        ),
        FailureKind::WindowShape,
    );
    trips(
        capability::windowed_w2(
            &ToyRibbon::new(32).with_flaw(RibbonFlaw::ReadsZeroCoefCell),
            &k,
        ),
        FailureKind::W2,
    );
    trips(
        capability::unit_windowed(&FakeUnit::new(ToyBff::new(3, 32)), &k),
        FailureKind::UnitWindow,
    );
    let small = ToyCuckoo::new(3, 8);
    trips(
        capability::pick_decode(&cuckoo(CuckooFlaw::FpIgnoringPick), Some(&small), &k),
        FailureKind::PickFp,
    );
    let small_few = ToyCuckoo::new(3, 8).with_flaw(CuckooFlaw::CandidatesTooFew);
    trips(
        capability::pick_decode(&cuckoo(CuckooFlaw::CandidatesTooFew), Some(&small_few), &k),
        FailureKind::K1Rate,
    );
    trips(
        capability::sum_decode(
            &ToyBff::new(3, 32).with_flaw(BffFlaw::DecodeNotSum),
            None,
            &k,
        ),
        FailureKind::SumDecode,
    );
    // sum_decode, the garbage-rate half: decode is still `check` of the sum, but `check` accepts everything.
    let lax = |f: u32| ToyBff::new(3, f).with_flaw(BffFlaw::AcceptsGarbage);
    trips_with(
        capability::sum_decode(&lax(32), Some(&lax(8)), &k),
        FailureKind::SumDecode,
        "sum_decode_garbage_rate",
    );
    // partite: `part_len` disagreeing with `geometry`.
    trips_with(
        capability::partite(&cuckoo(CuckooFlaw::PartLenLies), &k),
        FailureKind::PartiteSizes,
        "part_len",
    );
    trips(
        capability::mergeable(&ToyBff::new(3, 32).with_flaw(BffFlaw::LyingMergeable), &k),
        FailureKind::MergeNotOne,
    );
    // A `merge` that is not the coordinatewise sum, with `decode` still `check` of the sum (D16, #264): only the
    // comparison of `merge` with the sum sees it.
    trips_with(
        capability::mergeable(&ToyBff::new(3, 32).with_flaw(BffFlaw::NonSumMerge), &k),
        FailureKind::MergeNotOne,
        "not the coordinatewise sum",
    );
    // The twin of M1: an all-ones adapter declared non-mergeable is flagged, the Ribbon is not.
    trips(
        capability::not_mergeable_has_nonunit(&ToyBff::new(3, 32), &k),
        FailureKind::MergeNotOne,
    );
    passes(capability::not_mergeable_has_nonunit(
        &ToyRibbon::new(32),
        &k,
    ));
    // The honest toys pass.
    passes(capability::partite(&ToyCuckoo::new(3, 32), &k));
    passes(capability::mergeable(&ToyBff::new(3, 32), &k));
}

/// #301: a key whose own fingerprint is 0 legitimately matches a zeroed slot, so K1's zeroed-fingerprint half must
/// leave it out. With raw 3-bit fingerprints (HashBins and Mphf style) about one key in eight is such a key.
#[test]
fn k1_zeroed_half_leaves_out_keys_with_a_zero_fingerprint() {
    let k = knobs("ctl-k1-zero-fp");
    let raw = ToyCuckoo::new(3, 3).with_flaw(CuckooFlaw::RawFingerprint);
    passes(capability::pick_decode(&raw, Some(&raw), &k));
    // The exemption is not a hole: a pick that ignores the fingerprint still trips on the other keys.
    let ignoring = ToyCuckoo::new(3, 3).with_flaw(CuckooFlaw::FpIgnoringPick);
    trips(
        capability::pick_decode(&ignoring, Some(&ignoring), &k),
        FailureKind::PickFp,
    );
}

#[test]
fn lane_structure_controls() {
    let k = knobs("ctl-lane");
    let ribbon = |f| ToyRibbonLane::new().with_flaw(f);
    let digest = |l: &RLane| format!("{l:?}").into_bytes();
    trips(
        lane_structure::reject_leaves_lane(&ribbon(LaneFlaw::RejectMutates), &digest, &k),
        FailureKind::LaneRejectMutates,
    );
    trips(
        lane_structure::solve_satisfies(&ribbon(LaneFlaw::SolveWrong), &k),
        FailureKind::LaneUnsolvable,
    );
    trips(
        lane_structure::first_and_full(&ribbon(LaneFlaw::RejectsFirst), &k),
        FailureKind::LaneFirst,
    );
    trips(
        lane_structure::order_independent(&ribbon(LaneFlaw::OrderDependentSolve), &k),
        FailureKind::LaneOrder,
    );
    trips(
        lane_structure::first_and_full(&ToyLaneStruct::new().with_flaw(LaneFlaw::FullAccepts), &k),
        FailureKind::LaneFirst,
    );
}

#[test]
fn statistics_helpers_reject_what_they_should() {
    use keyword_pir_testkit::stats::{claim_not_refuted, rate_in};
    assert!(claim_not_refuted("a", 0, 2000, 1e-9).is_ok());
    assert!(claim_not_refuted("b", 200, 2000, 1e-3).is_err());
    assert!(rate_in("c", 128, 1 << 15, 2f64.powi(-10) / 4.0, 2f64.powi(-10)).is_err());
    assert!(rate_in("d", 32, 1 << 15, 2f64.powi(-10) / 4.0, 2f64.powi(-10)).is_ok());
}

#[test]
fn a_vacuous_pass_is_recorded_as_a_skip() {
    // `config_mismatch` without a `mismatch` constructor, W2 on an all-ones adapter and `sum_before_finalize`
    // without a hook have nothing to measure: they pass, and the skip is counted and printed (review #200,
    // #201). The counter is process-wide and other tests run in parallel, so it can only grow by at least one
    // per skip.
    let k = knobs("ctl-skips");
    let before = Knobs::skipped();
    passes(adapter::config_mismatch(&ToyBff::new(3, 32), None, &k));
    assert!(
        Knobs::skipped() > before,
        "config_mismatch skip not counted"
    );
    let before = Knobs::skipped();
    passes(capability::windowed_w2(&ToyBff::new(3, 32), &k));
    assert!(
        Knobs::skipped() > before,
        "W2 on all-ones coefficients not counted"
    );
    let before = Knobs::skipped();
    passes(additive::sum_before_finalize(&mock(), &k, None));
    assert!(
        Knobs::skipped() > before,
        "sum_before_finalize skip not counted"
    );
    // A W2 that does exercise a zero coefficient (the Ribbon band bits) is not a skip.
    passes(capability::windowed_w2(&ToyRibbon::new(32), &k));
}

#[test]
fn counting_with_a_probe_sees_the_work_a_pir_really_does() {
    // The plan-declared cells of `Counting` are the PIR's own claim; with the probe the cells actually
    // multiplied are measured, so a PIR that works on fewer cells than its plan says is visible.
    use keyword_pir_core::rand_core::SeedableRng;
    use keyword_pir_core::{BuildCtx, IndexPir, Seed};
    use keyword_pir_testkit::data::random_cells;
    use keyword_pir_testkit::wrappers::Counting;
    use rand_chacha::ChaCha20Rng;

    let run = |flaw: Option<Flaw>| -> (Vec<u64>, Vec<u64>) {
        let mut m = MockPir::new(8).with_lanes(4);
        if let Some(f) = flaw {
            m = m.with_flaw(f);
        }
        let pir = Counting::with_mock_probe(m);
        let c = pir.counters();
        let mut rng = ChaCha20Rng::seed_from_u64(1);
        let src = random_cells(pir.plain_space(), 3, 64, &mut rng).unwrap();
        let mut ctx = BuildCtx::new(Seed::from_u64(1));
        let mut s = pir.setup(src, &mut ctx, &mut rng).unwrap();
        c.reset();
        for i in [0u64, 40] {
            let (q, _) = pir.query(&s.public, &mut s.client, i, &mut rng).unwrap();
            pir.answer(&s.public, &s.server, &q).unwrap();
        }
        (c.cells_per_run(), c.measured_cells_per_run())
    };
    let (declared, measured) = run(None);
    assert_eq!(declared, vec![64, 64]);
    assert_eq!(
        measured, declared,
        "an honest mock works on what its plan says"
    );
    let (declared, measured) = run(Some(Flaw::ProcessesHalfRows));
    assert_eq!(declared, vec![64, 64], "the plan still claims every cell");
    assert_eq!(
        measured,
        vec![32, 32],
        "the flawed mock multiplies half the rows"
    );
}

#[test]
fn a_claimed_delta_above_2_pow_minus_30_is_tested_over_many_setups() {
    // D84 (7): failures of the keys of one build are not independent, so the statistical branch of
    // `present_decode` sums over 16 builds with fresh seeds.
    let k = knobs("ctl-present-stat");
    let honest = Lossy::new(ToyBff::new(3, 32), 0.05);
    passes(adapter::present_decode(&honest, &k));
    assert!(
        honest.encodes() > u64::from(adapter::STAT_SETUPS),
        "the statistical branch built only {} setups",
        honest.encodes()
    );
    // An adapter that loses 30 percent of its keys but claims 1 percent is refuted.
    let optimistic = Lossy::new(ToyBff::new(3, 32), 0.3).claiming(0.01);
    trips(
        adapter::present_decode(&optimistic, &k),
        FailureKind::PresentDecode,
    );
    // A negligible claim keeps the deterministic branch: one build, zero failures allowed.
    let tight = Lossy::new(ToyBff::new(3, 32), 0.0);
    passes(adapter::present_decode(&tight, &k));
    assert_eq!(tight.encodes(), 1);
}

mod wire_types {
    //! One `Wire` type per half of `wire_laws`: each breaks exactly one identity.
    use keyword_pir_core::wire::take;
    use keyword_pir_core::{Result, Wire};

    fn read(input: &mut &[u8]) -> Result<u32> {
        Ok(u32::from_le_bytes(
            take(input, 4)?.try_into().expect("4 bytes"),
        ))
    }
    macro_rules! wire_type {
        ($name:ident, encoded_len = $el:expr, decode = $dec:expr $(, from_bytes = $fb:expr)?) => {
            pub struct $name(pub u32);
            impl Wire for $name {
                fn payload_len(&self) -> usize {
                    4
                }
                fn encoded_len(&self) -> usize {
                    $el
                }
                fn encode_into(&self, out: &mut Vec<u8>) {
                    out.extend_from_slice(&self.0.to_le_bytes());
                }
                fn decode(input: &mut &[u8]) -> Result<Self> {
                    ($dec)(input)
                }
                $(fn from_bytes(bytes: &[u8]) -> Result<Self> {
                    ($fb)(bytes)
                })?
            }
        };
    }
    wire_type!(
        Honest,
        encoded_len = 4,
        decode = |i: &mut &[u8]| Ok(Honest(read(i)?))
    );
    wire_type!(
        LenLiar,
        encoded_len = 5,
        decode = |i: &mut &[u8]| Ok(LenLiar(read(i)?))
    );
    wire_type!(
        NotRoundTrip,
        encoded_len = 4,
        decode = |i: &mut &[u8]| Ok(NotRoundTrip(read(i)?.wrapping_add(1)))
    );
    // Reads what is there and pads with zeros: a truncated message decodes.
    wire_type!(
        AcceptsTruncated,
        encoded_len = 4,
        decode = |i: &mut &[u8]| {
            let n = i.len().min(4);
            let mut b = [0u8; 4];
            b[..n].copy_from_slice(&i[..n]);
            *i = &i[n..];
            Ok(AcceptsTruncated(u32::from_le_bytes(b)))
        }
    );
    // Ignores trailing bytes.
    wire_type!(
        AcceptsTrailing,
        encoded_len = 4,
        decode = |i: &mut &[u8]| Ok(AcceptsTrailing(read(i)?)),
        from_bytes = |mut b: &[u8]| Ok(AcceptsTrailing(read(&mut b)?))
    );
    // Panics on a long hostile input.
    wire_type!(
        PanicsOnHostile,
        encoded_len = 4,
        decode = |i: &mut &[u8]| {
            assert!(i.len() < 16, "decode trusts its input");
            Ok(PanicsOnHostile(read(i)?))
        }
    );
}

#[test]
fn every_half_of_wire_laws_has_a_control() {
    use keyword_pir_testkit::checks::wire_laws;
    use wire_types::*;
    wire_laws(&Honest(7)).unwrap();
    for (what, r, needle) in [
        ("encoded_len", wire_laws(&LenLiar(7)), "encoded_len"),
        (
            "round trip",
            wire_laws(&NotRoundTrip(7)),
            "encode(decode(b)) != b",
        ),
        (
            "truncation",
            wire_laws(&AcceptsTruncated(7)),
            "a truncated message decoded",
        ),
        (
            "trailing bytes",
            wire_laws(&AcceptsTrailing(7)),
            "trailing bytes decoded",
        ),
        (
            "hostile bytes",
            wire_laws(&PanicsOnHostile(7)),
            "hostile bytes panicked",
        ),
    ] {
        let e = r.expect_err(what);
        assert!(e.contains(needle), "{what}: {e}");
    }
}

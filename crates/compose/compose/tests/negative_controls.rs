//! Tests of the tests for the compose side (D84 (2)): compiler mutants, reduction mutants and the generic
//! keyword mutants must each trip the specific check, while the honest subject passes it.
use keyword_pir_compose::*;
use keyword_pir_core::*;
use keyword_pir_testkit::checks::{capability, compiler, keyword, linear_adapter};
use keyword_pir_testkit::rlwe::ToyRlwe;
use keyword_pir_testkit::toys::*;
use keyword_pir_testkit::wrappers::{KwFlaw, KwMutant};
use keyword_pir_testkit::*;

fn knobs(n: &str) -> Knobs {
    Knobs::new(n, Tier::Tiny)
}

#[track_caller]
fn trips(r: Check, want: FailureKind) {
    match r {
        Err(f) => assert_eq!(f.kind, want, "wrong kind: {f}"),
        Ok(()) => panic!("expected {want:?}, but the check passed"),
    }
}

/// `Interleave` that forgets to permute the coefficients with the cells (pitfall P3).
struct NoCoefficientPermutation<A: Windowed>(Interleave<A>, A);

impl<A: Windowed + Clone> NoCoefficientPermutation<A> {
    fn new(a: A) -> Self {
        NoCoefficientPermutation(Interleave::new(a.clone()), a)
    }
}

impl<A: Windowed> Adapter for NoCoefficientPermutation<A> {
    type Public = A::Public;
    type Private = A::Private;
    fn name(&self) -> String {
        "interleave-no-permutation".into()
    }
    fn probes(&self) -> usize {
        self.0.probes()
    }
    fn fingerprint_bits(&self) -> u32 {
        self.0.fingerprint_bits()
    }
    fn cell_width(&self, c: &PayloadCodec) -> u32 {
        self.0.cell_width(c)
    }
    fn encode(
        &self,
        kv: &dyn KvSource,
        c: &PayloadCodec,
        ctx: &mut BuildCtx,
    ) -> Result<Encoded<Self>> {
        let e = self.0.encode(kv, c, ctx)?;
        Ok(Encoded {
            db: e.db,
            public: e.public,
            private: e.private,
            report: e.report,
        })
    }
    fn codec(&self, pp: &Self::Public) -> PayloadCodec {
        self.0.codec(pp)
    }
    fn geometry(&self, pp: &Self::Public) -> Geometry {
        self.0.geometry(pp)
    }
    fn locate(&self, pp: &Self::Public, k: &[u8], o: &mut Vec<Probe>) {
        self.0.locate(pp, k, o);
    }
    fn decode(&self, pp: &Self::Public, k: &[u8], c: &[&[u16]]) -> Option<Vec<u8>> {
        self.0.decode(pp, k, c)
    }
    fn bounds(&self, pp: &Self::Public) -> AdapterBounds {
        self.0.bounds(pp)
    }
    fn plan(&self, s: StoreShape, c: &PayloadCodec) -> AdapterPlan {
        self.0.plan(s, c)
    }
}

impl<A: Windowed + SumDecode> SumDecode for NoCoefficientPermutation<A> {
    fn coefficients(&self, pp: &Self::Public, key: &[u8], out: &mut [u16]) {
        // the inner order, not the partition order
        self.1.coefficients(pp, key, out);
    }
    fn check(&self, pp: &Self::Public, key: &[u8], merged: &[u16]) -> Option<Vec<u8>> {
        self.0.check(pp, key, merged)
    }
}

#[test]
fn a_missing_coefficient_permutation_is_caught_by_the_ribbon_not_by_the_bff() {
    let k = knobs("ctl-perm");
    // All coefficients 1: an all-ones adapter hides the missing permutation.
    capability::sum_decode(&NoCoefficientPermutation::new(ToyBff::new(3, 32)), None, &k).unwrap();
    // The toy Ribbon has non-uniform coefficients and exposes it (D43a).
    trips(
        capability::sum_decode(
            &NoCoefficientPermutation::new(ToyRibbon::new(32)),
            Some(&NoCoefficientPermutation::new(ToyRibbon::new(8))),
            &k,
        ),
        FailureKind::SumDecode,
    );
    capability::sum_decode(
        &Interleave::new(ToyRibbon::new(32)),
        Some(&Interleave::new(ToyRibbon::new(8))),
        &k,
    )
    .unwrap();
}

#[test]
fn compiler_controls() {
    let k = knobs("ctl-compiler");
    // A compiled adapter that loses keys decodes unlike its inner adapter.
    let lossy = Lossy::new(Interleave::new(ToyBff::new(3, 32)), 0.2);
    trips(
        compiler::decodes_like_inner(&lossy, &Interleave::new(ToyBff::new(3, 32)), &k),
        FailureKind::CompilerDecode,
    );
    compiler::decodes_like_inner(
        &Interleave::new(ToyBff::new(3, 32)),
        &ToyBff::new(3, 32),
        &k,
    )
    .unwrap();
    // WholeRows: a stride that does not match the layout puts probes outside the row.
    let wr = WholeRows::new(ToyRibbon::new(32), RowShape::Kpir, 1).unwrap();
    compiler::wholerows_window(
        &wr,
        &ToyRibbon::new(32),
        &|pp: &WholeRowsPublic<_>| u64::from(pp.stride),
        &k,
    )
    .unwrap();
    trips(
        compiler::wholerows_window(
            &wr,
            &ToyRibbon::new(32),
            &|pp: &WholeRowsPublic<_>| 3 * u64::from(pp.stride),
            &k,
        ),
        FailureKind::RowWindow,
    );
}

/// `OneLane` that puts a coefficient 2 at every probe instead of `coef_j`.
struct OneLaneIgnoresCoefficients(OneLane<ToyRibbon>);

impl LinearAdapter for OneLaneIgnoresCoefficients {
    type Public = OneLanePublic<<ToyRibbon as Adapter>::Public>;
    type Private = ();
    fn name(&self) -> String {
        "onelane-ignores-coefficients".into()
    }
    fn fingerprint_bits(&self) -> u32 {
        self.0.fingerprint_bits()
    }
    fn cell_width(&self, c: &PayloadCodec) -> u32 {
        self.0.cell_width(c)
    }
    fn encode(
        &self,
        kv: &dyn KvSource,
        c: &PayloadCodec,
        ctx: &mut BuildCtx,
    ) -> Result<LinearEncoded<Self>> {
        let e = self.0.encode(kv, c, ctx)?;
        Ok(LinearEncoded {
            db: e.db,
            public: e.public,
            private: e.private,
            report: e.report,
        })
    }
    fn codec(&self, pp: &Self::Public) -> PayloadCodec {
        self.0.codec(pp)
    }
    fn geometry(&self, pp: &Self::Public) -> LinearGeometry {
        self.0.geometry(pp)
    }
    fn locate(&self, pp: &Self::Public, key: &[u8]) -> QueryVector {
        match self.0.locate(pp, key) {
            QueryVector::Sparse(s) => {
                QueryVector::Sparse(s.into_iter().map(|(r, _)| (r, 2)).collect())
            }
            x => x,
        }
    }
    fn decode(&self, pp: &Self::Public, key: &[u8], y: &[u16]) -> Option<Vec<u8>> {
        self.0.decode(pp, key, y)
    }
    fn bounds(&self, pp: &Self::Public) -> AdapterBounds {
        self.0.bounds(pp)
    }
    fn plan(&self, s: StoreShape, c: &PayloadCodec) -> LinearPlan {
        self.0.plan(s, c)
    }
}

#[test]
fn onelane_that_drops_coefficients_is_caught() {
    let k = knobs("ctl-onelane");
    let good = OneLane::new(ToyRibbon::new(32));
    compiler::onelane_matches_inner(
        &good,
        &ToyRibbon::new(32),
        &|pp: &OneLanePublic<_>| &pp.inner,
        &k,
    )
    .unwrap();
    let bad = OneLaneIgnoresCoefficients(OneLane::new(ToyRibbon::new(32)));
    trips(
        compiler::onelane_matches_inner(
            &bad,
            &ToyRibbon::new(32),
            &|pp: &OneLanePublic<_>| &pp.inner,
            &k,
        ),
        FailureKind::CompilerCoef,
    );
    trips(
        compiler::linear_decodes(&bad, &k),
        FailureKind::CompilerDecode,
    );
}

#[test]
fn linear_adapter_controls() {
    let k = knobs("ctl-linear-adapter");
    let flawed = |f| FlawedLinear::new(OneLane::new(ToyBff::new(3, 32)), f);
    let small = |f| FlawedLinear::new(OneLane::new(ToyBff::new(3, 8)), f);
    trips(
        linear_adapter::geometry_and_support(&flawed(LinearFlaw::LyingGeometry), &k),
        FailureKind::LinearGeometry,
    );
    trips(
        linear_adapter::present_decode(&flawed(LinearFlaw::BrokenDecode), &k),
        FailureKind::LinearDecode,
    );
    trips(
        linear_adapter::absent_fp_rate(
            &flawed(LinearFlaw::AcceptsGarbage),
            Some(&small(LinearFlaw::AcceptsGarbage)),
            &k,
        ),
        FailureKind::AbsentFp,
    );
    trips(
        linear_adapter::deterministic(&flawed(LinearFlaw::NondeterministicLocate), &k),
        FailureKind::Nondeterministic,
    );
    trips(
        linear_adapter::plan_matches_build(&flawed(LinearFlaw::BadPlan), &k),
        FailureKind::PlanMismatch,
    );
    // config_mismatch: an adapter configured with another arity must refuse the Public of the first one; one
    // that ignores the arity stored in Public decodes it. Linear `deterministic`, the master-seed half: a Public
    // that holds the build seed.
    let bff = |d: u32, f: Option<BffFlaw>| {
        let b = ToyBff::new(d, 32);
        OneLane::new(f.map_or(b.clone(), |f| b.with_flaw(f)))
    };
    linear_adapter::config_mismatch(&bff(3, None), Some(&bff(4, None)), &k).unwrap();
    trips(
        linear_adapter::config_mismatch(
            &bff(3, None),
            Some(&bff(4, Some(BffFlaw::IgnoreArity))),
            &k,
        ),
        FailureKind::ConfigMismatch,
    );
    linear_adapter::deterministic(&bff(3, None), &k).unwrap();
    trips(
        linear_adapter::deterministic(&bff(3, Some(BffFlaw::LeakMasterSeed)), &k),
        FailureKind::PublicLeak,
    );
    // A claimed delta above 2^-30 is tested over many setups (D84 (7)).
    let lossy = |claim: f64| OneLane::new(Lossy::new(ToyBff::new(3, 32), 0.3).claiming(claim));
    linear_adapter::present_decode(&lossy(0.3), &k).unwrap();
    trips(
        linear_adapter::present_decode(&lossy(0.01), &k),
        FailureKind::LinearDecode,
    );
    // The honest wrapper-free adapter passes the same checks.
    let good = OneLane::new(ToyBff::new(3, 32));
    linear_adapter::geometry_and_support(&good, &k).unwrap();
    linear_adapter::present_decode(&good, &k).unwrap();
}

/// A linear adapter whose `Public` keeps a flag that the wire encoding drops: `locate` of the decoded `Public`
/// differs from `locate` of the built one (the Public round-trip half of linear `deterministic`, #198).
struct ForgetsOnTheWire(OneLane<ToyBff>);

#[derive(Clone)]
struct Forgetful {
    inner: OneLanePublic<BffPublic>,
    built_here: bool,
}

impl Wire for Forgetful {
    fn payload_len(&self) -> usize {
        self.inner.payload_len()
    }
    fn encoded_len(&self) -> usize {
        self.inner.encoded_len()
    }
    fn encode_into(&self, out: &mut Vec<u8>) {
        self.inner.encode_into(out);
    }
    fn decode(input: &mut &[u8]) -> Result<Self> {
        Ok(Forgetful {
            inner: OneLanePublic::decode(input)?,
            built_here: false,
        })
    }
}

impl LinearAdapter for ForgetsOnTheWire {
    type Public = Forgetful;
    type Private = ();

    fn name(&self) -> String {
        self.0.name()
    }
    fn fingerprint_bits(&self) -> u32 {
        self.0.fingerprint_bits()
    }
    fn cell_width(&self, codec: &PayloadCodec) -> u32 {
        self.0.cell_width(codec)
    }
    fn encode(
        &self,
        kv: &dyn KvSource,
        codec: &PayloadCodec,
        ctx: &mut BuildCtx,
    ) -> Result<LinearEncoded<Self>> {
        let e = self.0.encode(kv, codec, ctx)?;
        Ok(LinearEncoded {
            db: e.db,
            public: Forgetful {
                inner: e.public,
                built_here: true,
            },
            private: (),
            report: e.report,
        })
    }
    fn codec(&self, pp: &Forgetful) -> PayloadCodec {
        self.0.codec(&pp.inner)
    }
    fn geometry(&self, pp: &Forgetful) -> LinearGeometry {
        self.0.geometry(&pp.inner)
    }
    fn locate(&self, pp: &Forgetful, key: &[u8]) -> QueryVector {
        if pp.built_here {
            self.0.locate(&pp.inner, key)
        } else {
            QueryVector::Unit(0)
        }
    }
    fn decode(&self, pp: &Forgetful, key: &[u8], y: &[u16]) -> Option<Vec<u8>> {
        self.0.decode(&pp.inner, key, y)
    }
    fn bounds(&self, pp: &Forgetful) -> AdapterBounds {
        self.0.bounds(&pp.inner)
    }
    fn plan(&self, shape: StoreShape, codec: &PayloadCodec) -> LinearPlan {
        self.0.plan(shape, codec)
    }
}

#[test]
fn linear_deterministic_catches_a_public_that_forgets_on_the_wire() {
    let k = knobs("ctl-linear-public-roundtrip");
    trips(
        linear_adapter::deterministic(&ForgetsOnTheWire(OneLane::new(ToyBff::new(3, 32))), &k),
        FailureKind::PublicNotPublic,
    );
    linear_adapter::deterministic(&OneLane::new(ToyBff::new(3, 32)), &k).unwrap();
}

type Part = PartiteReduction<MockPir, Interleave<ToyBff>>;

fn part() -> Part {
    PartiteReduction::new(MockPir::new(8), Interleave::new(ToyBff::default()))
}

/// D144: over a client-keyed index PIR the keyword-level `setup_is_pure` takes its keyed variant through
/// `KeywordPir::index_caps`: the honest keyed construction passes, a key that leaks into `Public` and a reduction
/// that draws the build seed from the client rng still trip it.
#[test]
fn keyed_keyword_setup_is_pure() {
    use keyword_pir_testkit::mock::Flaw;
    let k = knobs("ctl-keyed-keyword");
    let keyed = |flaw: Option<Flaw>| {
        let pir = MockPir::new(8).keyed();
        PartiteReduction::new(
            match flaw {
                Some(f) => pir.with_flaw(f),
                None => pir,
            },
            Interleave::new(ToyBff::default()),
        )
    };
    assert!(keyed(None).index_caps().contains(Caps::CLIENT_KEYS));
    assert!(!part().index_caps().contains(Caps::CLIENT_KEYS));
    // The one-time upload reaches the cost report (one evaluation key per instance), and only for a keyed PIR.
    let store = StoreShape {
        m: 100,
        value_bytes: 16,
    };
    let up = keyed(None).plan(&store).unwrap().cost;
    assert_eq!(up.upload_bytes, 8 * u64::from(up.instances));
    assert_eq!(part().plan(&store).unwrap().cost.upload_bytes, 0);
    keyword::setup_is_pure(&keyed(None), &k).unwrap();
    trips(
        keyword::setup_is_pure(&keyed(Some(Flaw::KeyInPublic)), &k),
        FailureKind::SetupImpure,
    );
    trips(
        keyword::setup_is_pure(&KwMutant::new(keyed(None), KwFlaw::SetupSeedFromRng), &k),
        FailureKind::SetupImpure,
    );
}

#[test]
fn keyword_mutants_trip_their_checks() {
    let k = knobs("ctl-keyword");
    let m = |f| KwMutant::new(part(), f);
    keyword::costs_match_wire(&part(), &k, None).unwrap();
    trips(
        keyword::costs_match_wire(&m(KwFlaw::LyingCost), &k, None),
        FailureKind::KwCosts,
    );
    keyword::bounds_formula(&part(), &k).unwrap();
    trips(
        keyword::bounds_formula(&m(KwFlaw::LyingBounds), &k),
        FailureKind::KwBounds,
    );
    keyword::transcript_deterministic(&part(), &k).unwrap();
    trips(
        keyword::transcript_deterministic(&m(KwFlaw::NondetQuery), &k),
        FailureKind::KwDeterminism,
    );
    keyword::client_from_bytes(&part(), &k).unwrap();
    trips(
        keyword::client_from_bytes(&m(KwFlaw::ClientInitBroken), &k),
        FailureKind::KwClient,
    );
    keyword::e2e(&part(), &k).unwrap();
    trips(
        keyword::e2e(&m(KwFlaw::AbsentAccepted), &k),
        FailureKind::KwE2e,
    );
    keyword::setup_is_pure(&part(), &k).unwrap();
    trips(
        keyword::setup_is_pure(&m(KwFlaw::SetupSeedFromRng), &k),
        FailureKind::SetupImpure,
    );
    keyword::absent_never_panics(&part(), &k).unwrap();
    trips(
        keyword::absent_never_panics(&m(KwFlaw::PanicOnAbsent), &k),
        FailureKind::KwAbsent,
    );
    keyword::query_shape_independent(&part(), &k).unwrap();
    trips(
        keyword::query_shape_independent(&m(KwFlaw::LeakyShape), &k),
        FailureKind::KwShape,
    );
}

#[test]
fn a_pir_that_processes_fewer_cells_than_its_plan_claims_fails_costs() {
    // The declared cells come from the plan, so only the cell probe can see this.
    use keyword_pir_testkit::mock::Flaw;
    use keyword_pir_testkit::wrappers::Counting;
    let k = knobs("ctl-cells");
    let red = |m: MockPir| {
        PartiteReduction::new(
            Counting::with_mock_probe(m),
            Interleave::new(ToyBff::default()),
        )
    };
    let honest = red(MockPir::new(8));
    let c = honest.pir().counters();
    keyword::costs_match_wire(&honest, &k, Some(c)).unwrap();
    let flawed = red(MockPir::new(8).with_flaw(Flaw::ProcessesHalfRows));
    let c = flawed.pir().counters();
    trips(
        keyword::costs_match_wire(&flawed, &k, Some(c)),
        FailureKind::KwCosts,
    );
}

#[test]
fn a_reduction_that_sums_finished_answers_fails_e2e() {
    let k = knobs("ctl-hom");
    let good =
        HomomorphicReduction::new(ToyRlwe::new(8), Interleave::new(ToyBff::default())).unwrap();
    keyword::e2e(&good, &k).unwrap();
    let bad = HomomorphicReduction::new(
        ToyRlwe::new(8).broken_aggregate(),
        Interleave::new(ToyBff::default()),
    )
    .unwrap();
    trips(keyword::e2e(&bad, &k), FailureKind::KwE2e);
}

#[test]
fn a_planned_cost_that_misses_the_built_bytes_is_caught() {
    // A lane placement plans its shape from a model: with tolerance 0 the byte columns drift and are flagged.
    use keyword_pir_core::lane::RhoPolicy;
    let k = knobs("ctl-plan");
    let red = LinearReduction::new(
        MockPir::new(8),
        LanePlacement::any_lane(
            ToyRibbonLane::new(),
            2,
            0,
            RhoPolicy::FitSquare { fill: 0.9 },
        )
        .unwrap(),
    )
    .unwrap();
    trips(keyword::plan_vs_built(&red, &k), FailureKind::KwCosts);
    let mut loose = knobs("ctl-plan");
    loose.plan_tolerance = 0.5;
    keyword::plan_vs_built(&red, &loose).unwrap();
    // Per column (#204): a column held to its own tolerance of 0 trips although the global one is loose ...
    let mut strict = knobs("ctl-plan");
    strict.plan_tolerance = 0.5;
    strict.column_tolerance = vec![
        ("query_bytes", 0.0),
        ("answer_bytes", 0.0),
        ("hint_bytes", 0.0),
    ];
    trips(keyword::plan_vs_built(&red, &strict), FailureKind::KwCosts);
    // ... and a loose column passes under a global tolerance of 0 (the columns that drift are loosened one by one).
    let mut per_column = knobs("ctl-plan");
    per_column.column_tolerance = vec![
        ("query_bytes", 0.5),
        ("answer_bytes", 0.5),
        ("hint_bytes", 0.5),
    ];
    keyword::plan_vs_built(&red, &per_column).unwrap();
    assert_eq!(per_column.tolerance_of("query_bytes"), 0.5);
    assert_eq!(per_column.tolerance_of("n_cells"), 0.0);
}

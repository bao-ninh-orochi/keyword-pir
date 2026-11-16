//! Sigma_hom's planned bounds carry the same labelled sub-Gaussian form as the built ones (review R4): before
//! this, `plan` set `alt: None` while `bounds(pp)` used `log2_correctness_sum_alt`, so a plan could not show the
//! second form a built instance shows. The PIR below is a mock that records its alt form as a fixed offset of
//! the paper form, through both the planned and the built hook; the LWE instance of the same property is
//! `plan_sum_alt_equals_the_built_alt` in `keyword-pir-lwe`.
mod support;
use keyword_pir_compose::*;
use keyword_pir_core::rand_core::CryptoRng;
use keyword_pir_core::*;
use keyword_pir_testkit::MockPir;
use keyword_pir_testkit::toys::*;
use support::*;

/// Label of the second form of the default instance.
const LABEL: &str = "subgaussian";

/// Exactly `MockPir`, plus a second sum form one bit below the paper form, reported under the given label.
#[derive(Clone, Debug)]
struct WithAlt(MockPir, &'static str);

fn below(v: Log2Prob) -> Result<Log2Prob> {
    Log2Prob::new(v.log2() - 1.0)
}

fn rewrap(s: PirSetup<MockPir>) -> PirSetup<WithAlt> {
    PirSetup {
        public: s.public,
        client: s.client,
        server: s.server,
    }
}

impl IndexPir for WithAlt {
    type Public = <MockPir as IndexPir>::Public;
    type ClientPriv = <MockPir as IndexPir>::ClientPriv;
    type ServerDb = <MockPir as IndexPir>::ServerDb;
    type Query = <MockPir as IndexPir>::Query;
    type QueryState = <MockPir as IndexPir>::QueryState;
    type Answer = <MockPir as IndexPir>::Answer;

    fn info(&self) -> PirInfo {
        self.0.info()
    }
    fn plain_space(&self) -> PlainSpace {
        self.0.plain_space()
    }
    fn plan(&self, shape: &DbShape) -> Result<Plan> {
        self.0.plan(shape)
    }
    fn plan_for(&self, pp: &Self::Public) -> Result<Plan> {
        self.0.plan_for(pp)
    }
    fn requires_equal_parts(&self) -> bool {
        self.0.requires_equal_parts()
    }
    fn setup<R: CryptoRng + ?Sized>(
        &self,
        db: CellArray,
        ctx: &mut BuildCtx,
        rng: &mut R,
    ) -> Result<PirSetup<Self>> {
        Ok(rewrap(self.0.setup(db, ctx, rng)?))
    }
    fn client_init(&self, pp: &Self::Public) -> Result<Self::ClientPriv> {
        self.0.client_init(pp)
    }
    fn query<R: CryptoRng + ?Sized>(
        &self,
        pp: &Self::Public,
        cpriv: &mut Self::ClientPriv,
        index: u64,
        rng: &mut R,
    ) -> Result<(Self::Query, Self::QueryState)> {
        self.0.query(pp, cpriv, index, rng)
    }
    fn answer(
        &self,
        pp: &Self::Public,
        db: &Self::ServerDb,
        query: &Self::Query,
    ) -> Result<Self::Answer> {
        self.0.answer(pp, db, query)
    }
    fn recover(
        &self,
        pp: &Self::Public,
        cpriv: &mut Self::ClientPriv,
        state: Self::QueryState,
        answer: &Self::Answer,
    ) -> Result<Vec<u16>> {
        self.0.recover(pp, cpriv, state, answer)
    }
    fn sizes(&self, pp: &Self::Public) -> Result<Sizes> {
        IndexPir::sizes(&self.0, pp)
    }
    fn log2_correctness(&self, pp: &Self::Public) -> Result<Log2Prob> {
        self.0.log2_correctness(pp)
    }
}

impl AdditivePir for WithAlt {
    type Partial = <MockPir as AdditivePir>::Partial;

    fn additive_available(&self) -> Result<()> {
        self.0.additive_available()
    }
    fn alignment_hint(&self) -> AlignmentHint {
        self.0.alignment_hint()
    }
    fn plan_sum(&self, shapes: &[DbShape]) -> Result<Log2Prob> {
        self.0.plan_sum(shapes)
    }
    fn plan_sum_alt(&self, shapes: &[DbShape]) -> Result<Option<(&'static str, Log2Prob)>> {
        Ok(Some((self.1, below(self.0.plan_sum(shapes)?)?)))
    }
    fn answer_partial(
        &self,
        pp: &Self::Public,
        db: &Self::ServerDb,
        q: &Self::Query,
    ) -> Result<Self::Partial> {
        self.0.answer_partial(pp, db, q)
    }
    fn finalize(&self, pp: &Self::Public, partial: Self::Partial) -> Result<Self::Answer> {
        self.0.finalize(pp, partial)
    }
    fn aggregate(
        &self,
        pps: &[&Self::Public],
        partials: Vec<Self::Partial>,
    ) -> Result<Self::Answer> {
        self.0.aggregate(pps, partials)
    }
    fn recover_sum(
        &self,
        pps: &[&Self::Public],
        cprivs: &mut [&mut Self::ClientPriv],
        states: Vec<Self::QueryState>,
        answer: &Self::Answer,
        slot: u32,
    ) -> Result<Vec<u16>> {
        self.0.recover_sum(pps, cprivs, states, answer, slot)
    }
    fn alignment(&self, pp: &Self::Public) -> Result<Alignment> {
        self.0.alignment(pp)
    }
    fn merge_slot(&self, pp: &Self::Public, index: u64) -> Result<u32> {
        self.0.merge_slot(pp, index)
    }
    fn log2_correctness_sum(&self, pps: &[&Self::Public]) -> Result<Log2Prob> {
        self.0.log2_correctness_sum(pps)
    }
    fn log2_correctness_sum_alt(
        &self,
        pps: &[&Self::Public],
    ) -> Result<Option<(&'static str, Log2Prob)>> {
        Ok(Some((self.1, below(self.0.log2_correctness_sum(pps)?)?)))
    }
}

fn delta_hom_term(b: &Bounds) -> BoundTerm {
    b.delta
        .terms
        .iter()
        .find(|t| t.name == "delta_hom")
        .expect("a delta_hom term")
        .clone()
}

#[test]
fn the_planned_delta_hom_carries_the_alt_form_the_built_one_shows() {
    let red = HomomorphicReduction::new(
        WithAlt(MockPir::new(8), LABEL),
        Interleave::new(ToyBff::new(3, 32)),
    )
    .unwrap();
    let m = 120usize;
    let (kv, s) = setup(&red, m, 1);
    let built = delta_hom_term(&red.bounds(&s.public).unwrap());
    let planned = delta_hom_term(
        &red.plan(&StoreShape {
            m: m as u64,
            value_bytes: u32::try_from(kv.value_len()).unwrap(),
        })
        .unwrap()
        .bounds,
    );
    assert!(built.alt.is_some(), "the built bound shows the alt form");
    assert_eq!(planned.alt, built.alt);
    assert_eq!(planned.value, built.value);
}

#[test]
fn a_pir_without_a_second_form_plans_none() {
    let red =
        HomomorphicReduction::new(MockPir::new(8), Interleave::new(ToyBff::new(3, 32))).unwrap();
    let planned = delta_hom_term(
        &red.plan(&StoreShape {
            m: 120,
            value_bytes: 16,
        })
        .unwrap()
        .bounds,
    );
    assert_eq!(planned.alt, None);
}

/// #112: the label a PIR reports for its second form reaches `Bounds`; it is not relabelled sub-Gaussian.
#[test]
fn the_alt_label_of_the_pir_reaches_the_bounds() {
    for (name, want) in [
        ("subgaussian", BoundLabel::SubGaussian),
        ("paper", BoundLabel::Paper),
    ] {
        let red = HomomorphicReduction::new(
            WithAlt(MockPir::new(8), name),
            Interleave::new(ToyBff::new(3, 32)),
        )
        .unwrap();
        let (kv, s) = setup(&red, 120, 1);
        let built = delta_hom_term(&red.bounds(&s.public).unwrap());
        assert_eq!(built.alt.unwrap().0, want, "{name}, built");
        let planned = delta_hom_term(
            &red.plan(&StoreShape {
                m: 120,
                value_bytes: u32::try_from(kv.value_len()).unwrap(),
            })
            .unwrap()
            .bounds,
        );
        assert_eq!(planned.alt.unwrap().0, want, "{name}, planned");
    }
}

/// A form name that no `BoundLabel` denotes is refused, not relabelled.
#[test]
fn an_unknown_alt_label_is_refused() {
    let red = HomomorphicReduction::new(
        WithAlt(MockPir::new(8), "mystery"),
        Interleave::new(ToyBff::new(3, 32)),
    )
    .unwrap();
    let (_kv, s) = setup(&red, 120, 1);
    assert!(red.bounds(&s.public).is_err());
}

#[test]
fn bound_label_names_round_trip() {
    for l in [BoundLabel::Paper, BoundLabel::SubGaussian] {
        assert_eq!(BoundLabel::from_name(l.name()), Some(l));
    }
    assert_eq!(BoundLabel::from_name("bernstein"), Some(BoundLabel::Paper));
    assert_eq!(BoundLabel::from_name("gaussian"), Some(BoundLabel::Paper));
    assert_eq!(BoundLabel::from_name("subgaussian "), None);
}

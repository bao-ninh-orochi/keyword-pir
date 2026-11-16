//! The three PIR trait impls of `DynPir`.

use super::*;
use crate::wire::{DynPublic, Msg};
use keyword_pir_core::rand_core::CryptoRng;
use keyword_pir_core::{
    AdditivePir, Alignment, AlignmentHint, BoundLabel, BuildCtx, Caps, CellArray, CellMatrix,
    DbShape, IndexPir, LinearAnswerPir, Log2Prob, MatrixShape, PirInfo, PirSetup, PlainSpace, Plan,
    QueryVector, Result, RngRef, Sizes,
};

impl IndexPir for DynPir {
    type Public = DynPublic;
    type ClientPriv = ClientBox;
    type ServerDb = ServerBox;
    type Query = Msg;
    type QueryState = StateBox;
    type Answer = Msg;

    /// The wrapped PIR's metadata, with `ADDITIVE` and `LINEAR_ANSWER` set exactly as declared on the builder.
    fn info(&self) -> PirInfo {
        let mut info = self.core.info();
        // Every flag of the wrapped PIR survives, those added to `Caps` later included; only the two this
        // wrapper declares itself are replaced.
        let mut caps = info
            .caps
            .difference(Caps::ADDITIVE.union(Caps::LINEAR_ANSWER));
        if self.has_additive() {
            caps |= Caps::ADDITIVE;
        }
        if self.has_linear() {
            caps |= Caps::LINEAR_ANSWER;
        }
        info.caps = caps;
        info
    }
    fn plain_space(&self) -> PlainSpace {
        self.core.plain_space()
    }
    fn plan(&self, shape: &DbShape) -> Result<Plan> {
        self.core.plan(shape)
    }
    fn plan_for(&self, pp: &DynPublic) -> Result<Plan> {
        self.core.plan_for(pp)
    }
    fn requires_equal_parts(&self) -> bool {
        self.core.requires_equal_parts()
    }
    fn setup<R: CryptoRng + ?Sized>(
        &self,
        db: CellArray,
        ctx: &mut BuildCtx,
        rng: &mut R,
    ) -> Result<PirSetup<Self>> {
        let s = self.core.setup(db, ctx, &mut RngRef(rng))?;
        Ok(PirSetup {
            public: s.public,
            client: s.client,
            server: s.server,
        })
    }
    fn client_init(&self, pp: &DynPublic) -> Result<ClientBox> {
        self.core.client_init(pp)
    }
    fn query<R: CryptoRng + ?Sized>(
        &self,
        pp: &DynPublic,
        cpriv: &mut ClientBox,
        index: u64,
        rng: &mut R,
    ) -> Result<(Msg, StateBox)> {
        self.core.query(pp, cpriv, index, &mut RngRef(rng))
    }
    fn answer(&self, pp: &DynPublic, db: &ServerBox, query: &Msg) -> Result<Msg> {
        self.core.answer(pp, &**db, query)
    }
    fn recover(
        &self,
        pp: &DynPublic,
        cpriv: &mut ClientBox,
        state: StateBox,
        answer: &Msg,
    ) -> Result<Vec<u16>> {
        self.core.recover(pp, cpriv, state, answer)
    }
    fn sizes(&self, pp: &DynPublic) -> Result<Sizes> {
        self.core.sizes(pp)
    }
    fn log2_correctness(&self, pp: &DynPublic) -> Result<Log2Prob> {
        self.core.log2_correctness(pp)
    }
}

impl AdditivePir for DynPir {
    type Partial = PartialBox;

    fn additive_available(&self) -> Result<()> {
        self.add()?.available()
    }
    fn alignment_hint(&self) -> AlignmentHint {
        self.add
            .as_ref()
            .map_or(AlignmentHint::MayPack, |a| a.alignment_hint())
    }
    fn plan_sum(&self, shapes: &[DbShape]) -> Result<Log2Prob> {
        self.add()?.plan_sum(shapes)
    }
    fn plan_sum_alt(&self, shapes: &[DbShape]) -> Result<Option<(BoundLabel, Log2Prob)>> {
        self.add()?.plan_sum_alt(shapes)
    }
    fn answer_partial(&self, pp: &DynPublic, db: &ServerBox, q: &Msg) -> Result<PartialBox> {
        self.add()?.answer_partial(pp, &**db, q)
    }
    fn finalize(&self, pp: &DynPublic, partial: PartialBox) -> Result<Msg> {
        self.add()?.finalize(pp, partial)
    }
    fn aggregate(&self, pps: &[&DynPublic], partials: Vec<PartialBox>) -> Result<Msg> {
        self.add()?.aggregate(pps, partials)
    }
    fn recover_sum(
        &self,
        pps: &[&DynPublic],
        cprivs: &mut [&mut ClientBox],
        states: Vec<StateBox>,
        answer: &Msg,
        slot: u32,
    ) -> Result<Vec<u16>> {
        self.add()?.recover_sum(pps, cprivs, states, answer, slot)
    }
    fn alignment(&self, pp: &DynPublic) -> Result<Alignment> {
        self.add()?.alignment(pp)
    }
    fn merge_slot(&self, pp: &DynPublic, index: u64) -> Result<u32> {
        self.add()?.merge_slot(pp, index)
    }
    fn log2_correctness_sum(&self, pps: &[&DynPublic]) -> Result<Log2Prob> {
        self.add()?.log2_correctness_sum(pps)
    }
    fn log2_correctness_sum_alt(
        &self,
        pps: &[&DynPublic],
    ) -> Result<Option<(BoundLabel, Log2Prob)>> {
        self.add()?.log2_correctness_sum_alt(pps)
    }
}

impl LinearAnswerPir for DynPir {
    fn linear_available(&self) -> Result<()> {
        self.lin()?.available()
    }
    fn plan_matrix(&self, shape: &MatrixShape) -> Result<Plan> {
        self.lin()?.plan_matrix(shape)
    }
    fn setup_matrix<R: CryptoRng + ?Sized>(
        &self,
        db: CellMatrix,
        ctx: &mut BuildCtx,
        rng: &mut R,
    ) -> Result<PirSetup<Self>> {
        let s = self.lin()?.setup_matrix(db, ctx, &mut RngRef(rng))?;
        Ok(PirSetup {
            public: s.public,
            client: s.client,
            server: s.server,
        })
    }
    fn query_vector<R: CryptoRng + ?Sized>(
        &self,
        pp: &DynPublic,
        cpriv: &mut ClientBox,
        x: &QueryVector,
        rng: &mut R,
    ) -> Result<(Msg, StateBox)> {
        self.lin()?.query_vector(pp, cpriv, x, &mut RngRef(rng))
    }
    fn recover_vector(
        &self,
        pp: &DynPublic,
        cpriv: &mut ClientBox,
        state: StateBox,
        answer: &Msg,
    ) -> Result<Vec<u16>> {
        self.lin()?.recover_vector(pp, cpriv, state, answer)
    }
    fn matrix_shape(&self, pp: &DynPublic) -> Result<MatrixShape> {
        self.lin()?.matrix_shape(pp)
    }
    fn log2_correctness_vector(&self, pp: &DynPublic) -> Result<Log2Prob> {
        self.lin()?.log2_correctness_vector(pp)
    }
}

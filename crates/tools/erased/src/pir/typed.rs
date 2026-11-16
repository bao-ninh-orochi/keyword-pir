//! The typed-to-erased adapters: `CoreImpl`, `AddImpl` and `LinImpl`.

use super::*;
use crate::wire::{DynPublic, Msg, bind_as};
use keyword_pir_core::rand_core::CryptoRng;
use keyword_pir_core::{
    AdditivePir, Alignment, AlignmentHint, BoundLabel, BuildCtx, CellArray, CellMatrix, DbShape,
    IndexPir, LinearAnswerPir, Log2Prob, MatrixShape, PirInfo, PirSetup, PlainSpace, Plan,
    QueryVector, Result, Sizes,
};
use std::any::Any;

fn erase_setup<P: IndexPir>(s: PirSetup<P>) -> ErasedSetup {
    ErasedSetup {
        public: DynPublic::bound(s.public),
        client: Box::new(s.client),
        server: Box::new(s.server),
    }
}

pub(super) struct CoreImpl<P>(pub(super) Arc<P>);

impl<P: IndexPir + Send + Sync + 'static> ErasedCore for CoreImpl<P> {
    fn info(&self) -> PirInfo {
        self.0.info()
    }
    fn plain_space(&self) -> PlainSpace {
        self.0.plain_space()
    }
    fn plan(&self, shape: &DbShape) -> Result<Plan> {
        self.0.plan(shape)
    }
    fn plan_for(&self, pp: &DynPublic) -> Result<Plan> {
        self.0.plan_for(pp.borrow::<P::Public>()?)
    }
    fn requires_equal_parts(&self) -> bool {
        self.0.requires_equal_parts()
    }
    fn setup(
        &self,
        db: CellArray,
        ctx: &mut BuildCtx,
        rng: &mut dyn CryptoRng,
    ) -> Result<ErasedSetup> {
        Ok(erase_setup(self.0.setup(db, ctx, rng)?))
    }
    fn client_init(&self, pp: &DynPublic) -> Result<ClientBox> {
        Ok(Box::new(self.0.client_init(pp.borrow::<P::Public>()?)?))
    }
    fn query(
        &self,
        pp: &DynPublic,
        c: &mut ClientBox,
        index: u64,
        rng: &mut dyn CryptoRng,
    ) -> Result<(Msg, StateBox)> {
        let (q, st) = self.0.query(
            pp.borrow::<P::Public>()?,
            client_mut::<P::ClientPriv>(c)?,
            index,
            rng,
        )?;
        Ok((Msg::typed(q), Box::new(st)))
    }
    fn answer(&self, pp: &DynPublic, db: &(dyn Any + Send + Sync), q: &Msg) -> Result<Msg> {
        let q = q.decoded::<P::Query>()?;
        let a = self.0.answer(
            pp.borrow::<P::Public>()?,
            server_ref::<P::ServerDb>(db)?,
            &q,
        )?;
        Ok(Msg::typed(a))
    }
    fn recover(
        &self,
        pp: &DynPublic,
        c: &mut ClientBox,
        st: StateBox,
        a: &Msg,
    ) -> Result<Vec<u16>> {
        let st = take_box::<P::QueryState>(st, "query state of another PIR")?;
        let a = a.decoded::<P::Answer>()?;
        self.0.recover(
            pp.borrow::<P::Public>()?,
            client_mut::<P::ClientPriv>(c)?,
            st,
            &a,
        )
    }
    fn sizes(&self, pp: &DynPublic) -> Result<Sizes> {
        self.0.sizes(pp.borrow::<P::Public>()?)
    }
    fn log2_correctness(&self, pp: &DynPublic) -> Result<Log2Prob> {
        self.0.log2_correctness(pp.borrow::<P::Public>()?)
    }
    fn bind_public(&self, bytes: &[u8]) -> Result<DynPublic> {
        bind_as::<P::Public>(bytes, |_| Ok(()), |pp| self.0.plan_for(pp).map(drop))
    }
}

fn publics<'a, P: IndexPir>(pps: &[&'a DynPublic]) -> Result<Vec<&'a P::Public>> {
    pps.iter().map(|p| p.borrow::<P::Public>()).collect()
}

pub(super) struct AddImpl<P>(pub(super) Arc<P>);

impl<P: AdditivePir + Send + Sync + 'static> ErasedAdditive for AddImpl<P> {
    fn available(&self) -> Result<()> {
        self.0.additive_available()
    }
    fn alignment_hint(&self) -> AlignmentHint {
        self.0.alignment_hint()
    }
    fn plan_sum(&self, shapes: &[DbShape]) -> Result<Log2Prob> {
        self.0.plan_sum(shapes)
    }
    fn plan_sum_alt(&self, shapes: &[DbShape]) -> Result<Option<(BoundLabel, Log2Prob)>> {
        self.0.plan_sum_alt(shapes)
    }
    fn answer_partial(
        &self,
        pp: &DynPublic,
        db: &(dyn Any + Send + Sync),
        q: &Msg,
    ) -> Result<PartialBox> {
        let q = q.decoded::<P::Query>()?;
        let part = self.0.answer_partial(
            pp.borrow::<P::Public>()?,
            server_ref::<P::ServerDb>(db)?,
            &q,
        )?;
        Ok(Box::new(part))
    }
    fn finalize(&self, pp: &DynPublic, partial: PartialBox) -> Result<Msg> {
        let partial = take_box::<P::Partial>(partial, "partial of another PIR")?;
        Ok(Msg::typed(
            self.0.finalize(pp.borrow::<P::Public>()?, partial)?,
        ))
    }
    fn aggregate(&self, pps: &[&DynPublic], partials: Vec<PartialBox>) -> Result<Msg> {
        let pps = publics::<P>(pps)?;
        let partials = partials
            .into_iter()
            .map(|b| take_box::<P::Partial>(b, "partial of another PIR"))
            .collect::<Result<Vec<_>>>()?;
        Ok(Msg::typed(self.0.aggregate(&pps, partials)?))
    }
    fn recover_sum(
        &self,
        pps: &[&DynPublic],
        cprivs: &mut [&mut ClientBox],
        states: Vec<StateBox>,
        answer: &Msg,
        slot: u32,
    ) -> Result<Vec<u16>> {
        let pps = publics::<P>(pps)?;
        let mut cps = cprivs
            .iter_mut()
            .map(|c| client_mut::<P::ClientPriv>(c))
            .collect::<Result<Vec<_>>>()?;
        let states = states
            .into_iter()
            .map(|b| take_box::<P::QueryState>(b, "query state of another PIR"))
            .collect::<Result<Vec<_>>>()?;
        let answer = answer.decoded::<P::Answer>()?;
        self.0.recover_sum(&pps, &mut cps, states, &answer, slot)
    }
    fn alignment(&self, pp: &DynPublic) -> Result<Alignment> {
        self.0.alignment(pp.borrow::<P::Public>()?)
    }
    fn merge_slot(&self, pp: &DynPublic, index: u64) -> Result<u32> {
        self.0.merge_slot(pp.borrow::<P::Public>()?, index)
    }
    fn log2_correctness_sum(&self, pps: &[&DynPublic]) -> Result<Log2Prob> {
        self.0.log2_correctness_sum(&publics::<P>(pps)?)
    }
    fn log2_correctness_sum_alt(
        &self,
        pps: &[&DynPublic],
    ) -> Result<Option<(BoundLabel, Log2Prob)>> {
        self.0.log2_correctness_sum_alt(&publics::<P>(pps)?)
    }
}

pub(super) struct LinImpl<P>(pub(super) Arc<P>);

impl<P: LinearAnswerPir + Send + Sync + 'static> ErasedLinear for LinImpl<P> {
    fn available(&self) -> Result<()> {
        self.0.linear_available()
    }
    fn plan_matrix(&self, shape: &MatrixShape) -> Result<Plan> {
        self.0.plan_matrix(shape)
    }
    fn setup_matrix(
        &self,
        db: CellMatrix,
        ctx: &mut BuildCtx,
        rng: &mut dyn CryptoRng,
    ) -> Result<ErasedSetup> {
        Ok(erase_setup(self.0.setup_matrix(db, ctx, rng)?))
    }
    fn query_vector(
        &self,
        pp: &DynPublic,
        c: &mut ClientBox,
        x: &QueryVector,
        rng: &mut dyn CryptoRng,
    ) -> Result<(Msg, StateBox)> {
        let (q, st) = self.0.query_vector(
            pp.borrow::<P::Public>()?,
            client_mut::<P::ClientPriv>(c)?,
            x,
            rng,
        )?;
        Ok((Msg::typed(q), Box::new(st)))
    }
    fn recover_vector(
        &self,
        pp: &DynPublic,
        c: &mut ClientBox,
        st: StateBox,
        a: &Msg,
    ) -> Result<Vec<u16>> {
        let st = take_box::<P::QueryState>(st, "query state of another PIR")?;
        let a = a.decoded::<P::Answer>()?;
        self.0.recover_vector(
            pp.borrow::<P::Public>()?,
            client_mut::<P::ClientPriv>(c)?,
            st,
            &a,
        )
    }
    fn matrix_shape(&self, pp: &DynPublic) -> Result<MatrixShape> {
        self.0.matrix_shape(pp.borrow::<P::Public>()?)
    }
    fn log2_correctness_vector(&self, pp: &DynPublic) -> Result<Log2Prob> {
        self.0.log2_correctness_vector(pp.borrow::<P::Public>()?)
    }
}

//! The erased PIR (D62): [`DynPir`] implements [`IndexPir`], [`AdditivePir`] and
//! [`LinearAnswerPir`] at once; a capability that was not declared surfaces as `Unsupported`.
//!
//! `IndexPir` has generic methods, so there is no `dyn IndexPir`. [`ErasedCore`], [`ErasedAdditive`] and
//! [`ErasedLinear`] are its generic-free twins; [`erase`] builds them for a typed PIR, and the builder methods
//! `.additive()` and `.linear()` carry the trait bounds, so a capability can be set only by a type that has it.
//! The typed-versus-erased tests keep the twins in step: the bytes must be identical.
use crate::wire::{DynPublic, Msg, bind_as};
use keyword_pir_core::rand_core::CryptoRng;
use keyword_pir_core::{
    AdditivePir, Alignment, AlignmentHint, BoundLabel, BuildCtx, Caps, CellArray, CellMatrix,
    DbShape, Error, IndexPir, LinearAnswerPir, Log2Prob, MatrixShape, PirInfo, PirSetup,
    PlainSpace, Plan, QueryVector, Result, RngRef, Sizes,
};
use std::any::Any;
use std::sync::Arc;

/// `cpriv` of an erased PIR.
pub type ClientBox = Box<dyn Any + Send>;
/// `st` of an erased PIR.
pub type StateBox = Box<dyn Any + Send>;
/// `Partial` of an erased PIR (not `Wire`: it never crosses the wire, pitfall 9).
pub type PartialBox = Box<dyn Any + Send>;
/// `DB~` of an erased PIR.
pub type ServerBox = Box<dyn Any + Send + Sync>;

/// Reborrow a client secret as `&mut T`.
///
/// The single downcast helper (P2): `&mut Box<dyn Any>` coerces *as the Box itself*, so `b.downcast_mut()` on the
/// box silently returns `None`; the reborrow `&mut **b` reaches the value inside. Failure is [`Error::Mismatch`],
/// never a panic.
pub(crate) fn client_mut<T: 'static>(b: &mut ClientBox) -> Result<&mut T> {
    (**b).downcast_mut::<T>().ok_or(Error::Mismatch {
        what: "client state of another PIR",
    })
}

/// Downcast an owned state or partial.
pub(crate) fn take_box<T: 'static>(b: Box<dyn Any + Send>, what: &'static str) -> Result<T> {
    b.downcast::<T>()
        .map(|b| *b)
        .map_err(|_| Error::Mismatch { what })
}

/// Borrow the server database as `&T`.
pub(crate) fn server_ref<T: 'static>(b: &(dyn Any + Send + Sync)) -> Result<&T> {
    b.downcast_ref::<T>().ok_or(Error::Mismatch {
        what: "server database of another PIR",
    })
}

/// What an erased setup returns.
pub struct ErasedSetup {
    /// `pp`, bound.
    pub public: DynPublic,
    /// `cpriv`.
    pub client: ClientBox,
    /// `DB~`.
    pub server: ServerBox,
}

impl std::fmt::Debug for ErasedSetup {
    /// The public; the client state and the server data are not printed.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ErasedSetup")
            .field("public", &self.public)
            .finish_non_exhaustive()
    }
}

/// Generic-free twin of [`IndexPir`].
pub trait ErasedCore: Send + Sync {
    /// [`IndexPir::info`].
    fn info(&self) -> PirInfo;
    /// [`IndexPir::plain_space`].
    fn plain_space(&self) -> PlainSpace;
    /// [`IndexPir::plan`].
    ///
    /// # Errors
    /// As [`IndexPir::plan`].
    fn plan(&self, shape: &DbShape) -> Result<Plan>;
    /// [`IndexPir::plan_for`].
    ///
    /// # Errors
    /// As [`IndexPir::plan_for`], and [`Error::Mismatch`] for a public of another type.
    fn plan_for(&self, pp: &DynPublic) -> Result<Plan>;
    /// [`IndexPir::requires_equal_parts`].
    fn requires_equal_parts(&self) -> bool;
    /// [`IndexPir::setup`].
    ///
    /// # Errors
    /// As [`IndexPir::setup`].
    fn setup(
        &self,
        db: CellArray,
        ctx: &mut BuildCtx,
        rng: &mut dyn CryptoRng,
    ) -> Result<ErasedSetup>;
    /// [`IndexPir::client_init`].
    ///
    /// # Errors
    /// As [`IndexPir::client_init`], and [`Error::Mismatch`] for a public, client secret of another type.
    fn client_init(&self, pp: &DynPublic) -> Result<ClientBox>;
    /// [`IndexPir::query`].
    ///
    /// # Errors
    /// As [`IndexPir::query`], and [`Error::Mismatch`] for a public, client secret, state of another type.
    fn query(
        &self,
        pp: &DynPublic,
        c: &mut ClientBox,
        index: u64,
        rng: &mut dyn CryptoRng,
    ) -> Result<(Msg, StateBox)>;
    /// [`IndexPir::answer`].
    ///
    /// # Errors
    /// As [`IndexPir::answer`], and [`Error::Mismatch`] for a public, database of another type.
    fn answer(&self, pp: &DynPublic, db: &(dyn Any + Send + Sync), q: &Msg) -> Result<Msg>;
    /// [`IndexPir::recover`].
    ///
    /// # Errors
    /// As [`IndexPir::recover`], and [`Error::Mismatch`] for a public, client secret, state of another type.
    fn recover(&self, pp: &DynPublic, c: &mut ClientBox, st: StateBox, a: &Msg)
    -> Result<Vec<u16>>;
    /// [`IndexPir::sizes`].
    ///
    /// # Errors
    /// As [`IndexPir::sizes`], and [`Error::Mismatch`] for a public of another type.
    fn sizes(&self, pp: &DynPublic) -> Result<Sizes>;
    /// [`IndexPir::log2_correctness`].
    ///
    /// # Errors
    /// As [`IndexPir::log2_correctness`], and [`Error::Mismatch`] for a public of another type.
    fn log2_correctness(&self, pp: &DynPublic) -> Result<Log2Prob>;
    /// Decode the inner encoding of a `Public`, validate it (`plan_for` must accept it) and cache it.
    ///
    /// # Errors
    /// [`Error::Wire`] for a corrupt or truncated encoding, [`Error::Mismatch`] for one of another type.
    fn bind_public(&self, bytes: &[u8]) -> Result<DynPublic>;
}

/// Generic-free twin of the methods [`AdditivePir`] adds.
pub trait ErasedAdditive: Send + Sync {
    /// [`AdditivePir::additive_available`].
    ///
    /// # Errors
    /// As [`AdditivePir::additive_available`].
    fn available(&self) -> Result<()>;
    /// [`AdditivePir::alignment_hint`].
    fn alignment_hint(&self) -> AlignmentHint;
    /// [`AdditivePir::plan_sum`].
    ///
    /// # Errors
    /// As [`AdditivePir::plan_sum`].
    fn plan_sum(&self, shapes: &[DbShape]) -> Result<Log2Prob>;
    /// [`AdditivePir::plan_sum_alt`].
    ///
    /// # Errors
    /// As [`AdditivePir::plan_sum_alt`].
    fn plan_sum_alt(&self, shapes: &[DbShape]) -> Result<Option<(BoundLabel, Log2Prob)>>;
    /// [`AdditivePir::answer_partial`].
    ///
    /// # Errors
    /// As [`AdditivePir::answer_partial`], and [`Error::Mismatch`] for a public, partial answer, database of another
    /// type.
    fn answer_partial(
        &self,
        pp: &DynPublic,
        db: &(dyn Any + Send + Sync),
        q: &Msg,
    ) -> Result<PartialBox>;
    /// [`AdditivePir::finalize`].
    ///
    /// # Errors
    /// As [`AdditivePir::finalize`], and [`Error::Mismatch`] for a public, partial answer of another type.
    fn finalize(&self, pp: &DynPublic, partial: PartialBox) -> Result<Msg>;
    /// [`AdditivePir::aggregate`].
    ///
    /// # Errors
    /// As [`AdditivePir::aggregate`], and [`Error::Mismatch`] for a public, partial answer of another type.
    fn aggregate(&self, pps: &[&DynPublic], partials: Vec<PartialBox>) -> Result<Msg>;
    /// [`AdditivePir::recover_sum`].
    ///
    /// # Errors
    /// As [`AdditivePir::recover_sum`], and [`Error::Mismatch`] for a public, client secret, state of another type.
    fn recover_sum(
        &self,
        pps: &[&DynPublic],
        cprivs: &mut [&mut ClientBox],
        states: Vec<StateBox>,
        answer: &Msg,
        slot: u32,
    ) -> Result<Vec<u16>>;
    /// [`AdditivePir::alignment`].
    ///
    /// # Errors
    /// As [`AdditivePir::alignment`], and [`Error::Mismatch`] for a public of another type.
    fn alignment(&self, pp: &DynPublic) -> Result<Alignment>;
    /// [`AdditivePir::merge_slot`].
    ///
    /// # Errors
    /// As [`AdditivePir::merge_slot`], and [`Error::Mismatch`] for a public of another type.
    fn merge_slot(&self, pp: &DynPublic, index: u64) -> Result<u32>;
    /// [`AdditivePir::log2_correctness_sum`].
    ///
    /// # Errors
    /// As [`AdditivePir::log2_correctness_sum`], and [`Error::Mismatch`] for a public of another type.
    fn log2_correctness_sum(&self, pps: &[&DynPublic]) -> Result<Log2Prob>;
    /// [`AdditivePir::log2_correctness_sum_alt`].
    ///
    /// # Errors
    /// As [`AdditivePir::log2_correctness_sum_alt`], and [`Error::Mismatch`] for a public of another type.
    fn log2_correctness_sum_alt(
        &self,
        pps: &[&DynPublic],
    ) -> Result<Option<(BoundLabel, Log2Prob)>>;
}

/// Generic-free twin of the methods [`LinearAnswerPir`] adds.
pub trait ErasedLinear: Send + Sync {
    /// [`LinearAnswerPir::linear_available`].
    ///
    /// # Errors
    /// As [`LinearAnswerPir::linear_available`].
    fn available(&self) -> Result<()>;
    /// [`LinearAnswerPir::plan_matrix`].
    ///
    /// # Errors
    /// As [`LinearAnswerPir::plan_matrix`].
    fn plan_matrix(&self, shape: &MatrixShape) -> Result<Plan>;
    /// [`LinearAnswerPir::setup_matrix`].
    ///
    /// # Errors
    /// As [`LinearAnswerPir::setup_matrix`].
    fn setup_matrix(
        &self,
        db: CellMatrix,
        ctx: &mut BuildCtx,
        rng: &mut dyn CryptoRng,
    ) -> Result<ErasedSetup>;
    /// [`LinearAnswerPir::query_vector`].
    ///
    /// # Errors
    /// As [`LinearAnswerPir::query_vector`], and [`Error::Mismatch`] for a public, client secret, state of another
    /// type.
    fn query_vector(
        &self,
        pp: &DynPublic,
        c: &mut ClientBox,
        x: &QueryVector,
        rng: &mut dyn CryptoRng,
    ) -> Result<(Msg, StateBox)>;
    /// [`LinearAnswerPir::recover_vector`].
    ///
    /// # Errors
    /// As [`LinearAnswerPir::recover_vector`], and [`Error::Mismatch`] for a public, client secret, state of another
    /// type.
    fn recover_vector(
        &self,
        pp: &DynPublic,
        c: &mut ClientBox,
        st: StateBox,
        a: &Msg,
    ) -> Result<Vec<u16>>;
    /// [`LinearAnswerPir::matrix_shape`].
    ///
    /// # Errors
    /// As [`LinearAnswerPir::matrix_shape`], and [`Error::Mismatch`] for a public of another type.
    fn matrix_shape(&self, pp: &DynPublic) -> Result<MatrixShape>;
    /// [`LinearAnswerPir::log2_correctness_vector`].
    ///
    /// # Errors
    /// As [`LinearAnswerPir::log2_correctness_vector`], and [`Error::Mismatch`] for a public of another type.
    fn log2_correctness_vector(&self, pp: &DynPublic) -> Result<Log2Prob>;
}

fn erase_setup<P: IndexPir>(s: PirSetup<P>) -> ErasedSetup {
    ErasedSetup {
        public: DynPublic::bound(s.public),
        client: Box::new(s.client),
        server: Box::new(s.server),
    }
}

struct CoreImpl<P>(Arc<P>);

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

struct AddImpl<P>(Arc<P>);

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

struct LinImpl<P>(Arc<P>);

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

/// A runtime-composed PIR. Implements all three PIR traits with `Public = DynPublic`, `Query = Answer = Msg`,
/// and boxed secrets and states; build one with [`erase`].
pub struct DynPir {
    core: Box<dyn ErasedCore>,
    add: Option<Box<dyn ErasedAdditive>>,
    lin: Option<Box<dyn ErasedLinear>>,
}

/// Builder returned by [`erase`].
pub struct Builder<P> {
    p: Arc<P>,
    core: Box<dyn ErasedCore>,
    add: Option<Box<dyn ErasedAdditive>>,
    lin: Option<Box<dyn ErasedLinear>>,
}

impl<P> std::fmt::Debug for Builder<P> {
    /// Which optional capabilities are declared so far.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Builder")
            .field("additive", &self.add.is_some())
            .field("linear", &self.lin.is_some())
            .finish_non_exhaustive()
    }
}

/// Erase a typed PIR. Declare its extra capabilities with `.additive()` and `.linear()`, then `.finish()`.
///
/// There is no blanket capability detection (no specialization): each method has a `where` clause that proves the
/// trait, so a flag can be set only by a type that has it.
#[must_use]
pub fn erase<P: IndexPir + Send + Sync + 'static>(p: P) -> Builder<P> {
    let p = Arc::new(p);
    Builder {
        core: Box::new(CoreImpl(Arc::clone(&p))),
        p,
        add: None,
        lin: None,
    }
}

impl<P: AdditivePir + Send + Sync + 'static> Builder<P> {
    /// Declare [`AdditivePir`]; callable only when `P: AdditivePir`.
    #[must_use]
    pub fn additive(mut self) -> Self {
        self.add = Some(Box::new(AddImpl(Arc::clone(&self.p))));
        self
    }
}

impl<P: LinearAnswerPir + Send + Sync + 'static> Builder<P> {
    /// Declare [`LinearAnswerPir`]; callable only when `P: LinearAnswerPir`.
    #[must_use]
    pub fn linear(mut self) -> Self {
        self.lin = Some(Box::new(LinImpl(Arc::clone(&self.p))));
        self
    }
}

impl<P> Builder<P> {
    /// Finish the erased PIR.
    #[must_use]
    pub fn finish(self) -> DynPir {
        DynPir {
            core: self.core,
            add: self.add,
            lin: self.lin,
        }
    }
}

impl DynPir {
    /// True if the additive capability was declared.
    pub fn has_additive(&self) -> bool {
        self.add.is_some()
    }

    /// True if the linear-answer capability was declared.
    pub fn has_linear(&self) -> bool {
        self.lin.is_some()
    }

    /// Decode the inner encoding of a `Public` (what `Public::to_bytes` of the wrapped PIR produces), validate it
    /// and cache it once. Nothing panics.
    ///
    /// # Errors
    /// [`Error::Wire`] for a corrupt or truncated encoding, [`Error::Mismatch`] for one of another type.
    pub fn bind_public(&self, bytes: &[u8]) -> Result<DynPublic> {
        self.core.bind_public(bytes)
    }

    /// Bind a public that arrived as raw bytes from a transport: its declared `payload_len` must equal the bound
    /// value's. A bound public must be of this PIR and is returned as is (shared).
    ///
    /// # Errors
    /// [`Error::Wire`] when the declared `payload_len` differs from the bound value's, [`Error::Mismatch`] for a
    /// bound public of another type.
    pub fn bind(&self, pp: &DynPublic) -> Result<DynPublic> {
        pp.bind_with(
            |bytes| self.bind_public(bytes),
            |bound| self.core.plan_for(bound).map(drop),
        )
    }

    fn add(&self) -> Result<&dyn ErasedAdditive> {
        self.add.as_deref().ok_or(Error::unsupported("additive"))
    }

    fn lin(&self) -> Result<&dyn ErasedLinear> {
        self.lin
            .as_deref()
            .ok_or(Error::unsupported("linear-answer"))
    }
}

impl std::fmt::Debug for DynPir {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "DynPir({}, additive: {}, linear: {})",
            self.core.info().id,
            self.has_additive(),
            self.has_linear()
        )
    }
}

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

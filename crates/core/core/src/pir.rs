//! The index PIR trait family: [`IndexPir`], [`AdditivePir`], [`LinearAnswerPir`].
//!
//! Every associated type is `'static + Send` (`+ Sync` where it is shared): without `'static`, boxing into
//! `dyn Any` in the erased layer fails with E0310.
use crate::bounds::BoundLabel;
use crate::cells::{CellArray, CellMatrix, DbShape, MatrixShape, PlainSpace, QueryVector};
use crate::ctx::BuildCtx;
use crate::error::{Error, Result};
use crate::plan::{AlignmentHint, PirInfo, Plan};
use crate::prob::Log2Prob;
use crate::wire::Wire;
use rand_core::CryptoRng;

/// What [`IndexPir::setup`] returns: `(pp, cpriv, DB~)`.
pub struct PirSetup<P: IndexPir + ?Sized> {
    /// `pp`: parameters, seed, hint, shape. Self-describing.
    pub public: P::Public,
    /// `cpriv`.
    pub client: P::ClientPriv,
    /// `DB~`.
    pub server: P::ServerDb,
}

/// Prints nothing but the type name: `cpriv` is the client's secret material and `pp`/`DB~` have no `Debug` bound.
impl<P: IndexPir + ?Sized> std::fmt::Debug for PirSetup<P> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PirSetup").finish_non_exhaustive()
    }
}

/// A PIR over an array of cells (paper Def. 1).
///
/// Laws I1-I9 are enforced by `index_pir_conformance!` in the testkit.
#[diagnostic::on_unimplemented(
    message = "`{Self}` is not an index PIR",
    note = "implement `IndexPir` (setup, query, answer, recover, plan); `AdditivePir` and `LinearAnswerPir` are capability traits on top of it"
)]
pub trait IndexPir {
    /// `pp`: parameters, seed, hint, shape. Self-describing (decode is context-free).
    type Public: Wire + Send + Sync + 'static;
    /// `cpriv`: LWE lazily expanded `A`; for a future RLWE PIR (deferred) its secret key.
    type ClientPriv: Send + 'static;
    /// `DB~`.
    type ServerDb: Send + Sync + 'static;
    /// `qu`.
    type Query: Wire + Send + Sync + 'static;
    /// `st`: single use, moved into [`IndexPir::recover`].
    type QueryState: Send + 'static;
    /// `ans`.
    type Answer: Wire + Send + Sync + 'static;

    /// Catalogue metadata.
    fn info(&self) -> PirInfo;
    /// The `kappa` this PIR declares.
    fn plain_space(&self) -> PlainSpace;
    /// Analytic plan before setup; allocates nothing.
    fn plan(&self, shape: &DbShape) -> Result<Plan>;
    /// The same plan for a built instance (law I4: `plan(shape_of(db)) == plan_for(pp)`).
    fn plan_for(&self, pp: &Self::Public) -> Result<Plan>;
    /// True if the `d` partitions of a Sigma_part / Sigma_hom must have equal row counts (RLWE schemes); the
    /// construction then pads with zero cells and counts the padding in costs (D28).
    fn requires_equal_parts(&self) -> bool {
        false
    }

    /// `Pi.Setup((1^N), (DB)) -> (pp, cpriv, DB~)`; the interactive protocol of Def. 1 is simulated by one call.
    /// Public and server-side material is a function of `(self, db, ctx.seed())` (S1); client secrets use `rng` (S2).
    fn setup<R: CryptoRng + ?Sized>(
        &self,
        db: CellArray,
        ctx: &mut BuildCtx,
        rng: &mut R,
    ) -> Result<PirSetup<Self>>;

    /// Rebuild `cpriv` from a deserialized `pp` (LWE: an empty `A` cache). `Unsupported` when `cpriv` needs the
    /// interactive setup.
    fn client_init(&self, _pp: &Self::Public) -> Result<Self::ClientPriv> {
        Err(Error::unsupported("client_init"))
    }

    /// `Pi.Query`. `index` is a `u64` so counts above 2^32 do not break signatures.
    ///
    /// **Query randomness.** `rng` supplies the client's secret and errors: it must be a cryptographic generator
    /// seeded from the operating system, fresh for every client. A generator that the server can recompute (a
    /// constant seed, the recipe's seed) lets it read the queried index off the query. [`Seed`](crate::Seed) is for
    /// the reproducible public setup only (`SECURITY.md`).
    fn query<R: CryptoRng + ?Sized>(
        &self,
        pp: &Self::Public,
        cpriv: &mut Self::ClientPriv,
        index: u64,
        rng: &mut R,
    ) -> Result<(Self::Query, Self::QueryState)>;

    /// `Pi.Answer` (keeps `pp`, the paper's implicit input).
    fn answer(
        &self,
        pp: &Self::Public,
        db: &Self::ServerDb,
        query: &Self::Query,
    ) -> Result<Self::Answer>;

    /// `Pi.Recover`: one cell (`w` elements). Consumes the state; may mutate `cpriv` (hint refresh).
    fn recover(
        &self,
        pp: &Self::Public,
        cpriv: &mut Self::ClientPriv,
        state: Self::QueryState,
        answer: &Self::Answer,
    ) -> Result<Vec<u16>>;

    /// Payload sizes of a built instance.
    fn sizes(&self, pp: &Self::Public) -> Result<crate::plan::Sizes> {
        Ok(self.plan_for(pp)?.sizes)
    }

    /// `delta_Pi` (paper form).
    fn log2_correctness(&self, pp: &Self::Public) -> Result<Log2Prob> {
        Ok(self.plan_for(pp)?.bounds.paper.delta)
    }
}

/// Where the cells of one merge sit inside an answer (D15, D16, D58).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Alignment {
    /// One cell per answer (Frodo), or a PIR that aligns by itself (a future RLWE PIR with a private rotation; deferred).
    Any,
    /// Merge only if every probe is in one slot: a SimplePIR lane (a future RLWE PIR: a coefficient range).
    SameSlot,
}

/// A PIR whose answers add (paper Defs. 5 and 6): Sigma_hom's `Agg` and `Recover*`.
///
/// The slot count is `plan_for(pp)?.arrangement.lanes`; Sigma_hom rejects only `SameSlot` with `lanes > 1`.
/// Laws A1-A7 are enforced by `additive_conformance!`.
///
/// Length contract of [`AdditivePir::aggregate`] and [`AdditivePir::recover_sum`]: the parallel slices (`pps`,
/// and `partials`, or `cprivs` and `states`) all have the same length `d`, otherwise [`Error::Mismatch`]; a
/// `slot` at or beyond the slot count is [`Error::IndexOutOfRange`].
#[diagnostic::on_unimplemented(
    message = "`{Self}` is not an additive PIR",
    note = "Sigma_hom needs Agg and Recover*: use an additive PIR such as `FrodoPir` (RLWE schemes are deferred), or switch to `PartiteReduction`"
)]
pub trait AdditivePir: IndexPir {
    /// The answer before the final modulus switch / compression. Frodo: same type as `Answer`.
    type Partial: Send + 'static;

    /// Called by constructions in `new()`/`setup()`. An erased PIR without the capability returns
    /// `Err(Unsupported)`. Named apart from `linear_available`: a type implementing both traits would otherwise hit
    /// E0034.
    fn additive_available(&self) -> Result<()> {
        Ok(())
    }

    /// pp-free; used in `HomomorphicReduction::new`, where no `pp` exists yet. The default is the conservative
    /// answer.
    fn alignment_hint(&self) -> AlignmentHint {
        AlignmentHint::MayPack
    }

    /// `delta_hom` before setup, from the shapes of the `d` partitions. Default: `delta_Pi` of the stacked database
    /// (exact for Frodo, conservative otherwise).
    fn plan_sum(&self, shapes: &[DbShape]) -> Result<Log2Prob> {
        let first = shapes
            .first()
            .ok_or_else(|| Error::invalid("plan_sum needs at least one shape"))?;
        let mut cells = 0u64;
        for s in shapes {
            if s.width != first.width || s.space != first.space {
                return Err(Error::Mismatch {
                    what: "partition shapes differ in width or space",
                });
            }
            cells = cells.saturating_add(s.cells);
        }
        Ok(self
            .plan(&DbShape {
                cells,
                width: first.width,
                space: first.space,
            })?
            .bounds
            .paper
            .delta)
    }

    /// The labelled sub-Gaussian form next to [`AdditivePir::plan_sum`], before setup, from the same shapes; the
    /// planned twin of [`AdditivePir::log2_correctness_sum_alt`]. `None` when the PIR has no second form.
    fn plan_sum_alt(&self, _shapes: &[DbShape]) -> Result<Option<(BoundLabel, Log2Prob)>> {
        Ok(None)
    }

    /// `Pi.Answer` without the final modulus switch.
    fn answer_partial(
        &self,
        pp: &Self::Public,
        db: &Self::ServerDb,
        q: &Self::Query,
    ) -> Result<Self::Partial>;

    /// The final modulus switch / compression of one partial.
    fn finalize(&self, pp: &Self::Public, partial: Self::Partial) -> Result<Self::Answer>;

    /// `Agg`: sums the partials, THEN finalizes once (the sum-before-switch rule; the signature accepts only
    /// `Partial`s, never finished `Answer`s). `|result| <= |one Answer|`. `pps.len() == partials.len()`, else
    /// [`Error::Mismatch`].
    fn aggregate(
        &self,
        pps: &[&Self::Public],
        partials: Vec<Self::Partial>,
    ) -> Result<Self::Answer>;

    /// `Recover*`: the cell `Merge(c_0 .. c_{d-1}) = sum_j c_j` (`w` elements). `slot` is the common merge slot
    /// (0 for `Any`); `slot` below the slot count, else [`Error::IndexOutOfRange`]. `pps`, `cprivs` and `states`
    /// have equal length `d`, else [`Error::Mismatch`]. Reference slices, not slices of owned values: the erased
    /// layer cannot build a contiguous `&mut [ClientPriv]` (E0308).
    fn recover_sum(
        &self,
        pps: &[&Self::Public],
        cprivs: &mut [&mut Self::ClientPriv],
        states: Vec<Self::QueryState>,
        answer: &Self::Answer,
        slot: u32,
    ) -> Result<Vec<u16>>;

    /// Used in setup, where `pp` exists.
    fn alignment(&self, pp: &Self::Public) -> Result<Alignment>;

    /// The merge slot of cell `index`. Default: 0 for `Any`; for `SameSlot` the lane of the cell,
    /// `plan_for(pp)?.arrangement.locate(index)?.1`.
    fn merge_slot(&self, pp: &Self::Public, index: u64) -> Result<u32> {
        match self.alignment(pp)? {
            Alignment::Any => Ok(0),
            Alignment::SameSlot => Ok(self.plan_for(pp)?.arrangement.locate(index)?.1),
        }
    }

    /// `delta_hom` of Def. 6 (paper form): failure of the SUMMED noise on the slot's `w` columns.
    fn log2_correctness_sum(&self, pps: &[&Self::Public]) -> Result<Log2Prob>;

    /// The labelled sub-Gaussian form next to it (D21); `None` when the PIR has no second form.
    fn log2_correctness_sum_alt(
        &self,
        _pps: &[&Self::Public],
    ) -> Result<Option<(BoundLabel, Log2Prob)>> {
        Ok(None)
    }
}

/// A PIR that answers `y = x . DB` for a vector `x` (paper Def. 7): Sigma_lane.
///
/// One engine: `IndexPir::setup(db)` arranges by the PIR's own shape policy and runs the code of `setup_matrix`;
/// the adapter-given shape bypasses the policy. Laws N1-N5 are enforced by `linear_answer_conformance!`.
#[diagnostic::on_unimplemented(
    message = "`{Self}` is not a linear-answer PIR",
    note = "Sigma_lane needs y = x . DB over all omega columns (Def. 7): use an LWE PIR (FrodoPir, SimplePir) or an erased `DynPir` built with `.linear()`"
)]
pub trait LinearAnswerPir: IndexPir {
    /// Called by constructions in `new()`/`setup()`. Named apart from `additive_available` (E0034).
    fn linear_available(&self) -> Result<()> {
        Ok(())
    }

    /// Analytic plan for an adapter-given matrix shape.
    fn plan_matrix(&self, shape: &MatrixShape) -> Result<Plan>;

    /// Setup on the adapter's matrix: `DB~ = DB`, no shape policy. `(rho, L, w)` come from `db`.
    fn setup_matrix<R: CryptoRng + ?Sized>(
        &self,
        db: CellMatrix,
        ctx: &mut BuildCtx,
        rng: &mut R,
    ) -> Result<PirSetup<Self>>;

    /// Query for the vector `x` (validated against `rho` and `p`). `rng` must be fresh and secret, as for
    /// [`IndexPir::query`] (**Query randomness**).
    fn query_vector<R: CryptoRng + ?Sized>(
        &self,
        pp: &Self::Public,
        cpriv: &mut Self::ClientPriv,
        x: &QueryVector,
        rng: &mut R,
    ) -> Result<(Self::Query, Self::QueryState)>;

    /// `y = x . DB`, ALL `omega` elements (Def. 7), not one lane.
    fn recover_vector(
        &self,
        pp: &Self::Public,
        cpriv: &mut Self::ClientPriv,
        state: Self::QueryState,
        answer: &Self::Answer,
    ) -> Result<Vec<u16>>;

    /// The matrix shape of a built instance (law N5: equals `plan_for(pp)?.arrangement`).
    fn matrix_shape(&self, pp: &Self::Public) -> Result<MatrixShape>;

    /// `delta_lin`.
    fn log2_correctness_vector(&self, pp: &Self::Public) -> Result<Log2Prob> {
        Ok(self.plan_for(pp)?.bounds.paper.delta_lin)
    }
}

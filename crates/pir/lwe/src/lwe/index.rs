//! The `IndexPir` impl of `LwePir`.

use super::*;
use crate::engine::{self};
use crate::scheme::{ErrorDist, LweScheme};
use keyword_pir_core::rand_core::CryptoRng;
use keyword_pir_core::{
    AdditivePir, AlignmentHint, BuildCtx, Caps, CellArray, DbShape, IndexPir, Limits, MatrixShape,
    PirInfo, PirSetup, PlainSpace, Plan, Profile, Result, SecurityClaim,
};
use zeroize::Zeroizing;

impl<S: LweScheme> IndexPir for LwePir<S> {
    type Public = LwePublic;
    type ClientPriv = LweClient;
    type ServerDb = LweDb;
    type Query = LweQuery;
    type QueryState = LweState;
    type Answer = LweAnswer;

    fn info(&self) -> PirInfo {
        let mut caps = Caps::ADDITIVE.union(Caps::LINEAR_ANSWER);
        if AdditivePir::alignment_hint(self) == AlignmentHint::MayPack {
            caps = caps.union(Caps::SAME_SLOT_MERGE);
        }
        let citation = match S::ERROR {
            ErrorDist::Ternary => "FrodoPIR: Davidson, Pestana, Celi (PoPETs 2023)",
            ErrorDist::Gaussian { .. } => {
                "SimplePIR: Henzinger, Hong, Corrigan-Gibbs, Meiklejohn, Vaikuntanathan (USENIX Security 2023)"
            }
        };
        PirInfo {
            id: S::NAME,
            citation,
            caps,
            servers: 1,
            profile: match self.cfg.kernel {
                KernelProfile::Reference => Profile::Reference,
                KernelProfile::Fast => Profile::Fast,
            },
            // LanePIR's docs/parameters.md records the estimate for the default parameters only.
            // Only the shipped flavors have an estimate; a scheme of another type (whatever its
            // `NAME`) has none (F-LWEA-09).
            security: (is_builtin::<S>()
                && self.cfg.lwe_dim == S::DEFAULT_LWE_DIM
                && self.cfg.centering == S::DEFAULT_CENTERING)
                .then_some(SecurityClaim {
                    bits: 128.0,
                    assumption: "LWE (classical core-SVP, LanePIR docs/parameters.md)",
                }),
        }
    }

    fn plain_space(&self) -> PlainSpace {
        self.cfg.space
    }

    fn plan(&self, shape: &DbShape) -> Result<Plan> {
        self.check_space(shape.space)?;
        let (rows, lanes) = self.cfg.shape.resolve(shape.cells, shape.width)?;
        Self::plan_shape(
            self.cfg.lwe_dim,
            self.cfg.centering,
            MatrixShape {
                rows,
                lanes,
                width: shape.width,
                space: shape.space,
            },
        )
    }

    fn plan_for(&self, pp: &LwePublic) -> Result<Plan> {
        self.engine_params(pp)?;
        Self::plan_shape(pp.lwe_dim, pp.centering, self.shape_of(pp))
    }

    fn setup<R: CryptoRng + ?Sized>(
        &self,
        db: CellArray,
        ctx: &mut BuildCtx,
        _rng: &mut R,
    ) -> Result<PirSetup<Self>> {
        self.check_space(db.space())?;
        let (rows, lanes) = self.cfg.shape.resolve(db.len(), db.width())?;
        // Limits first: `into_matrix` pads the tail, so check the arranged size before it runs.
        self.check_buffers(ctx.limits(), rows, lanes, db.width())?;
        let matrix = pad_rows(db.into_matrix(lanes)?, rows)?;
        self.build(matrix, ctx)
    }

    /// A client under [`Limits::DEFAULT`] (2^31 words, D82 (4)); see
    /// [`LwePir::client_init_with_limits`] to choose the ceiling.
    fn client_init(&self, pp: &LwePublic) -> Result<LweClient> {
        self.client_init_with_limits(pp, Limits::DEFAULT)
    }

    fn query<R: CryptoRng + ?Sized>(
        &self,
        pp: &LwePublic,
        cpriv: &mut LweClient,
        index: u64,
        rng: &mut R,
    ) -> Result<(LweQuery, LweState)> {
        let params = self.engine_params(pp)?;
        let (row, lane) = self.shape_of(pp).locate(index)?;
        let a = self.ensure_a(pp, cpriv)?;
        let (q, st) = engine::query::<S, R>(&params, a, engine::QueryVector::Unit(row), rng)?;
        let seed = *pp.matrix_seed.as_bytes();
        Ok((LweQuery(q), LweState { st, lane, seed }))
    }

    fn answer(&self, pp: &LwePublic, db: &LweDb, query: &LweQuery) -> Result<LweAnswer> {
        self.check_db(pp, db)?;
        let ans = match self.cfg.kernel {
            KernelProfile::Reference => engine::answer(&db.0, &query.0)?,
            #[cfg(feature = "fast-kernel")]
            KernelProfile::Fast => {
                engine::answer_fast(&db.0, &query.0, crate::kernel::fast::default_threads())?
            }
            #[cfg(not(feature = "fast-kernel"))]
            KernelProfile::Fast => return Err(Error::unsupported("fast-kernel")),
        };
        Ok(LweAnswer(ans))
    }

    fn recover(
        &self,
        pp: &LwePublic,
        _cpriv: &mut LweClient,
        state: LweState,
        answer: &LweAnswer,
    ) -> Result<Vec<u16>> {
        let params = self.engine_params(pp)?;
        check_instance(pp, &state.seed)?;
        let y = Zeroizing::new(engine::recover::<S>(
            &params, &pp.hint, &state.st, &answer.0,
        )?);
        Self::lane_cells(pp, state.lane, &y)
    }
}

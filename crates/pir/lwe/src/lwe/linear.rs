//! The `LinearAnswerPir` impl of `LwePir`.

use super::*;
use crate::engine::{self};
use crate::scheme::LweScheme;
use keyword_pir_core::rand_core::CryptoRng;
use keyword_pir_core::{
    BuildCtx, CellMatrix, Error, LinearAnswerPir, MatrixShape, PirSetup, Plan, QueryVector, Result,
};
use zeroize::Zeroizing;

impl<S: LweScheme> LinearAnswerPir for LwePir<S> {
    fn plan_matrix(&self, shape: &MatrixShape) -> Result<Plan> {
        self.check_space(shape.space)?;
        Self::plan_shape(self.cfg.lwe_dim, self.cfg.centering, *shape)
    }

    fn setup_matrix<R: CryptoRng + ?Sized>(
        &self,
        db: CellMatrix,
        ctx: &mut BuildCtx,
        _rng: &mut R,
    ) -> Result<PirSetup<Self>> {
        self.build(db, ctx)
    }

    fn query_vector<R: CryptoRng + ?Sized>(
        &self,
        pp: &LwePublic,
        cpriv: &mut LweClient,
        x: &QueryVector,
        rng: &mut R,
    ) -> Result<(LweQuery, LweState)> {
        let params = self.engine_params(pp)?;
        x.validate(pp.rows, self.cfg.space)?;
        let a = self.ensure_a(pp, cpriv)?;
        let (q, st) = match x {
            QueryVector::Unit(r) => {
                engine::query::<S, R>(&params, a, engine::QueryVector::Unit(*r), rng)?
            }
            QueryVector::Sparse(v) => {
                let pairs: Vec<(u32, u32)> = v.iter().map(|&(r, c)| (r, u32::from(c))).collect();
                engine::query::<S, R>(&params, a, engine::QueryVector::Sparse(&pairs), rng)?
            }
            QueryVector::Dense(v) => {
                let dense: Vec<u32> = v.iter().map(|&c| u32::from(c)).collect();
                engine::query::<S, R>(&params, a, engine::QueryVector::Dense(&dense), rng)?
            }
            _ => return Err(Error::unsupported("query vector form")),
        };
        let seed = *pp.matrix_seed.as_bytes();
        Ok((LweQuery(q), LweState { st, lane: 0, seed }))
    }

    fn recover_vector(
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
        to_u16(&y)
    }

    fn matrix_shape(&self, pp: &LwePublic) -> Result<MatrixShape> {
        self.engine_params(pp)?;
        Ok(self.shape_of(pp))
    }
}

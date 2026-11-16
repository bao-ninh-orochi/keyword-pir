//! The `AdditivePir` impl of `LwePir`.

use super::*;
use crate::bounds;
use crate::engine::{self, PublicParams, QueryState};
use crate::matrix::Hint;
use crate::scheme::LweScheme;
use keyword_pir_core::num::u64_of;
use keyword_pir_core::{
    AdditivePir, Alignment, AlignmentHint, BoundLabel, DbShape, Error, IndexPir, Log2Prob, Result,
};
use zeroize::Zeroizing;

impl<S: LweScheme> AdditivePir for LwePir<S> {
    type Partial = LweAnswer;

    fn alignment_hint(&self) -> AlignmentHint {
        match self.cfg.shape {
            ShapePolicy::OnePerRow
            | ShapePolicy::Lanes(1)
            | ShapePolicy::Fixed { lanes: 1, .. } => AlignmentHint::OneRecordPerAnswer,
            _ => AlignmentHint::MayPack,
        }
    }

    /// `delta_hom` from the shapes: the stacked rows are `Σ_j rho_j`, each `rho_j` resolved by the
    /// shape policy (the default "stacked database" is exact for `OnePerRow` only).
    fn plan_sum(&self, shapes: &[DbShape]) -> Result<Log2Prob> {
        let (part_rows, width) = self.sum_geometry(shapes)?;
        bounds::log2_merged_failure(
            S::ERROR,
            self.cfg.centering,
            &part_rows,
            width,
            self.cfg.space.kappa(),
        )
    }

    fn plan_sum_alt(&self, shapes: &[DbShape]) -> Result<Option<(BoundLabel, Log2Prob)>> {
        let (part_rows, width) = self.sum_geometry(shapes)?;
        Ok(bounds::log2_merged_failure_alt(
            S::ERROR,
            self.cfg.centering,
            &part_rows,
            width,
            self.cfg.space.kappa(),
        )?
        .map(|v| (BoundLabel::SubGaussian, v)))
    }

    fn answer_partial(&self, pp: &LwePublic, db: &LweDb, q: &LweQuery) -> Result<LweAnswer> {
        self.answer(pp, db, q)
    }

    fn finalize(&self, pp: &LwePublic, partial: LweAnswer) -> Result<LweAnswer> {
        self.engine_params(pp)?;
        let omega = u64::from(pp.omega()?);
        let got = u64_of(partial.0.as_slice().len());
        if got != omega {
            return Err(Error::ShapeMismatch {
                what: "partial answer",
                expected: omega,
                got,
            });
        }
        Ok(partial)
    }

    fn aggregate(&self, pps: &[&LwePublic], partials: Vec<LweAnswer>) -> Result<LweAnswer> {
        let first = self.check_group(pps)?;
        if partials.len() != pps.len() {
            return Err(Error::ShapeMismatch {
                what: "partials",
                expected: u64_of(pps.len()),
                got: u64_of(partials.len()),
            });
        }
        let omega = u64::from(first.omega()?);
        let mut it = partials.into_iter();
        let mut sum = it.next().ok_or(Error::invariant("non-empty partials"))?;
        let got = u64_of(sum.0.as_slice().len());
        if got != omega {
            return Err(Error::ShapeMismatch {
                what: "partial answer",
                expected: omega,
                got,
            });
        }
        for p in it {
            sum.0.add_assign(&p.0)?;
        }
        Ok(sum)
    }

    fn recover_sum(
        &self,
        pps: &[&LwePublic],
        cprivs: &mut [&mut LweClient],
        states: Vec<LweState>,
        answer: &LweAnswer,
        slot: u32,
    ) -> Result<Vec<u16>> {
        let first = self.check_group(pps)?;
        if cprivs.len() != pps.len() || states.len() != pps.len() {
            return Err(Error::Mismatch {
                what: "instances, client states and query states differ in count",
            });
        }
        if slot >= first.lanes {
            return Err(Error::IndexOutOfRange {
                what: "merge slot",
                index: u64::from(slot),
                bound: u64::from(first.lanes),
            });
        }
        if states.iter().any(|s| s.lane != slot) {
            return Err(Error::Misaligned {
                slots: states.iter().map(|s| s.lane).collect(),
            });
        }
        // State `j` must belong to instance `j`: a permuted or foreign state would decode noise.
        for (pp, st) in pps.iter().zip(&states) {
            check_instance(pp, &st.seed)?;
        }
        let params = pps
            .iter()
            .map(|pp| self.engine_params(pp))
            .collect::<Result<Vec<_>>>()?;
        let params_ref: Vec<&PublicParams<S>> = params.iter().collect();
        let hints: Vec<&Hint> = pps.iter().map(|pp| &pp.hint).collect();
        let sts: Vec<&QueryState> = states.iter().map(|s| &s.st).collect();
        let y = Zeroizing::new(engine::recover_sum::<S>(
            &params_ref,
            &hints,
            &sts,
            &answer.0,
        )?);
        Self::lane_cells(first, slot, &y)
    }

    fn alignment(&self, pp: &LwePublic) -> Result<Alignment> {
        self.engine_params(pp)?;
        Ok(if pp.lanes > 1 {
            Alignment::SameSlot
        } else {
            Alignment::Any
        })
    }

    fn log2_correctness_sum(&self, pps: &[&LwePublic]) -> Result<Log2Prob> {
        let first = self.check_group(pps)?;
        let part_rows: Vec<u32> = pps.iter().map(|pp| pp.rows).collect();
        bounds::log2_merged_failure(
            S::ERROR,
            first.centering,
            &part_rows,
            first.width,
            u32::from(first.kappa),
        )
    }

    fn log2_correctness_sum_alt(
        &self,
        pps: &[&LwePublic],
    ) -> Result<Option<(BoundLabel, Log2Prob)>> {
        let first = self.check_group(pps)?;
        let part_rows: Vec<u32> = pps.iter().map(|pp| pp.rows).collect();
        Ok(bounds::log2_merged_failure_alt(
            S::ERROR,
            first.centering,
            &part_rows,
            first.width,
            u32::from(first.kappa),
        )?
        .map(|v| (BoundLabel::SubGaussian, v)))
    }
}

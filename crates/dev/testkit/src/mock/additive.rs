//! The `AdditivePir` impl of the mock.

use super::*;
use keyword_pir_core::num::u64_of;

impl AdditivePir for MockPir {
    type Partial = MockPartial;

    fn additive_available(&self) -> Result<()> {
        if self.keyed || self.has(Flaw::LyingAvailable) {
            return Err(Error::unsupported("additive"));
        }
        Ok(())
    }

    fn alignment_hint(&self) -> AlignmentHint {
        if self.lanes > 1 && !self.has(Flaw::LyingHint) {
            AlignmentHint::MayPack
        } else {
            AlignmentHint::OneRecordPerAnswer
        }
    }

    fn plan_sum(&self, shapes: &[DbShape]) -> Result<Log2Prob> {
        let first = shapes
            .first()
            .ok_or_else(|| Error::invalid("plan_sum needs at least one shape"))?;
        let mut rows = Vec::new();
        for s in shapes {
            if s.width != first.width || s.space != first.space {
                return Err(Error::Mismatch {
                    what: "partition shapes differ in width or space",
                });
            }
            rows.push(self.rows_of_shape(s.cells)?);
        }
        Ok(Self::log2(self.p_sum(&rows)))
    }

    fn answer_partial(&self, pp: &MockPublic, db: &MockDb, q: &MockQuery) -> Result<MockPartial> {
        self.product(pp, db, q)
    }

    fn finalize(&self, _pp: &MockPublic, partial: MockPartial) -> Result<MockAnswer> {
        let mut data = self.reduce(&partial.0);
        if self.has(Flaw::FinalizeMismatch) {
            if let Some(v) = data.first_mut() {
                *v = v.wrapping_add(1) & u32::from(self.space.mask());
            }
        }
        Ok(MockAnswer(data))
    }

    fn aggregate(&self, pps: &[&MockPublic], partials: Vec<MockPartial>) -> Result<MockAnswer> {
        if pps.len() != partials.len() || partials.is_empty() {
            return Err(Error::invalid("aggregate needs one pp per partial"));
        }
        let len = partials[0].0.len();
        let mut sum = vec![0u32; len];
        for (i, p) in partials.iter().enumerate() {
            if p.0.len() != len {
                return Err(Error::ShapeMismatch {
                    what: "partial",
                    expected: u64_of(len),
                    got: u64_of(p.0.len()),
                });
            }
            let weight = if self.has(Flaw::OrderDependentAgg) {
                u32::try_from(i + 1).unwrap_or(1)
            } else {
                1
            };
            for (s, x) in sum.iter_mut().zip(&p.0) {
                *s = s.wrapping_add(x.wrapping_mul(weight));
            }
        }
        let mut data = self.reduce(&sum);
        if self.has(Flaw::AggregateLenLiar) {
            data.push(0);
        }
        if self.has(Flaw::AggD1) && partials.len() == 1 {
            if let Some(v) = data.first_mut() {
                *v = v.wrapping_add(1) & u32::from(self.space.mask());
            }
        }
        Ok(MockAnswer(data))
    }

    fn recover_sum(
        &self,
        pps: &[&MockPublic],
        cprivs: &mut [&mut MockClient],
        states: Vec<MockState>,
        answer: &MockAnswer,
        slot: u32,
    ) -> Result<Vec<u16>> {
        if pps.is_empty() || pps.len() != states.len() || pps.len() != cprivs.len() {
            return Err(Error::invalid(
                "recover_sum needs one pp, client and state per instance",
            ));
        }
        let s = self.arrangement(pps[0])?;
        let slots: Vec<u32> = states.iter().map(|st| st.lane).collect();
        if !self.has(Flaw::LyingAlignment) && slots.iter().any(|&l| l != slot) {
            return Err(Error::Misaligned { slots });
        }
        if slot >= s.lanes {
            return Err(Error::IndexOutOfRange {
                what: "merge slot",
                index: u64::from(slot),
                bound: u64::from(s.lanes),
            });
        }
        if answer.0.len() as u64 != s.omega() {
            return Err(Error::ShapeMismatch {
                what: "mock answer",
                expected: s.omega(),
                got: u64_of(answer.0.len()),
            });
        }
        let w = s.width as usize;
        let lo = slot as usize * w;
        let mut out: Vec<u16> = answer.0[lo..lo + w]
            .iter()
            .enumerate()
            .map(|(i, &v)| {
                let v = pps.iter().zip(&states).fold(v, |v, (pp, st)| {
                    v.wrapping_sub(self.pad(pp.salt, &st.nonce, lo + i))
                });
                u16::try_from(v & u32::from(self.space.mask())).unwrap_or(0)
            })
            .collect();
        let mut key: Vec<u8> = Vec::new();
        for (pp, st) in pps.iter().zip(&states) {
            key.extend_from_slice(&pp.salt.to_le_bytes());
            key.extend_from_slice(&st.nonce);
            key.extend_from_slice(&st.index.to_le_bytes());
        }
        let rows: Vec<u32> = pps.iter().map(|p| p.rows).collect();
        if states.iter().any(|st| st.broken) || Self::hit(self.p_sum(&rows), 1, &[&key]) {
            self.corrupt(&mut out);
        }
        Ok(out)
    }

    fn alignment(&self, pp: &MockPublic) -> Result<Alignment> {
        let s = self.arrangement(pp)?;
        Ok(if s.lanes > 1 && !self.has(Flaw::LyingAlignment) {
            Alignment::SameSlot
        } else {
            Alignment::Any
        })
    }

    fn log2_correctness_sum(&self, pps: &[&MockPublic]) -> Result<Log2Prob> {
        if self.has(Flaw::SumBoundLow) {
            return Ok(Log2Prob::ZERO);
        }
        let rows: Vec<u32> = pps.iter().map(|p| p.rows).collect();
        Ok(Self::log2(self.p_sum(&rows)))
    }
}

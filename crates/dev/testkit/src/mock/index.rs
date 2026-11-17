//! The `IndexPir` impl of the mock.

use super::*;
use keyword_pir_core::num::u64_of;
use keyword_pir_core::rand_core::CryptoRng;
use std::sync::atomic::Ordering;

impl IndexPir for MockPir {
    type Public = MockPublic;
    type ClientPriv = MockClient;
    type ServerDb = MockDb;
    type Query = MockQuery;
    type QueryState = MockState;
    type Answer = MockAnswer;

    fn info(&self) -> PirInfo {
        let mut caps = Caps::ADDITIVE | Caps::LINEAR_ANSWER;
        if self.lanes > 1 {
            caps |= Caps::SAME_SLOT_MERGE;
        }
        if self.stateful.is_some() {
            caps |= Caps::STATEFUL_CLIENT;
        }
        if self.keyed {
            // A keyed PIR declares no additive or linear-answer capability yet (D144).
            caps = caps.difference(Caps::ADDITIVE | Caps::LINEAR_ANSWER) | Caps::CLIENT_KEYS;
        }
        if self.has(Flaw::LyingCaps) {
            caps = Caps::LINEAR_ANSWER;
        }
        PirInfo {
            id: "mock",
            citation: "none",
            caps,
            servers: 1,
            profile: Profile::Reference,
            security: None,
        }
    }

    fn plain_space(&self) -> PlainSpace {
        self.space
    }

    fn plan(&self, shape: &DbShape) -> Result<Plan> {
        if shape.space != self.space {
            return Err(Error::Mismatch {
                what: "plaintext space of the shape",
            });
        }
        if shape.cells == 0 || shape.width == 0 {
            return Err(Error::invalid("empty database shape"));
        }
        let rows = self.rows_of_shape(shape.cells)?;
        self.plan_of(
            MatrixShape {
                rows,
                lanes: self.lanes,
                width: shape.width,
                space: self.space,
            },
            self.lwe_n(),
        )
    }

    fn plan_for(&self, pp: &MockPublic) -> Result<Plan> {
        if self.has(Flaw::PanicOnEmptyPlan) && pp.rows == 0 {
            panic!("MockPir flaw: plan_for on an empty pp");
        }
        let mut plan = self.plan_of(self.arrangement(pp)?, pp.lwe_n)?;
        if self.has(Flaw::BadPlan) {
            plan.work.cells_processed += 1;
        }
        Ok(plan)
    }

    fn requires_equal_parts(&self) -> bool {
        self.equal_parts
    }

    fn setup<R: CryptoRng + ?Sized>(
        &self,
        db: CellArray,
        ctx: &mut BuildCtx,
        rng: &mut R,
    ) -> Result<PirSetup<Self>> {
        if db.is_empty() {
            return Err(Error::invalid("empty database"));
        }
        let m = if self.has(Flaw::SetupLawBroken) {
            let w = db.width() as usize;
            let (space, width) = (db.space(), db.width());
            let mut data = db.into_data();
            let cells: Vec<Vec<u16>> = data.chunks(w).rev().map(<[u16]>::to_vec).collect();
            data = cells.concat();
            CellArray::new(space, width, data)?.into_matrix(self.lanes)?
        } else {
            db.into_matrix(self.lanes)?
        };
        self.setup_matrix(m, ctx, rng)
    }

    fn client_init(&self, pp: &MockPublic) -> Result<MockClient> {
        if self.keyed {
            return Err(Error::unsupported("client_init"));
        }
        Ok(MockClient {
            key: 0,
            remaining: (pp.budget > 0).then_some(pp.budget),
            broken: self.has(Flaw::ClientNeedsSetupState),
            counter: 0,
            last_lane: 0,
        })
    }

    fn query<R: CryptoRng + ?Sized>(
        &self,
        pp: &MockPublic,
        cpriv: &mut MockClient,
        index: u64,
        rng: &mut R,
    ) -> Result<(MockQuery, MockState)> {
        let shape = self.arrangement(pp)?;
        let at = if self.has(Flaw::NoIndexCheck) {
            index % shape.cells()
        } else {
            index
        };
        let (row, lane) = shape.locate(at)?;
        let mut x = vec![0u32; shape.rows as usize];
        x[row as usize] = 1;
        let pad = usize::from(self.has(Flaw::LeakyLength) && index % 2 == 1);
        let state = MockState {
            nonce: [0; 8],
            lane,
            index,
            vector: false,
            broken: false,
        };
        self.make_query(pp, cpriv, x, pad, &state, rng)
    }

    fn answer(&self, pp: &MockPublic, db: &MockDb, query: &MockQuery) -> Result<MockAnswer> {
        let partial = self.product(pp, db, query)?;
        let mut data = self.reduce(&partial.0);
        if self.has(Flaw::NondetAnswer) {
            let c = u32::try_from(self.counter.fetch_add(1, Ordering::Relaxed) & 1).unwrap_or(0);
            if let Some(v) = data.first_mut() {
                *v = v.wrapping_add(c) & u32::from(self.space.mask());
            }
        }
        Ok(MockAnswer(data))
    }

    fn recover(
        &self,
        pp: &MockPublic,
        cpriv: &mut MockClient,
        state: MockState,
        answer: &MockAnswer,
    ) -> Result<Vec<u16>> {
        let s = self.arrangement(pp)?;
        if state.vector {
            return Err(Error::Mismatch {
                what: "a vector query state cannot recover one cell",
            });
        }
        let w = s.width as usize;
        let lane = if self.has(Flaw::RecoverUsesLastQuery) {
            cpriv.last_lane
        } else {
            state.lane
        };
        let lo = lane as usize * w;
        let raw = answer
            .0
            .get(lo..lo + w)
            .filter(|_| answer.0.len() as u64 == s.omega())
            .ok_or(Error::ShapeMismatch {
                what: "mock answer",
                expected: s.omega(),
                got: u64_of(answer.0.len()),
            })?;
        let mut out: Vec<u16> = raw
            .iter()
            .enumerate()
            .map(|(i, &v)| {
                let v = v.wrapping_sub(self.pad(pp.salt, &state.nonce, lo + i));
                u16::try_from(v & u32::from(self.space.mask())).unwrap_or(0)
            })
            .collect();
        let off_by_one = self.has(Flaw::OffByOneLast) && state.index + 1 == s.cells();
        if off_by_one
            || state.broken
            || Self::hit(
                self.p_cell(s.rows),
                0,
                &[
                    &pp.salt.to_le_bytes(),
                    &state.nonce,
                    &state.index.to_le_bytes(),
                ],
            )
        {
            self.corrupt(&mut out);
        }
        Ok(out)
    }
}

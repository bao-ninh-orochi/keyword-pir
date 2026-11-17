//! The `LinearAnswerPir` impl of the mock.

use super::*;
use keyword_pir_core::num::u64_of;
use keyword_pir_core::rand_core::CryptoRng;

impl LinearAnswerPir for MockPir {
    fn linear_available(&self) -> Result<()> {
        if self.keyed {
            return Err(Error::unsupported("linear answer on a keyed PIR"));
        }
        Ok(())
    }

    fn plan_matrix(&self, shape: &MatrixShape) -> Result<Plan> {
        if shape.space != self.space {
            return Err(Error::Mismatch {
                what: "plaintext space of the shape",
            });
        }
        self.plan_of(*shape, self.lwe_n())
    }

    fn setup_matrix<R: CryptoRng + ?Sized>(
        &self,
        db: CellMatrix,
        ctx: &mut BuildCtx,
        rng: &mut R,
    ) -> Result<PirSetup<Self>> {
        if db.space() != self.space {
            return Err(Error::Mismatch {
                what: "plaintext space of the database",
            });
        }
        let hint_words = u64::from(self.lwe_n()).saturating_mul(db.omega());
        ctx.limits().check("mock hint", hint_words)?;
        ctx.limits().check_u16(
            "mock matrix",
            u64::from(db.rows()).saturating_mul(db.omega()),
        )?;
        let salt_seed = ctx.seed().derive(SALT_LABEL);
        let mut salt = u64::from_le_bytes(salt_seed.as_bytes()[..8].try_into().unwrap_or([0; 8]));
        if self.has(Flaw::ImpureSetup) {
            salt = rng.next_u64();
        }
        let hint = if self.lwe_n() > 0 {
            ctx.phase("hint", || {
                vec![0u32; usize::try_from(hint_words).unwrap_or(0)]
            })
        } else {
            Vec::new()
        };
        // A keyed or stateful mock draws its client secret from `rng` (S2; a stateful one models a PIR that draws its
        // PRF key and hint in `setup`, as Piano and RMS24 do); the flaw draws it from the seed instead.
        let key = if !self.keyed && self.stateful.is_none() {
            0
        } else if self.has(Flaw::KeyFromSeed) {
            let s = ctx.seed().derive(KEY_LABEL);
            u64::from_le_bytes(s.as_bytes()[..8].try_into().unwrap_or([0; 8]))
        } else {
            rng.next_u64()
        };
        if self.has(Flaw::KeyInPublic) {
            salt = key;
        }
        let public = MockPublic {
            rows: db.rows(),
            lanes: db.lanes(),
            width: db.width(),
            kappa: self.space.kappa(),
            lwe_n: self.lwe_n(),
            salt,
            budget: self.stateful.unwrap_or(0),
            hint,
        };
        Ok(PirSetup {
            public,
            client: MockClient {
                key,
                remaining: self.stateful,
                broken: false,
                counter: 0,
                last_lane: 0,
            },
            server: MockDb(db, if self.keyed { Self::eval_key(key) } else { 0 }),
        })
    }

    fn query_vector<R: CryptoRng + ?Sized>(
        &self,
        pp: &MockPublic,
        cpriv: &mut MockClient,
        x: &QueryVector,
        rng: &mut R,
    ) -> Result<(MockQuery, MockState)> {
        let s = self.arrangement(pp)?;
        let mask = self.space.mask();
        let lenient = if self.has(Flaw::SilentReduce) {
            Some(match x {
                QueryVector::Sparse(v) => {
                    QueryVector::Sparse(v.iter().map(|&(r, c)| (r, c & mask)).collect())
                }
                QueryVector::Dense(v) => QueryVector::Dense(v.iter().map(|&c| c & mask).collect()),
                other => other.clone(),
            })
        } else if self.has(Flaw::AcceptsUnsorted) {
            Some(match x {
                QueryVector::Sparse(v) => {
                    let mut v = v.clone();
                    v.sort_unstable();
                    v.dedup_by_key(|e| e.0);
                    QueryVector::Sparse(v.into_iter().filter(|e| e.1 != 0).collect())
                }
                other => other.clone(),
            })
        } else {
            None
        };
        lenient.as_ref().unwrap_or(x).validate(s.rows, s.space)?;
        let mut dense = vec![0u32; s.rows as usize];
        let mut support = 0usize;
        let mut put = |r: u32, c: u16| {
            if let Some(slot) = dense.get_mut(r as usize) {
                *slot = u32::from(c);
                support += 1;
            }
        };
        match lenient.as_ref().unwrap_or(x) {
            QueryVector::Unit(r) => put(
                if self.has(Flaw::UnitOffByOne) {
                    (*r + 1) % s.rows
                } else {
                    *r
                },
                1,
            ),
            QueryVector::Sparse(v) => v.iter().for_each(|&(r, c)| put(r, c)),
            QueryVector::Dense(v) => v
                .iter()
                .enumerate()
                .for_each(|(r, &c)| put(u32::try_from(r).unwrap_or(u32::MAX), c)),
            _ => return Err(Error::unsupported("query vector kind")),
        }
        let pad = if self.has(Flaw::SupportLeak) {
            support
        } else {
            0
        };
        let state = MockState {
            nonce: [0; 8],
            lane: 0,
            index: 0,
            vector: true,
            broken: false,
        };
        self.make_query(pp, cpriv, dense, pad, &state, rng)
    }

    fn recover_vector(
        &self,
        pp: &MockPublic,
        _cpriv: &mut MockClient,
        state: MockState,
        answer: &MockAnswer,
    ) -> Result<Vec<u16>> {
        let s = self.arrangement(pp)?;
        if answer.0.len() as u64 != s.omega() {
            return Err(Error::ShapeMismatch {
                what: "mock answer",
                expected: s.omega(),
                got: u64_of(answer.0.len()),
            });
        }
        let mut out: Vec<u16> = answer
            .0
            .iter()
            .enumerate()
            .map(|(c, &v)| {
                let v = v.wrapping_sub(self.pad(pp.salt, &state.nonce, c));
                u16::try_from(v & u32::from(self.space.mask())).unwrap_or(0)
            })
            .collect();
        let w = s.width as usize;
        let p = self.p_cell(s.rows);
        for g in 0..s.lanes {
            let g_bytes = g.to_le_bytes();
            if state.broken || Self::hit(p, 2, &[&pp.salt.to_le_bytes(), &state.nonce, &g_bytes]) {
                let lo = g as usize * w;
                self.corrupt(&mut out[lo..lo + w]);
            }
        }
        if self.has(Flaw::DropsColumns) {
            out.truncate(w);
        }
        Ok(out)
    }

    fn matrix_shape(&self, pp: &MockPublic) -> Result<MatrixShape> {
        let mut s = self.arrangement(pp)?;
        if self.has(Flaw::ShapeLiar) {
            s.rows += 1;
        }
        Ok(s)
    }

    fn log2_correctness_vector(&self, pp: &MockPublic) -> Result<Log2Prob> {
        if self.has(Flaw::ColumnBoundLow) {
            return Ok(Log2Prob::ZERO);
        }
        Ok(self.plan_for(pp)?.bounds.paper.delta_lin)
    }
}

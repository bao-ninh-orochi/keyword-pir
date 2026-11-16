//! [`MockIndexOnly`]: a mock that is only an `IndexPir`.

use super::*;
use keyword_pir_core::rand_core::CryptoRng;

/// A mock that is only an [`IndexPir`]: the subject of the compile-fail cases that need a PIR without the
/// additive or linear-answer capability.
#[derive(Clone, Debug)]
pub struct MockIndexOnly(MockPir);

impl MockIndexOnly {
    /// An index-only mock over `Z_{2^kappa}`.
    ///
    /// # Panics
    /// If `kappa` is outside `1..=16`.
    pub fn new(kappa: u32) -> Self {
        MockIndexOnly(MockPir::new(kappa))
    }
}

impl IndexPir for MockIndexOnly {
    type Public = MockPublic;
    type ClientPriv = MockClient;
    type ServerDb = MockDb;
    type Query = MockQuery;
    type QueryState = MockState;
    type Answer = MockAnswer;

    fn info(&self) -> PirInfo {
        PirInfo {
            caps: Caps::NONE,
            ..self.0.info()
        }
    }

    fn plain_space(&self) -> PlainSpace {
        self.0.plain_space()
    }

    fn plan(&self, shape: &DbShape) -> Result<Plan> {
        self.0.plan(shape)
    }

    fn plan_for(&self, pp: &MockPublic) -> Result<Plan> {
        self.0.plan_for(pp)
    }

    fn setup<R: CryptoRng + ?Sized>(
        &self,
        db: CellArray,
        ctx: &mut BuildCtx,
        rng: &mut R,
    ) -> Result<PirSetup<Self>> {
        let s = self.0.setup(db, ctx, rng)?;
        Ok(PirSetup {
            public: s.public,
            client: s.client,
            server: s.server,
        })
    }

    fn query<R: CryptoRng + ?Sized>(
        &self,
        pp: &MockPublic,
        cpriv: &mut MockClient,
        index: u64,
        rng: &mut R,
    ) -> Result<(MockQuery, MockState)> {
        self.0.query(pp, cpriv, index, rng)
    }

    fn answer(&self, pp: &MockPublic, db: &MockDb, query: &MockQuery) -> Result<MockAnswer> {
        self.0.answer(pp, db, query)
    }

    fn recover(
        &self,
        pp: &MockPublic,
        cpriv: &mut MockClient,
        state: MockState,
        answer: &MockAnswer,
    ) -> Result<Vec<u16>> {
        self.0.recover(pp, cpriv, state, answer)
    }
}

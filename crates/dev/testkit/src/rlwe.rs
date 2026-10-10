//! `ToyRlwe`: the A3 control, an additive PIR whose `Partial` differs from its `Answer` and whose final
//! modulus switch is lossy in the way that makes summing finished answers wrong (design `08`, prep S8 2.2).
//!
//! A partial element is `m * 2^(32 - kappa) + e` (wrapping) with a keyed noise `|e| <= 2^(t - 1)`. `finalize`
//! switches down by `t = 28 - kappa` bits (keeping `kappa + 4` bits) and adds a fixed bias of 5 units, so one
//! `finalize` decodes (`bias + noise < 8` units, also for the summed noise of four instances) while the sum of two
//! or more finished answers drifts out of range (`2 * 5 >= 8`). `Aggregate` sums the partials and finalizes once; the broken variant finalizes each
//! partial first, which is the mistake the type system forbids and the property `agg_sum` must catch.
use crate::mock::{
    MockAnswer, MockClient, MockDb, MockPartial, MockPir, MockPublic, MockQuery, MockState,
};
use keyword_pir_core::rand_core::CryptoRng;
use keyword_pir_core::*;
use keyword_pir_hash::hash_u64;

/// Guard bits kept after the modulus switch.
const G: u32 = 4;
/// Fixed bias of one finalize, in coarse units; half a unit of `m` is `2^(G-1) = 8`.
const BIAS: u32 = 5;

/// A partial answer: `Z_{2^32}` elements carrying `m * 2^(32 - kappa) + noise`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RlwePartial(pub Vec<u32>);

/// A finished answer: `kappa + 4` bits per element.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RlweAnswer(pub Vec<u32>);

impl Wire for RlweAnswer {
    fn payload_len(&self) -> usize {
        4 * self.0.len()
    }
    fn encoded_len(&self) -> usize {
        4 + 4 * self.0.len()
    }
    fn encode_into(&self, out: &mut Vec<u8>) {
        keyword_pir_core::wire::put_u32s(out, &self.0);
    }
    fn decode(input: &mut &[u8]) -> Result<Self> {
        Ok(RlweAnswer(keyword_pir_core::wire::get_u32s(input)?))
    }
}

/// The toy RLWE-like PIR.
#[derive(Clone, Debug)]
pub struct ToyRlwe {
    mock: MockPir,
    kappa: u32,
    broken: bool,
}

impl ToyRlwe {
    /// A toy RLWE PIR over `Z_{2^kappa}`.
    ///
    /// # Panics
    /// If `kappa` is outside `1..=12` (the coarse answer must fit 16 bits).
    pub fn new(kappa: u32) -> Self {
        assert!((1..=12).contains(&kappa), "ToyRlwe kappa must be in 1..=12");
        ToyRlwe {
            mock: MockPir::new(kappa),
            kappa,
            broken: false,
        }
    }

    /// `BrokenAggregate`: `aggregate` finalizes every partial and then adds, the negative control of `agg_sum`.
    #[doc(hidden)]
    pub fn broken_aggregate(mut self) -> Self {
        self.broken = true;
        self
    }

    /// The hand-sum of two finished answers (the `rlwe_like` hook of `additive_conformance!`).
    pub fn rlwe_sum(a: &RlweAnswer, b: &RlweAnswer) -> RlweAnswer {
        RlweAnswer(
            a.0.iter()
                .zip(&b.0)
                .map(|(x, y)| x.wrapping_add(*y))
                .collect(),
        )
    }

    fn t(&self) -> u32 {
        32 - self.kappa - G
    }

    fn noisy(&self, pp: &MockPublic, nonce: &[u8; 8], plain: &[u32]) -> RlwePartial {
        let t = self.t();
        let half = 1u64 << (t - 1);
        let out = plain
            .iter()
            .enumerate()
            .map(|(c, &m)| {
                let mut key = pp.salt().to_le_bytes().to_vec();
                key.extend_from_slice(nonce);
                key.extend_from_slice(&(c as u64).to_le_bytes());
                let r = hash_u64("testkit/toy-rlwe-noise", &[0u8; 32], 0, &key) % (2 * half + 1);
                let e = r as i64 - half as i64;
                (m << (32 - self.kappa)).wrapping_add(e as u32)
            })
            .collect();
        RlwePartial(out)
    }

    fn switch(&self, p: &RlwePartial) -> RlweAnswer {
        let keep = (1u32 << (self.kappa + G)) - 1;
        RlweAnswer(
            p.0.iter()
                .map(|&x| ((x >> self.t()).wrapping_add(BIAS)) & keep)
                .collect(),
        )
    }

    fn decode(&self, a: u32) -> u16 {
        let m = (a.wrapping_add(1 << (G - 1)) >> G) & ((1u32 << self.kappa) - 1);
        u16::try_from(m).unwrap_or(0)
    }
}

impl IndexPir for ToyRlwe {
    type Public = MockPublic;
    type ClientPriv = MockClient;
    type ServerDb = MockDb;
    type Query = MockQuery;
    type QueryState = MockState;
    type Answer = RlweAnswer;

    fn info(&self) -> PirInfo {
        PirInfo {
            id: "toy-rlwe",
            caps: Caps::ADDITIVE,
            ..self.mock.info()
        }
    }
    fn plain_space(&self) -> PlainSpace {
        self.mock.plain_space()
    }
    fn plan(&self, shape: &DbShape) -> Result<Plan> {
        self.mock.plan(shape)
    }
    fn plan_for(&self, pp: &MockPublic) -> Result<Plan> {
        self.mock.plan_for(pp)
    }
    fn setup<R: CryptoRng + ?Sized>(
        &self,
        db: CellArray,
        ctx: &mut BuildCtx,
        rng: &mut R,
    ) -> Result<PirSetup<Self>> {
        let s = self.mock.setup(db, ctx, rng)?;
        Ok(PirSetup {
            public: s.public,
            client: s.client,
            server: s.server,
        })
    }
    fn client_init(&self, pp: &MockPublic) -> Result<MockClient> {
        self.mock.client_init(pp)
    }
    fn query<R: CryptoRng + ?Sized>(
        &self,
        pp: &MockPublic,
        cpriv: &mut MockClient,
        index: u64,
        rng: &mut R,
    ) -> Result<(MockQuery, MockState)> {
        self.mock.query(pp, cpriv, index, rng)
    }
    fn answer(&self, pp: &MockPublic, db: &MockDb, query: &MockQuery) -> Result<RlweAnswer> {
        let p = self.answer_partial(pp, db, query)?;
        self.finalize(pp, p)
    }
    fn recover(
        &self,
        pp: &MockPublic,
        cpriv: &mut MockClient,
        state: MockState,
        answer: &RlweAnswer,
    ) -> Result<Vec<u16>> {
        let plain = MockAnswer(
            answer
                .0
                .iter()
                .map(|&a| u32::from(self.decode(a)))
                .collect(),
        );
        self.mock.recover(pp, cpriv, state, &plain)
    }
}

impl AdditivePir for ToyRlwe {
    type Partial = RlwePartial;

    fn alignment_hint(&self) -> AlignmentHint {
        self.mock.alignment_hint()
    }

    fn plan_sum(&self, shapes: &[DbShape]) -> Result<Log2Prob> {
        self.mock.plan_sum(shapes)
    }

    fn answer_partial(&self, pp: &MockPublic, db: &MockDb, q: &MockQuery) -> Result<RlwePartial> {
        let MockPartial(plain) = self.mock.answer_partial(pp, db, q)?;
        let mask = (1u32 << self.kappa) - 1;
        let plain: Vec<u32> = plain.iter().map(|x| x & mask).collect();
        Ok(self.noisy(pp, q.nonce(), &plain))
    }

    fn finalize(&self, _pp: &MockPublic, partial: RlwePartial) -> Result<RlweAnswer> {
        Ok(self.switch(&partial))
    }

    fn aggregate(&self, pps: &[&MockPublic], partials: Vec<RlwePartial>) -> Result<RlweAnswer> {
        if pps.len() != partials.len() || partials.is_empty() {
            return Err(Error::invalid("aggregate needs one pp per partial"));
        }
        if self.broken {
            let mut it = partials.iter().map(|p| self.switch(p));
            let first = it.next().ok_or_else(|| Error::invalid("no partials"))?;
            return Ok(it.fold(first, |a, b| Self::rlwe_sum(&a, &b)));
        }
        let len = partials[0].0.len();
        let mut sum = vec![0u32; len];
        for p in &partials {
            if p.0.len() != len {
                return Err(Error::ShapeMismatch {
                    what: "partial",
                    expected: len as u64,
                    got: p.0.len() as u64,
                });
            }
            for (s, x) in sum.iter_mut().zip(&p.0) {
                *s = s.wrapping_add(*x);
            }
        }
        Ok(self.switch(&RlwePartial(sum)))
    }

    fn recover_sum(
        &self,
        pps: &[&MockPublic],
        cprivs: &mut [&mut MockClient],
        states: Vec<MockState>,
        answer: &RlweAnswer,
        slot: u32,
    ) -> Result<Vec<u16>> {
        let plain = MockAnswer(
            answer
                .0
                .iter()
                .map(|&a| u32::from(self.decode(a)))
                .collect(),
        );
        self.mock.recover_sum(pps, cprivs, states, &plain, slot)
    }

    fn alignment(&self, pp: &MockPublic) -> Result<Alignment> {
        self.mock.alignment(pp)
    }

    fn log2_correctness_sum(&self, pps: &[&MockPublic]) -> Result<Log2Prob> {
        self.mock.log2_correctness_sum(pps)
    }
}

//! `MockPir`: an INSECURE, exact index PIR for tests.
//!
//! It implements [`IndexPir`], [`AdditivePir`] and [`LinearAnswerPir`] for any `kappa` in `1..=16`. The query is
//! the dense row selector in the clear next to an 8-byte nonce drawn from the client `rng` (so rule S2 is
//! testable); the answer is `x . DB mod 2^kappa` over all `omega` columns. `Partial` and `Answer` are distinct
//! types, so adding finalised answers does not compile (CF10).
//!
//! The answer is masked, as an LWE answer is: column `c` carries `x . DB + pad(salt, nonce, c)`, where `salt` is the
//! public salt of the instance and `nonce` the client nonce of the query. `recover` removes the pad of its own
//! state and instance, `recover_sum` the sum of the pads of its states and instances, so a state paired with the
//! answer of another query or another instance, or `pps` and states in different orders, give garbage instead of
//! the cell. This is the strict mode, on by default ([`MockPir::with_strict`] turns it off).
//!
//! Options: [`MockPir::with_lanes`] packs `L` cells per row (a SimplePIR-like `SameSlot` PIR), [`with_failure`]
//! injects recovery errors with a known probability and reports the matching `Log2Prob`s, [`stateful`] adds a
//! client query budget, and [`sizes`] pads the public parameters to the LWE hint size.
//!
//! [`with_failure`]: MockPir::with_failure
//! [`stateful`]: MockPir::stateful
//! [`sizes`]: MockPir::sizes
use keyword_pir_core::rand_core::CryptoRng;
use keyword_pir_core::wire::{get_u32s, put_u32s, take};
use keyword_pir_core::*;
use keyword_pir_hash::hash_u64;
use std::fmt;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

/// The mock is not secure: rows built from it must carry `insecure = true`.
pub const INSECURE: bool = true;

/// Header bytes of [`MockPublic`] (five `u32`, two `u64`).
const HEADER_BYTES: u64 = 36;
/// Label of the public salt seed (`ctx.seed().derive(SALT_LABEL)`).
const SALT_LABEL: &str = "mock/salt";

/// How recovery errors are injected.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum FailureModel {
    /// Never fails.
    None,
    /// Every recovered cell, every `w`-column group of a vector and every sum fails with probability `delta`.
    Constant(f64),
    /// A cell on `rho` rows fails with probability `rho * delta_row`; a sum of instances with `sum_j rho_j *
    /// delta_row`; a vector with `L` such groups. Separates `sum_j delta_j` from `d * delta_0` on unequal parts.
    PerRow(f64),
}

/// How the public parameters are sized.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SizeModel {
    /// Report what is serialised.
    Compact,
    /// Pad `pp` with a zero hint of `4 n omega` bytes, the LWE formula.
    LweLike {
        /// LWE dimension `n`.
        n: u32,
    },
}

/// Deliberate bugs, one per negative control of the PIR macros. Not part of the stable API.
#[doc(hidden)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Flaw {
    /// Recovering the last cell returns a wrong value (`roundtrip`).
    OffByOneLast,
    /// `query` wraps an out-of-range index instead of rejecting it (`edge_errors`).
    NoIndexCheck,
    /// The public salt comes from the client rng (`setup_is_pure`).
    ImpureSetup,
    /// The query nonce is derived from the public salt (`client_secrets_from_rng_only`).
    SecretReuse,
    /// The query nonce is a hash of the public salt and a per-client counter, not of the rng
    /// (`client_secrets_from_rng_only`): two queries of one client differ, two fresh clients repeat.
    SecretFromCounter,
    /// `recover` reads the lane of the client's last query instead of the one in its state
    /// (`state_single_use`, on a packing mock).
    RecoverUsesLastQuery,
    /// The plan understates the answer size (`wire`).
    WireLenLiar,
    /// `answer` multiplies only the first half of the rows (`Counting` with a cell probe: the cells actually
    /// processed fall below the cells the plan declares).
    ProcessesHalfRows,
    /// `answer` indexes the query without checking its length (`edge_errors`).
    UncheckedQuery,
    /// `answer` is not a function of the query (`server_pure`).
    NondetAnswer,
    /// The query length leaks the index parity (`query_shape_independent`).
    LeakyLength,
    /// After the budget the client answers wrongly instead of failing (`stateful_budget`).
    WrongAfterBudget,
    /// `plan_for` panics on a zero-row `pp` (`metadata_total`).
    PanicOnEmptyPlan,
    /// `plan_for` differs from `plan` (`plan_matches_pp`).
    BadPlan,
    /// `client_init` returns a client that cannot recover (`client_init_ok`).
    ClientNeedsSetupState,
    /// `info().caps` omits the additive flag (`available`).
    LyingCaps,
    /// `additive_available` fails although the caps claim the capability (`available`).
    LyingAvailable,
    /// `finalize` differs from `answer` (`answer_eq_finalize`).
    FinalizeMismatch,
    /// `aggregate` of one partial differs from `finalize` (`d_one`).
    AggD1,
    /// `aggregate` weights partials by position (`order_free`).
    OrderDependentAgg,
    /// `log2_correctness_sum` is too small (`sum_bound`).
    SumBoundLow,
    /// The sum bound, in the plan and in the built `pp` alike, is a tenth of what it should be: it agrees with
    /// itself but falls below the single-instance bound (`sum_bound`, the `>= single` half).
    SumBoundShrinks,
    /// The sum bound, in the plan and in the built `pp` alike, is halved for three instances: above the single
    /// bound but not monotone in `d` (`sum_bound`, the monotone half).
    SumBoundNotMonotone,
    /// `aggregate` appends a zero element, so the answer is longer than the plan says (`sizes_match`).
    AggregateLenLiar,
    /// `alignment` says `Any` although cells pack, and `recover_sum` merges across slots (`alignment`).
    LyingAlignment,
    /// `alignment_hint` says one record per answer although cells pack (`alignment`).
    LyingHint,
    /// `recover_vector` returns only the first `w` columns (`matvec`).
    DropsColumns,
    /// `setup(db)` reverses the cells (`setup_law`).
    SetupLawBroken,
    /// `Unit(r)` selects row `r + 1` (`unit_is_row`).
    UnitOffByOne,
    /// Coefficients `>= p` are silently reduced (`coefficient_range`).
    SilentReduce,
    /// Unsorted sparse vectors are accepted (`sparse_normal_form`).
    AcceptsUnsorted,
    /// The query length leaks the support size (`query_len_support_independent`).
    SupportLeak,
    /// `matrix_shape` reports one row too many (`edge_values`).
    ShapeLiar,
    /// `log2_correctness_vector` is too small (`bound_all_columns`).
    ColumnBoundLow,
}

/// The mock PIR. See the module docs.
#[derive(Clone)]
pub struct MockPir {
    space: PlainSpace,
    lanes: u32,
    equal_parts: bool,
    failure: FailureModel,
    stateful: Option<u64>,
    size: SizeModel,
    flaw: Option<Flaw>,
    strict: bool,
    counter: Arc<AtomicU64>,
    cells_worked: Arc<AtomicU64>,
}

impl fmt::Debug for MockPir {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "MockPir(INSECURE, kappa={}, lanes={})",
            self.space.kappa(),
            self.lanes
        )
    }
}

impl MockPir {
    /// A mock over `Z_{2^kappa}`, one cell per row.
    ///
    /// # Panics
    /// If `kappa` is outside `1..=16` (test-code precondition).
    pub fn new(kappa: u32) -> Self {
        MockPir {
            space: PlainSpace::pow2(kappa).expect("MockPir kappa must be in 1..=16"),
            lanes: 1,
            equal_parts: false,
            failure: FailureModel::None,
            stateful: None,
            size: SizeModel::Compact,
            flaw: None,
            strict: true,
            counter: Arc::new(AtomicU64::new(0)),
            cells_worked: Arc::new(AtomicU64::new(0)),
        }
    }

    /// Pack `lanes` cells per row: the arrangement is `ceil(N / lanes) x lanes` and the PIR is `SameSlot`.
    pub fn with_lanes(mut self, lanes: u32) -> Self {
        self.lanes = lanes.max(1);
        self
    }

    /// Require equal part sizes in Sigma_part / Sigma_hom (RLWE-like PIRs).
    pub fn with_equal_parts(mut self, on: bool) -> Self {
        self.equal_parts = on;
        self
    }

    /// Inject recovery failures.
    pub fn with_failure(mut self, f: FailureModel) -> Self {
        self.failure = f;
        self
    }

    /// Give the client a budget of `queries` queries (a client-preprocessing PIR).
    pub fn stateful(mut self, queries: u64) -> Self {
        self.stateful = Some(queries);
        self
    }

    /// Strict mode (default on): answers are masked by a pad of the instance and the query, so a state only
    /// recovers the answer of its own query on its own instance (see the module docs). Off, the answer is the
    /// plain product and any state recovers any answer of the same shape.
    pub fn with_strict(mut self, on: bool) -> Self {
        self.strict = on;
        self
    }

    /// Choose the size model.
    pub fn sizes(mut self, m: SizeModel) -> Self {
        self.size = m;
        self
    }

    /// A mock with one deliberate bug (negative controls).
    #[doc(hidden)]
    pub fn with_flaw(mut self, flaw: Flaw) -> Self {
        self.flaw = Some(flaw);
        self
    }

    /// A counter of the cells `answer` and `answer_partial` actually multiplied: every row the product visits
    /// counts `lanes` cells, so an honest run adds the plan's `cells_processed` (`rows x lanes`). Hand it to
    /// `Counting::with_cell_probe` to compare the measured work with the declared one.
    pub fn cell_probe(&self) -> Arc<AtomicU64> {
        Arc::clone(&self.cells_worked)
    }

    fn has(&self, f: Flaw) -> bool {
        self.flaw == Some(f)
    }

    /// The pad of column `col` of the answer to the query with `nonce` on the instance with `salt` (zero unless
    /// strict). A splitmix64 step: cheap, and every bit of the three inputs reaches the result.
    fn pad(&self, salt: u64, nonce: &[u8; 8], col: usize) -> u32 {
        if !self.strict {
            return 0;
        }
        let mut z = salt
            ^ u64::from_le_bytes(*nonce).rotate_left(17)
            ^ (col as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15);
        z = z.wrapping_add(0x9E37_79B9_7F4A_7C15);
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        (z ^ (z >> 31)) as u32
    }

    fn lwe_n(&self) -> u32 {
        match self.size {
            SizeModel::Compact => 0,
            SizeModel::LweLike { n } => n,
        }
    }

    fn p_cell(&self, rows: u32) -> f64 {
        match self.failure {
            FailureModel::None => 0.0,
            FailureModel::Constant(d) => d.clamp(0.0, 1.0),
            FailureModel::PerRow(d) => (f64::from(rows) * d).clamp(0.0, 1.0),
        }
    }

    fn p_sum(&self, rows: &[u32]) -> f64 {
        match self.failure {
            FailureModel::None => 0.0,
            FailureModel::Constant(d) => d.clamp(0.0, 1.0),
            FailureModel::PerRow(d) => {
                let mut p = rows.iter().map(|&r| f64::from(r)).sum::<f64>() * d;
                if self.has(Flaw::SumBoundShrinks) {
                    p *= 0.1;
                }
                if self.has(Flaw::SumBoundNotMonotone) && rows.len() == 3 {
                    p *= 0.5;
                }
                p.clamp(0.0, 1.0)
            }
        }
    }

    fn p_vec(&self, rows: u32, lanes: u32) -> f64 {
        (f64::from(lanes) * self.p_cell(rows)).min(1.0)
    }

    fn log2(p: f64) -> Log2Prob {
        if p <= 0.0 {
            Log2Prob::ZERO
        } else {
            Log2Prob::new(p.log2()).unwrap_or(Log2Prob::ZERO)
        }
    }

    fn arrangement(&self, pp: &MockPublic) -> Result<MatrixShape> {
        if pp.rows == 0 || pp.lanes == 0 || pp.width == 0 {
            return Err(Error::invalid("mock pp has a zero dimension"));
        }
        let space = PlainSpace::pow2(pp.kappa)?;
        if space != self.space {
            return Err(Error::Mismatch {
                what: "plaintext space of the mock pp",
            });
        }
        // Sizes derived from a server-supplied pp are bounded before anything allocates (ONR-005).
        let words = u64::from(pp.rows)
            .checked_mul(u64::from(pp.lanes))
            .and_then(|c| c.checked_mul(u64::from(pp.width)))
            .unwrap_or(u64::MAX);
        Limits::DEFAULT.check_u16("mock pp matrix", words)?;
        Ok(MatrixShape {
            rows: pp.rows,
            lanes: pp.lanes,
            width: pp.width,
            space,
        })
    }

    fn plan_of(&self, s: MatrixShape, lwe_n: u32) -> Result<Plan> {
        let too_large = || Error::TooLarge {
            what: "mock plan size",
            words: u64::from(s.rows),
            max: u64::MAX,
        };
        let omega = s.omega();
        let hint = 4u64.saturating_mul(u64::from(lwe_n)).saturating_mul(omega);
        let omega4 = omega.checked_mul(4).ok_or_else(too_large)?;
        let answer = omega4
            .checked_add(if self.has(Flaw::WireLenLiar) { 4 } else { 0 })
            .ok_or_else(too_large)?;
        let rows_omega = u64::from(s.rows).checked_mul(omega).ok_or_else(too_large)?;
        let resident = rows_omega.checked_mul(2).ok_or_else(too_large)?;
        let p = self.p_cell(s.rows);
        Ok(Plan {
            sizes: Sizes {
                query: 8 + 4 * u64::from(s.rows),
                answer,
                partial: omega4,
                hint,
                public: HEADER_BYTES.saturating_add(hint),
                client_resident: 0,
                server_resident: resident,
            },
            work: Work {
                macs: rows_omega,
                cells_processed: s.cells(),
            },
            bounds: PirBounds {
                paper: BoundForm {
                    label: "mock",
                    delta: Self::log2(p),
                    delta_lin: Self::log2(self.p_vec(s.rows, s.lanes)),
                },
                alt: None,
            },
            arrangement: s,
        })
    }

    /// `true` with probability `p`, keyed by `parts` (salt, nonce, index, group): independent trials come from
    /// fresh setup seeds and fresh client nonces.
    fn hit(p: f64, tag: u8, parts: &[&[u8]]) -> bool {
        if p <= 0.0 {
            return false;
        }
        if p >= 1.0 {
            return true;
        }
        let key: Vec<u8> = std::iter::once(&[tag][..])
            .chain(parts.iter().copied())
            .flatten()
            .copied()
            .collect();
        let h = hash_u64("testkit/mock-failure", &[0u8; 32], 0, &key);
        // p < 1, so p * 2^64 < 2^64: the cast is exact up to rounding.
        h < (p * 18_446_744_073_709_551_616.0) as u64
    }

    fn corrupt(&self, out: &mut [u16]) {
        if let Some(v) = out.first_mut() {
            *v = v.wrapping_add(1) & self.space.mask();
        }
    }

    fn consume(&self, cp: &mut MockClient) -> Result<()> {
        if let Some(rem) = cp.remaining.as_mut() {
            if *rem == 0 {
                if self.has(Flaw::WrongAfterBudget) {
                    cp.broken = true;
                } else {
                    return Err(Error::Exhausted {
                        what: "mock query budget",
                    });
                }
            } else {
                *rem -= 1;
            }
        }
        Ok(())
    }

    fn make_query<R: CryptoRng + ?Sized>(
        &self,
        pp: &MockPublic,
        cp: &mut MockClient,
        x: Vec<u32>,
        pad: usize,
        state: MockState,
        rng: &mut R,
    ) -> Result<(MockQuery, MockState)> {
        self.consume(cp)?;
        let nonce = if self.has(Flaw::SecretReuse) {
            pp.salt.to_le_bytes()
        } else if self.has(Flaw::SecretFromCounter) {
            hash_u64(
                "testkit/mock-counter",
                &[0u8; 32],
                cp.counter,
                &pp.salt.to_le_bytes(),
            )
            .to_le_bytes()
        } else {
            rng.next_u64().to_le_bytes()
        };
        let broken = cp.broken;
        cp.counter += 1;
        cp.last_lane = state.lane;
        Ok((
            MockQuery {
                nonce,
                x,
                pad: vec![0; pad],
            },
            MockState {
                nonce,
                broken,
                ..state
            },
        ))
    }

    fn product(&self, pp: &MockPublic, db: &MockDb, q: &MockQuery) -> Result<MockPartial> {
        let s = self.arrangement(pp)?;
        if self.has(Flaw::UncheckedQuery) {
            // The flaw: trust the query length, so a short query panics on the index.
            let omega = usize::try_from(s.omega()).map_err(|_| Error::invalid("omega"))?;
            let mut acc = vec![0u32; omega];
            for r in 0..s.rows as usize {
                let c = q.x[r];
                let row = u32::try_from(r)
                    .ok()
                    .and_then(|r| db.0.row(r))
                    .ok_or(Error::invariant("mock row"))?;
                for (a, &v) in acc.iter_mut().zip(row) {
                    *a = a.wrapping_add(c.wrapping_mul(u32::from(v)));
                }
            }
            self.mask_columns(pp, q, &mut acc);
            return Ok(MockPartial(acc));
        }
        if q.x.len() != s.rows as usize {
            return Err(Error::ShapeMismatch {
                what: "mock query",
                expected: u64::from(s.rows),
                got: u64::try_from(q.x.len()).unwrap_or(u64::MAX),
            });
        }
        let omega = usize::try_from(s.omega()).map_err(|_| Error::invalid("omega"))?;
        let mut acc = vec![0u32; omega];
        let visited = if self.has(Flaw::ProcessesHalfRows) {
            q.x.len() / 2
        } else {
            q.x.len()
        };
        self.cells_worked.fetch_add(
            (visited as u64).saturating_mul(u64::from(s.lanes)),
            Ordering::Relaxed,
        );
        for (r, &c) in q.x.iter().enumerate().take(visited) {
            if c == 0 {
                continue;
            }
            let row = u32::try_from(r)
                .ok()
                .and_then(|r| db.0.row(r))
                .ok_or(Error::invariant("mock row"))?;
            for (a, &v) in acc.iter_mut().zip(row) {
                *a = a.wrapping_add(c.wrapping_mul(u32::from(v)));
            }
        }
        self.mask_columns(pp, q, &mut acc);
        Ok(MockPartial(acc))
    }

    fn mask_columns(&self, pp: &MockPublic, q: &MockQuery, acc: &mut [u32]) {
        for (c, a) in acc.iter_mut().enumerate() {
            *a = a.wrapping_add(self.pad(pp.salt, &q.nonce, c));
        }
    }

    fn reduce(&self, v: &[u32]) -> Vec<u32> {
        let m = u32::from(self.space.mask());
        v.iter().map(|x| x & m).collect()
    }

    fn rows_of_shape(&self, cells: u64) -> Result<u32> {
        u32::try_from(cells.div_ceil(u64::from(self.lanes)))
            .map_err(|_| Error::invalid("too many rows"))
    }
}

/// `pp` of a mock instance. `hint` is zero padding in the `LweLike` size model.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MockPublic {
    rows: u32,
    lanes: u32,
    width: u32,
    kappa: u32,
    lwe_n: u32,
    salt: u64,
    budget: u64,
    hint: Vec<u32>,
}

impl MockPublic {
    /// The public salt (a function of the setup seed) that keys failure injection and noise.
    pub fn salt(&self) -> u64 {
        self.salt
    }
}
wire_struct!(MockPublic {
    rows,
    lanes,
    width,
    kappa,
    lwe_n,
    salt,
    budget,
    hint
});

/// The server's matrix.
#[derive(Clone, Debug)]
pub struct MockDb(pub CellMatrix);

/// The client: its remaining query budget, if stateful.
#[derive(Clone, Debug)]
pub struct MockClient {
    remaining: Option<u64>,
    broken: bool,
    /// Queries made so far (read only by [`Flaw::SecretFromCounter`]).
    counter: u64,
    /// Lane of the last query (read only by [`Flaw::RecoverUsesLastQuery`]).
    last_lane: u32,
}

/// A query: 8 bytes of client randomness, the dense selector in the clear, and padding (empty unless a
/// negative control makes the length depend on the query).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MockQuery {
    nonce: [u8; 8],
    x: Vec<u32>,
    pad: Vec<u32>,
}

impl MockQuery {
    /// The client nonce.
    pub fn nonce(&self) -> &[u8; 8] {
        &self.nonce
    }
}

impl Wire for MockQuery {
    fn payload_len(&self) -> usize {
        8 + 4 * (self.x.len() + self.pad.len())
    }

    fn encoded_len(&self) -> usize {
        8 + 4 + 4 * self.x.len() + 4 + 4 * self.pad.len()
    }

    fn encode_into(&self, out: &mut Vec<u8>) {
        out.extend_from_slice(&self.nonce);
        put_u32s(out, &self.x);
        put_u32s(out, &self.pad);
    }

    fn decode(input: &mut &[u8]) -> Result<Self> {
        let mut nonce = [0u8; 8];
        nonce.copy_from_slice(take(input, 8)?);
        Ok(MockQuery {
            nonce,
            x: get_u32s(input)?,
            pad: get_u32s(input)?,
        })
    }
}

/// A finished answer: `omega` elements, each below `p`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MockAnswer(pub Vec<u32>);

impl Wire for MockAnswer {
    fn payload_len(&self) -> usize {
        4 * self.0.len()
    }

    fn encoded_len(&self) -> usize {
        4 + 4 * self.0.len()
    }

    fn encode_into(&self, out: &mut Vec<u8>) {
        put_u32s(out, &self.0);
    }

    fn decode(input: &mut &[u8]) -> Result<Self> {
        Ok(MockAnswer(get_u32s(input)?))
    }
}

/// An answer before the final reduction. A distinct type: finished answers cannot be aggregated.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MockPartial(pub Vec<u32>);

/// Client state of one query.
#[derive(Clone, Debug)]
pub struct MockState {
    nonce: [u8; 8],
    lane: u32,
    index: u64,
    vector: bool,
    broken: bool,
}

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
        Ok(MockClient {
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
        self.make_query(pp, cpriv, x, pad, state, rng)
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
                got: u64::try_from(answer.0.len()).unwrap_or(u64::MAX),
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

impl AdditivePir for MockPir {
    type Partial = MockPartial;

    fn additive_available(&self) -> Result<()> {
        if self.has(Flaw::LyingAvailable) {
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
                    expected: u64::try_from(len).unwrap_or(u64::MAX),
                    got: u64::try_from(p.0.len()).unwrap_or(u64::MAX),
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
                got: u64::try_from(answer.0.len()).unwrap_or(u64::MAX),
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

impl LinearAnswerPir for MockPir {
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
                remaining: self.stateful,
                broken: false,
                counter: 0,
                last_lane: 0,
            },
            server: MockDb(db),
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
        self.make_query(pp, cpriv, dense, pad, state, rng)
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
                got: u64::try_from(answer.0.len()).unwrap_or(u64::MAX),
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

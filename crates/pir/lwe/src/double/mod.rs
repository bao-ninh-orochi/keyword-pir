//! `DoublePir`: DoublePIR (Henzinger, Hong, Corrigan-Gibbs, Meiklejohn, Vaikuntanathan, USENIX
//! Security 2023, Section 5) as an [`IndexPir`] over `Z_{2^kappa}`.
//!
//! Two levels of LWE, `q = 2^32`, a discrete Gaussian error of sigma = 6.4 and a uniform secret.
//! The first level is a SimplePIR over the database `D` (`l x m`); the second level is a SimplePIR
//! over the base-`p` digits of the first-level answer and of the first-level hint, so the client
//! downloads a hint of `X n^2 delta` words (`X = w`) instead of one of `l n` words. See
//! `protocol.rs` for the algorithm, `params.rs` for the dimensions and `bounds.rs` for the
//! correctness bound.
//!
//! Layout. A cell is `w` consecutive rows of one column of `D` (`X = Ne = w`), cell `i` sits in
//! column `i % m` and row block `i / m`: the arrangement is `rho = l / w` rows, `L = m` lanes and
//! width `w`, so the framework's `locate` is the reference's `(i / M, i % M)`.
//!
//! Not additive and not linear-answer (`Caps::NONE`): the second level decodes the first-level
//! answer, so answers do not add.

use keyword_pir_core::num::u64_of;
use keyword_pir_core::rand_core::CryptoRng;
use keyword_pir_core::{
    BuildCtx, Caps, CellArray, DbShape, Error, IndexPir, Limits, MatrixShape, PirInfo, PirSetup,
    PlainSpace, Plan, Profile, Result, SecurityClaim, Seed, Sizes, Work,
};

use crate::params::MAX_LWE_DIM;
use crate::sampler;

mod bounds;
mod kernel;
mod params;
mod protocol;
mod wire;

use kernel::{COMPRESSION, Matrix};
use params::{Params, digits_of, pick_dims};
use protocol::{AnswerParts, ClientState, ServerState};

/// The label of the derived seed of the first-level public matrix `A1` (`m x n`).
const A1_SEED_LABEL: &str = "lwe/double-a1";
/// The label of the derived seed of the second-level public matrix `A2` (`l/w x n`).
const A2_SEED_LABEL: &str = "lwe/double-a2";

/// The flavor byte of a [`DoublePublic`] (1 and 2 belong to `LwePir`).
pub(crate) const FLAVOR_ID: u8 = 3;
/// Bytes of the fixed header of a [`DoublePublic`]: flavor, `kappa`, two pad bytes, then `n`, `l`,
/// `m`, `w` as `u32`.
pub(crate) const HEADER_BYTES: u64 = 20;
/// Bytes of one matrix seed.
pub(crate) const SEED_BYTES: u64 = 32;
/// The largest `kappa`: the packed database holds three entries of 10 bits per word
/// (`Basis = 10` in `database.go`), so `p <= 2^10`.
pub const MAX_KAPPA: u32 = 10;

/// DoublePIR over `Z_{2^kappa}`, `kappa` in `1..=10`, with `q = 2^32`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DoublePir {
    space: PlainSpace,
    lwe_dim: u32,
}

impl DoublePir {
    /// The catalogue id.
    pub const ID: &'static str = "double";
    /// The default LWE dimension `n`: 1088, the smallest multiple of 64 whose full lattice-estimator
    /// minimum is at least 128.5 bits (129.44; `docs/security/results.md`, section 2.4, D145).
    /// The paper and `params.csv` use `n = 1024`, which the same estimator puts at 121.53 bits.
    pub const DEFAULT_LWE_DIM: u32 = 1088;

    /// DoublePIR over `space` at [`DoublePir::DEFAULT_LWE_DIM`].
    ///
    /// # Errors
    ///
    /// [`Error::InvalidParams`] if `kappa` is above [`MAX_KAPPA`].
    pub fn new(space: PlainSpace) -> Result<Self> {
        let pir = DoublePir {
            space,
            lwe_dim: Self::DEFAULT_LWE_DIM,
        };
        pir.validate()?;
        Ok(pir)
    }

    /// Replace the LWE dimension. The builder is infallible; an `n` of zero or above the supported
    /// range is refused by the first plan, setup or `client_init` that uses it, or earlier by
    /// [`DoublePir::validate`].
    #[must_use]
    pub fn with_lwe_dim(mut self, lwe_dim: u32) -> Self {
        self.lwe_dim = lwe_dim;
        self
    }

    /// The LWE dimension `n`.
    pub fn lwe_dim(&self) -> u32 {
        self.lwe_dim
    }

    /// Check the configuration now.
    ///
    /// # Errors
    ///
    /// [`Error::InvalidParams`] for `n` of zero or above the supported maximum, or `kappa` above
    /// [`MAX_KAPPA`].
    pub fn validate(&self) -> Result<()> {
        if self.lwe_dim == 0 || self.lwe_dim > MAX_LWE_DIM {
            return Err(Error::invalid("DoublePIR: LWE dimension out of range"));
        }
        if self.space.kappa() > MAX_KAPPA {
            return Err(Error::invalid(
                "DoublePIR: kappa above 10 (the packed database holds 10-bit entries)",
            ));
        }
        Ok(())
    }

    /// A toy configuration for the conformance suites: `n = 64`, `kappa = 8`.
    #[doc(hidden)]
    pub fn tiny() -> Self {
        DoublePir {
            space: PlainSpace::pow2(8).expect("kappa 8 is valid"),
            lwe_dim: 64,
        }
    }

    fn check_space(&self, space: PlainSpace) -> Result<()> {
        if space == self.space {
            Ok(())
        } else {
            Err(Error::Mismatch {
                what: "plaintext space differs from the PIR's",
            })
        }
    }

    fn geometry(&self, l: u32, m: u32, w: u32) -> Result<Geometry> {
        self.validate()?;
        Geometry::new(self.lwe_dim, self.space.kappa(), l, m, w)
    }

    /// The geometry of `pp` after checking that it is this PIR's instance.
    fn check_public(&self, pp: &DoublePublic) -> Result<Geometry> {
        if u32::from(pp.kappa) != self.space.kappa() {
            return Err(Error::Mismatch {
                what: "public parameters of another plaintext space",
            });
        }
        // The server must not choose the LWE parameters the client encrypts under (ONR-005).
        if pp.lwe_dim != self.lwe_dim {
            return Err(Error::Mismatch {
                what: "public parameters with another LWE dimension than the client's",
            });
        }
        let g = self.geometry(pp.l, pp.m, pp.width)?;
        if u64_of(pp.hint.len()) != g.hint_words()? {
            return Err(Error::Mismatch {
                what: "hint does not match the header",
            });
        }
        Ok(g)
    }

    fn check_db(&self, g: &Geometry, db: &DoubleDb) -> Result<()> {
        if (db.l, db.m, db.width, db.lwe_dim, db.kappa) != (g.l, g.m, g.w, g.n, g.kappa) {
            return Err(Error::Mismatch {
                what: "server database does not match the public parameters",
            });
        }
        Ok(())
    }

    fn plan_of(&self, g: &Geometry) -> Result<Plan> {
        let hint = g.hint_words()?;
        let bytes = |words: u64| mul(words, 4);
        let public = HEADER_BYTES + 2 * SEED_BYTES + bytes(hint)?;
        let sizes = Sizes {
            query: bytes(g.query_words()?)?,
            answer: bytes(g.answer_words()?)?,
            partial: 0,
            hint: bytes(hint)?,
            public,
            client_resident: bytes(g.client_words()?)?.saturating_add(bytes(hint)?),
            server_resident: bytes(g.server_words()?)?,
            upload: 0,
        };
        let (l, m, delta, n) = (u64::from(g.l), u64::from(g.m), g.digits(), u64::from(g.n));
        let level2 = mul(mul(delta, l)?, 2 * n + 1)?;
        let arrangement = MatrixShape {
            rows: g.rb(),
            lanes: g.m,
            width: g.w,
            space: self.space,
        };
        Ok(Plan {
            sizes,
            work: Work {
                macs: mul(l, m)?.saturating_add(level2),
                cells_processed: arrangement.cells(),
            },
            bounds: bounds::bound_forms(&g.params(), u64::from(g.w))?,
            arrangement,
        })
    }

    /// `client_init` with an explicit allocation ceiling for the client's expansion of `A1` and `A2`.
    ///
    /// # Errors
    ///
    /// [`Error::Mismatch`] if `pp` is of another configuration than this PIR's.
    pub fn client_init_with_limits(
        &self,
        pp: &DoublePublic,
        limits: Limits,
    ) -> Result<DoubleClient> {
        self.check_public(pp)?;
        Ok(DoubleClient {
            a1: None,
            a2: None,
            a1_seed: *pp.a1_seed.as_bytes(),
            a2_seed: *pp.a2_seed.as_bytes(),
            limits,
        })
    }

    /// The matrices `A1` and `A2` of `cpriv`, expanded on first use (limit-checked, ONR-005).
    fn ensure_a<'a>(
        &self,
        pp: &DoublePublic,
        g: &Geometry,
        c: &'a mut DoubleClient,
    ) -> Result<(&'a Matrix, &'a Matrix)> {
        if c.a1_seed != *pp.a1_seed.as_bytes() || c.a2_seed != *pp.a2_seed.as_bytes() {
            return Err(Error::Mismatch {
                what: "client state belongs to another instance",
            });
        }
        if c.a1.is_none() || c.a2.is_none() {
            let (m, rb, n) = (u64::from(g.m), u64::from(g.rb()), u64::from(g.n));
            let words = mul(m.saturating_add(rb), n)?;
            c.limits.check("double public matrices (A1, A2)", words)?;
            c.a1 = Some(expand(&c.a1_seed, g.m, g.n)?);
            c.a2 = Some(expand(&c.a2_seed, g.rb(), g.n)?);
        }
        match (c.a1.as_ref(), c.a2.as_ref()) {
            (Some(a1), Some(a2)) => Ok((a1, a2)),
            _ => Err(Error::invariant("A cache")),
        }
    }
}

/// Checked product of two counts.
fn mul(a: u64, b: u64) -> Result<u64> {
    a.checked_mul(b).ok_or(Error::TooLarge {
        what: "double size",
        words: u64::MAX,
        max: u64::MAX,
    })
}

/// A uniform `rows x n` matrix from a seed (`MatrixRand`).
fn expand(seed: &[u8; 32], rows: u32, n: u32) -> Result<Matrix> {
    let data = sampler::sample_public_matrix(seed, rows, n);
    Matrix::from_vec(rows as usize, n as usize, data)
}

/// The validated shape of an instance: LWE dimension, `kappa`, `D` is `l x m`, `w | l`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Geometry {
    n: u32,
    kappa: u32,
    l: u32,
    m: u32,
    w: u32,
}

impl Geometry {
    fn new(n: u32, kappa: u32, l: u32, m: u32, w: u32) -> Result<Self> {
        if n == 0 || n > MAX_LWE_DIM || kappa == 0 || kappa > MAX_KAPPA {
            return Err(Error::invalid("DoublePIR: n or kappa out of range"));
        }
        if l == 0 || m == 0 || w == 0 || l % w != 0 {
            return Err(Error::invalid("DoublePIR: bad database dimensions"));
        }
        Ok(Geometry { n, kappa, l, m, w })
    }

    fn params(&self) -> Params {
        Params {
            n: u64::from(self.n),
            l: u64::from(self.l),
            m: u64::from(self.m),
            p: 1u64 << self.kappa,
        }
    }

    /// Row blocks `l / w`.
    fn rb(&self) -> u32 {
        self.l / self.w
    }

    /// `delta`: base-`p` digits of an element of `Z_q`.
    fn digits(&self) -> u64 {
        digits_of(1u64 << self.kappa)
    }

    /// Words of the hint `H2`: `w n delta n`; its wire count is a `u32`.
    fn hint_words(&self) -> Result<u64> {
        let n = u64::from(self.n);
        let words = mul(mul(mul(u64::from(self.w), n)?, self.digits())?, n)?;
        if words > u64::from(u32::MAX) {
            return Err(Error::TooLarge {
                what: "hint (w*n*delta*n) on the wire",
                words,
                max: u64::from(u32::MAX),
            });
        }
        Ok(words)
    }

    /// Words of the three answer parts: `delta w n + w n delta + delta w`.
    fn answer_words(&self) -> Result<u64> {
        mul(
            mul(self.digits(), u64::from(self.w))?,
            2 * u64::from(self.n) + 1,
        )
    }

    /// Words of a query: `m + l/w`.
    fn query_words(&self) -> Result<u64> {
        Ok(u64::from(self.m) + u64::from(self.rb()))
    }

    /// Words of `A1` and `A2`.
    fn client_words(&self) -> Result<u64> {
        mul(u64::from(self.m) + u64::from(self.rb()), u64::from(self.n))
    }

    /// Words of `DB~`: the packed database, the packed `H1'` and the transposed padded `A2`.
    fn server_words(&self) -> Result<u64> {
        let c = COMPRESSION as u64;
        let m3 = u64::from(self.m).div_ceil(c);
        let rb3 = u64::from(self.rb()).div_ceil(c);
        let n = u64::from(self.n);
        let h1_rows = mul(mul(u64::from(self.w), n)?, self.digits())?;
        mul(u64::from(self.l), m3)?
            .checked_add(mul(h1_rows, rb3)?)
            .and_then(|s| s.checked_add(n * c * rb3))
            .ok_or(Error::TooLarge {
                what: "double server state",
                words: u64::MAX,
                max: u64::MAX,
            })
    }

    /// An upper bound on the words alive at once during Setup (the database, `A1`, `A2`, `H1` and
    /// its digit expansion with one copy each, `H2` and the packed server state).
    fn setup_words(&self) -> Result<u64> {
        let (l, m, n) = (u64::from(self.l), u64::from(self.m), u64::from(self.n));
        let parts = [
            mul(l, m)?,
            self.client_words()?,
            mul(2, mul(l, n)?)?,
            mul(2, mul(mul(n, self.digits())?, l)?)?,
            self.hint_words()?,
            self.server_words()?,
        ];
        parts
            .iter()
            .try_fold(0u64, |a, &b| a.checked_add(b))
            .ok_or(Error::TooLarge {
                what: "double setup buffers",
                words: u64::MAX,
                max: u64::MAX,
            })
    }
}

// ---------------------------------------------------------------------------------------------
// Public, client, server, query, answer, state types
// ---------------------------------------------------------------------------------------------

/// `pp`: a 20-byte header (`flavor = 3`, `kappa`, `n`, `l`, `m`, `w`), the two 32-byte matrix seeds
/// and the hint `H2` (row-major `w n delta x n`).
#[derive(Clone, PartialEq, Eq)]
pub struct DoublePublic {
    pub(crate) lwe_dim: u32,
    pub(crate) kappa: u8,
    pub(crate) l: u32,
    pub(crate) m: u32,
    pub(crate) width: u32,
    pub(crate) a1_seed: Seed,
    pub(crate) a2_seed: Seed,
    pub(crate) hint: Vec<u32>,
}

impl DoublePublic {
    /// Rows `rho = l / w` of the arrangement.
    pub fn rows(&self) -> u32 {
        self.l / self.width.max(1)
    }

    /// Lanes `L = m` of the arrangement (the width of the first-level database).
    pub fn lanes(&self) -> u32 {
        self.m
    }

    /// Cell width `w`.
    pub fn width(&self) -> u32 {
        self.width
    }

    /// The height `l` of the first-level database.
    pub fn db_height(&self) -> u32 {
        self.l
    }

    /// LWE dimension `n`.
    pub fn lwe_dim(&self) -> u32 {
        self.lwe_dim
    }

    /// The plaintext bit-width `kappa`.
    pub fn kappa(&self) -> u32 {
        u32::from(self.kappa)
    }

    /// The hint `H2`, row-major `w n delta x n`.
    pub fn hint(&self) -> &[u32] {
        &self.hint
    }
}

impl core::fmt::Debug for DoublePublic {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("DoublePublic")
            .field("kappa", &self.kappa)
            .field("lwe_dim", &self.lwe_dim)
            .field("l", &self.l)
            .field("m", &self.m)
            .field("width", &self.width)
            .finish_non_exhaustive()
    }
}

/// `cpriv`: the (lazily expanded) public matrices `A1` and `A2`, and the allocation ceiling.
pub struct DoubleClient {
    a1: Option<Matrix>,
    a2: Option<Matrix>,
    a1_seed: [u8; 32],
    a2_seed: [u8; 32],
    limits: Limits,
}

impl core::fmt::Debug for DoubleClient {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("DoubleClient")
            .field("a_resident", &self.a1.is_some())
            .finish_non_exhaustive()
    }
}

/// `DB~`: the packed database, the packed `H1'` and the transposed padded `A2`.
pub struct DoubleDb {
    l: u32,
    m: u32,
    width: u32,
    lwe_dim: u32,
    kappa: u32,
    db: Matrix,
    server: ServerState,
}

impl core::fmt::Debug for DoubleDb {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "DoubleDb({} x {})", self.l, self.m)
    }
}

/// `qu`: `q1` (length `m`) and `q2` (length `l / w`), neither zero padded.
#[derive(Clone, PartialEq, Eq)]
pub struct DoubleQuery {
    pub(crate) q1: Vec<u32>,
    pub(crate) q2: Vec<u32>,
}

impl DoubleQuery {
    /// The first-level query `q1`.
    pub fn first(&self) -> &[u32] {
        &self.q1
    }

    /// The second-level query `q2`.
    pub fn second(&self) -> &[u32] {
        &self.q2
    }
}

impl core::fmt::Debug for DoubleQuery {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "DoubleQuery({}, {})", self.q1.len(), self.q2.len())
    }
}

/// `ans`: `h1` (`delta w x n`), `a2` (`w n delta`) and `h2` (`delta w`).
#[derive(Clone, PartialEq, Eq)]
pub struct DoubleAnswer(pub(crate) AnswerParts);

impl core::fmt::Debug for DoubleAnswer {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(
            f,
            "DoubleAnswer({}, {}, {})",
            self.0.h1.len(),
            self.0.a2.len(),
            self.0.h2.len()
        )
    }
}

/// `st`: the two secrets (wiped on drop, never printed) and the offset corrections, bound to the
/// instance by the first matrix seed.
pub struct DoubleState {
    st: ClientState,
    seed: [u8; 32],
}

impl core::fmt::Debug for DoubleState {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("DoubleState").finish_non_exhaustive()
    }
}

/// Lay the cells out in `D`: cell `i` is the `w` rows `(i / m) w ..` of column `i % m`; entries are
/// shifted to `[-p/2, p/2)` (`MakeDB`), padding included.
fn load_db(db: &CellArray, g: &Geometry) -> Result<Matrix> {
    let (l, m, w) = (g.l as usize, g.m as usize, g.w as usize);
    let mut d = Matrix::zeros(l, m)?;
    for i in 0..db.len() {
        let cell = db.cell(i).ok_or(Error::invariant("cell"))?;
        let i = usize::try_from(i).map_err(|_| Error::invariant("cell index"))?;
        let (col, block) = (i % m, i / m);
        for (e, &v) in cell.iter().enumerate() {
            d.data[(block * w + e) * m + col] = u32::from(v);
        }
    }
    d.sub((1u32 << g.kappa) / 2);
    Ok(d)
}

impl IndexPir for DoublePir {
    type Public = DoublePublic;
    type ClientPriv = DoubleClient;
    type ServerDb = DoubleDb;
    type Query = DoubleQuery;
    type QueryState = DoubleState;
    type Answer = DoubleAnswer;

    fn info(&self) -> PirInfo {
        PirInfo {
            id: Self::ID,
            citation: "DoublePIR: Henzinger, Hong, Corrigan-Gibbs, Meiklejohn, Vaikuntanathan (USENIX Security 2023), henzinger2023onesimple",
            caps: Caps::NONE,
            servers: 1,
            profile: Profile::Reference,
            // Only the default `n` has an estimate (`docs/security/results.md`, D145); every other `n`
            // carries no claim, as for `LwePir` (D105).
            security: (self.lwe_dim == Self::DEFAULT_LWE_DIM).then_some(SecurityClaim {
                bits: 128.0,
                assumption: "LWE, lattice-estimator 7d59f86 full (MATZOV) 129.4 bits at n = 1088 (D145)",
            }),
        }
    }

    fn plain_space(&self) -> PlainSpace {
        self.space
    }

    fn plan(&self, shape: &DbShape) -> Result<Plan> {
        self.check_space(shape.space)?;
        self.validate()?;
        let (l, m) = pick_dims(shape.cells, shape.width, self.lwe_dim)?;
        self.plan_of(&self.geometry(l, m, shape.width)?)
    }

    fn plan_for(&self, pp: &DoublePublic) -> Result<Plan> {
        let g = self.check_public(pp)?;
        self.plan_of(&g)
    }

    fn setup<R: CryptoRng + ?Sized>(
        &self,
        db: CellArray,
        ctx: &mut BuildCtx,
        _rng: &mut R,
    ) -> Result<PirSetup<Self>> {
        self.check_space(db.space())?;
        self.validate()?;
        let (l, m) = pick_dims(db.len(), db.width(), self.lwe_dim)?;
        let g = self.geometry(l, m, db.width())?;
        // Limits first: nothing is allocated before the buffers alive together are checked.
        g.hint_words()?;
        ctx.limits()
            .check("double setup buffers", g.setup_words()?)?;
        let limits = *ctx.limits();
        let a1_seed = *ctx.seed().derive(A1_SEED_LABEL).as_bytes();
        let a2_seed = *ctx.seed().derive(A2_SEED_LABEL).as_bytes();
        let params = g.params();
        let w = g.w as usize;

        let mut d = load_db(&db, &g)?;
        let (a1, a2) = ctx.phase("expand", || -> Result<_> {
            Ok((expand(&a1_seed, g.m, g.n)?, expand(&a2_seed, g.rb(), g.n)?))
        })?;
        let (server, h2) = ctx.phase("hint", || protocol::setup(&mut d, &a1, &a2, &params, w))?;
        Ok(PirSetup {
            public: DoublePublic {
                lwe_dim: g.n,
                kappa: u8::try_from(g.kappa).map_err(|_| Error::invariant("kappa"))?,
                l: g.l,
                m: g.m,
                width: g.w,
                a1_seed: Seed::from_bytes(a1_seed),
                a2_seed: Seed::from_bytes(a2_seed),
                hint: h2.data,
            },
            client: DoubleClient {
                a1: Some(a1),
                a2: Some(a2),
                a1_seed,
                a2_seed,
                limits,
            },
            server: DoubleDb {
                l: g.l,
                m: g.m,
                width: g.w,
                lwe_dim: g.n,
                kappa: g.kappa,
                db: d,
                server,
            },
        })
    }

    /// A client under [`Limits::DEFAULT`] (2^31 words); see [`DoublePir::client_init_with_limits`].
    fn client_init(&self, pp: &DoublePublic) -> Result<DoubleClient> {
        self.client_init_with_limits(pp, Limits::DEFAULT)
    }

    fn query<R: CryptoRng + ?Sized>(
        &self,
        pp: &DoublePublic,
        cpriv: &mut DoubleClient,
        index: u64,
        rng: &mut R,
    ) -> Result<(DoubleQuery, DoubleState)> {
        let g = self.check_public(pp)?;
        // The index is checked before anything is expanded or sampled.
        MatrixShape {
            rows: g.rb(),
            lanes: g.m,
            width: g.w,
            space: self.space,
        }
        .locate(index)?;
        let (a1, a2) = self.ensure_a(pp, &g, cpriv)?;
        let (st, q1, q2) = protocol::query(index, a1, a2, &g.params(), rng)?;
        Ok((
            DoubleQuery { q1, q2 },
            DoubleState {
                st,
                seed: *pp.a1_seed.as_bytes(),
            },
        ))
    }

    fn answer(
        &self,
        pp: &DoublePublic,
        db: &DoubleDb,
        query: &DoubleQuery,
    ) -> Result<DoubleAnswer> {
        let g = self.check_public(pp)?;
        self.check_db(&g, db)?;
        for (what, got, want) in [
            ("query q1", query.q1.len(), u64::from(g.m)),
            ("query q2", query.q2.len(), u64::from(g.rb())),
        ] {
            if u64_of(got) != want {
                return Err(Error::ShapeMismatch {
                    what,
                    expected: want,
                    got: u64_of(got),
                });
            }
        }
        let parts = protocol::answer(
            &db.db,
            &db.server,
            &query.q1,
            &query.q2,
            &g.params(),
            g.w as usize,
        )?;
        Ok(DoubleAnswer(parts))
    }

    fn recover(
        &self,
        pp: &DoublePublic,
        _cpriv: &mut DoubleClient,
        state: DoubleState,
        answer: &DoubleAnswer,
    ) -> Result<Vec<u16>> {
        let g = self.check_public(pp)?;
        if state.seed != *pp.a1_seed.as_bytes() {
            return Err(Error::Mismatch {
                what: "query state belongs to another instance",
            });
        }
        let (n, w, delta) = (u64::from(g.n), u64::from(g.w), g.digits());
        for (what, got, want) in [
            ("answer h1", answer.0.h1.len(), delta * w * n),
            ("answer a2", answer.0.a2.len(), w * n * delta),
            ("answer h2", answer.0.h2.len(), delta * w),
        ] {
            if u64_of(got) != want {
                return Err(Error::ShapeMismatch {
                    what,
                    expected: want,
                    got: u64_of(got),
                });
            }
        }
        if u64_of(state.st.secret1.len()) != n || u64_of(state.st.secret2.len()) != n {
            return Err(Error::Mismatch {
                what: "query state of another LWE dimension",
            });
        }
        let elems = protocol::recover(&pp.hint, &answer.0, &state.st, &g.params(), g.w as usize)?;
        elems
            .into_iter()
            .map(|v| {
                u16::try_from(v).map_err(|_| Error::invariant("recovered element exceeds u16"))
            })
            .collect()
    }
}

//! `LwePir<S>`: FrodoPIR and SimplePIR as one engine behind the three PIR traits (D20, D82).
//!
//! The flavor `S` picks the secret and error laws, the default LWE dimension and the default
//! centering; the [`ShapePolicy`] picks the arrangement of `N` cells into `rho x (L·w)`. Flavor
//! and shape are orthogonal: LanePIR-F is Frodo noise on four lanes, LanePIR-S is Simple noise on
//! the square shape, ChalametPIR is Frodo on one tall column.
//!
//! Secret lifecycle (one policy for every path). Wiped on drop: the negated secret of a query state,
//! the `c = sᵀH` of a warm query, the pre-rounding vector `ans − sᵀH` inside `recover*`, and the
//! decoded `ω`-vector (the queried cell and its lane neighbours) that `recover`, `recover_vector`,
//! `recover_prepared` and `recover_sum` slice the returned cells from. Not wiped: the cells handed
//! back to the caller (the caller asked for them) and everything public (the matrix seed a state
//! carries to bind it to its instance). No `Debug` prints a secret or the queried lane.
//!
//! Setup runs in this order: limits first, then `lift`, `expand`, `hint`; the
//! reference path is single-threaded and the parallel twins (used when `BuildCtx::threads() > 1`)
//! are bit-identical.

use core::any::TypeId;
use core::marker::PhantomData;
use keyword_pir_core::num::u64_of;

use keyword_pir_core::rand_core::CryptoRng;
use keyword_pir_core::{
    AdditivePir, Alignment, AlignmentHint, BoundLabel, BuildCtx, Caps, CellArray, CellMatrix,
    DbShape, Error, IndexPir, Limits, LinearAnswerPir, Log2Prob, MatrixShape, PirInfo, PirSetup,
    PlainSpace, Plan, Profile, QueryVector, Result, SecurityClaim, Seed, Sizes, Work,
};
use zeroize::Zeroizing;

use crate::bounds;
use crate::engine::{self, PreparedQuery, PreparedState, PublicParams, Query, QueryState};
use crate::matrix::{self, Database, Hint, PublicMatrix};
use crate::parallel::MAX_SETUP_THREADS;
use crate::params::{Centering, LweParams, Shape};
use crate::scheme::{ErrorDist, Frodo, LweScheme, Simple};
use crate::size;

/// How `N` cells are arranged into `rho` rows and `L` lanes of width `w`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum ShapePolicy {
    /// `(rho, L) = (N, 1)`: one cell per row (ChalametPIR, FrodoPIR).
    OnePerRow,
    /// `L = max(1, round(sqrt(N/w)))`, `rho = ceil(N/L)`: SimplePIR's near-square matrix.
    Square,
    /// `L` lanes, `rho = ceil(N/L)`. `Lanes(0)` is rejected.
    Lanes(u32),
    /// The given arrangement; requires `N <= rows·lanes`. `setup` builds exactly `rows` rows: the
    /// cells fill the matrix row by row and the slack (`rows·lanes - N` cells, and any whole rows
    /// past `ceil(N/lanes)`) is zero, readable like the tail padding of every other policy (D82 (3)).
    Fixed {
        /// Rows `rho`.
        rows: u32,
        /// Lanes `L`.
        lanes: u32,
    },
}

impl ShapePolicy {
    /// Resolve the policy for `cells` cells of width `width`: `(rho, L)`.
    ///
    /// Every result has `rho` and `omega = L·w` within `u32` (the engine's matrix dimensions).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidParams`] on `cells == 0`, `width == 0`, `Lanes(0)` or a `Fixed` shape that
    /// is too small for `cells`; [`Error::TooLarge`] when `rho` or `omega` exceed `u32`.
    pub fn resolve(&self, cells: u64, width: u32) -> Result<(u32, u32)> {
        if cells == 0 || width == 0 {
            return Err(Error::invalid(
                "a database needs at least one cell of width >= 1",
            ));
        }
        let too_large = |what: &'static str, v: u64| Error::TooLarge {
            what,
            words: v,
            max: u64::from(u32::MAX),
        };
        let (rows, lanes) = match *self {
            ShapePolicy::OnePerRow => (cells, 1u64),
            ShapePolicy::Lanes(0) => return Err(Error::invalid("Lanes(0)")),
            ShapePolicy::Lanes(l) => (cells.div_ceil(u64::from(l)), u64::from(l)),
            ShapePolicy::Fixed { rows, lanes } => {
                if u64::from(rows) * u64::from(lanes) < cells {
                    return Err(Error::invalid("Fixed shape is smaller than the database"));
                }
                (u64::from(rows), u64::from(lanes))
            }
            ShapePolicy::Square => {
                // f64 is exact for the argument sizes involved; only the rounding rule matters.
                let l = ((cells as f64 / f64::from(width)).sqrt().round() as u64).max(1);
                (cells.div_ceil(l), l)
            }
        };
        let rows32 = u32::try_from(rows).map_err(|_| too_large("matrix rows", rows))?;
        let lanes32 = u32::try_from(lanes).map_err(|_| too_large("matrix lanes", lanes))?;
        let omega = u64::from(lanes32) * u64::from(width);
        u32::try_from(omega).map_err(|_| too_large("matrix columns", omega))?;
        Ok((rows32, lanes32))
    }
}

/// The label of the derived seed of the public matrix `A` (`ctx.seed().derive(MATRIX_SEED_LABEL)`). The derived seed is
/// pinned by `crates/core/core/tests/seed_kat.rs` and by every setup known answer: the value never changes.
const MATRIX_SEED_LABEL: &str = "lwe/matrix";

/// Which Answer kernel runs. The match sits outside the kernel, once per
/// `answer`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum KernelProfile {
    /// The verbatim LanePIR kernel (default); what the paper times.
    Reference,
    /// Threaded row blocks over the same kernel; needs cargo feature `fast-kernel`. Reported
    /// separately.
    Fast,
}

/// How the client holds the public matrix `A`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum AExpansion {
    /// `A` is expanded once and kept resident (a streamed `A` is deferred, D20).
    Resident,
}

/// The configuration of an [`LwePir`].
#[derive(Clone, Debug, PartialEq)]
pub struct LweConfig {
    /// The plaintext space `Z_{2^kappa}`.
    pub space: PlainSpace,
    /// The LWE dimension `n`.
    pub lwe_dim: u32,
    /// Canonical or centered database cells.
    pub centering: Centering,
    /// How `N` cells are arranged.
    pub shape: ShapePolicy,
    /// The Answer kernel.
    pub kernel: KernelProfile,
    /// How the client holds `A`.
    pub client_a: AExpansion,
}

/// FrodoPIR / SimplePIR over `Z_{2^kappa}` with `q = 2^32`.
pub struct LwePir<S: LweScheme> {
    cfg: LweConfig,
    _flavor: PhantomData<fn() -> S>,
}

/// FrodoPIR: `n = 1566`, ternary secret and error, centered cells (D116); default [`ShapePolicy::OnePerRow`].
pub type FrodoPir = LwePir<Frodo>;
/// SimplePIR: `n = 1275`, sigma = 6.4 Gaussian error, centered cells; default [`ShapePolicy::Square`].
pub type SimplePir = LwePir<Simple>;

impl<S: LweScheme> Clone for LwePir<S> {
    fn clone(&self) -> Self {
        LwePir {
            cfg: self.cfg.clone(),
            _flavor: PhantomData,
        }
    }
}

impl<S: LweScheme> core::fmt::Debug for LwePir<S> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("LwePir")
            .field("flavor", &S::NAME)
            .field("cfg", &self.cfg)
            .finish()
    }
}

/// Whether `S` is one of the two flavors this crate ships (the only holders of wire ids 1 and 2).
fn is_builtin<S: LweScheme>() -> bool {
    TypeId::of::<S>() == TypeId::of::<Frodo>() || TypeId::of::<S>() == TypeId::of::<Simple>()
}

/// The wire id of a flavor (frodo = 1, simple = 2; D82 (5)): `S::WIRE_ID`, where the two shipped ids
/// belong to the two shipped types only.
fn flavor_id<S: LweScheme>() -> Result<u8> {
    if !is_builtin::<S>() && matches!(S::WIRE_ID, 1 | 2) {
        return Err(Error::unsupported(
            "an LWE flavor other than Frodo and Simple with a reserved wire id (1, 2)",
        ));
    }
    Ok(S::WIRE_ID)
}

/// The default arrangement of a flavor.
fn default_shape<S: LweScheme>() -> ShapePolicy {
    match S::ERROR {
        ErrorDist::Ternary => ShapePolicy::OnePerRow,
        ErrorDist::Gaussian { .. } => ShapePolicy::Square,
    }
}

impl<S: LweScheme> LwePir<S> {
    /// The flavor's defaults for `n`, centering and shape, over `Z_{2^kappa}`.
    ///
    /// # Errors
    ///
    /// [`Error::InvalidParams`] if the defaults are invalid for `space`.
    pub fn new(space: PlainSpace) -> Result<Self> {
        let cfg = LweConfig {
            space,
            lwe_dim: S::DEFAULT_LWE_DIM,
            centering: S::DEFAULT_CENTERING,
            shape: default_shape::<S>(),
            kernel: KernelProfile::Reference,
            client_a: AExpansion::Resident,
        };
        let pir = LwePir {
            cfg,
            _flavor: PhantomData,
        };
        pir.lwe_params()?;
        Ok(pir)
    }

    /// Replace the shape policy.
    #[must_use]
    pub fn with_shape(mut self, shape: ShapePolicy) -> Self {
        self.cfg.shape = shape;
        self
    }

    /// Replace the LWE dimension. The builder stays infallible (the zoo and the catalogue chain it): a dimension of
    /// zero or beyond the supported range is refused with [`Error::InvalidParams`] by the first plan, setup or
    /// `client_init` that uses it, before anything is allocated, or earlier by [`LwePir::validate`].
    #[must_use]
    pub fn with_lwe_dim(mut self, lwe_dim: u32) -> Self {
        self.cfg.lwe_dim = lwe_dim;
        self
    }

    /// Check the configuration now instead of at the first plan or setup: the LWE dimension and the plaintext space.
    ///
    /// # Errors
    /// [`Error::InvalidParams`] for an LWE dimension of zero or above the supported maximum, or a plaintext space
    /// outside the supported range.
    pub fn validate(&self) -> Result<()> {
        self.lwe_params().map(|_| ())
    }

    /// Replace the centering; the bounds follow it.
    #[must_use]
    pub fn with_centering(mut self, centering: Centering) -> Self {
        self.cfg.centering = centering;
        self
    }

    /// Select the Answer kernel.
    ///
    /// # Errors
    ///
    /// [`Error::Unsupported`] for [`KernelProfile::Fast`] without the `fast-kernel` feature.
    pub fn with_kernel(mut self, kernel: KernelProfile) -> Result<Self> {
        if kernel == KernelProfile::Fast && !cfg!(feature = "fast-kernel") {
            return Err(Error::unsupported("fast-kernel"));
        }
        self.cfg.kernel = kernel;
        Ok(self)
    }

    /// The configuration.
    pub fn config(&self) -> &LweConfig {
        &self.cfg
    }

    /// Largest `kappa` whose `delta_lin` (paper form, over `omega`) meets `target`, over the
    /// geometry closure; a port of `max_plaintext_bits`.
    ///
    /// In recipes `kappa` is explicit (D50) and no recipe path calls this method: it is an
    /// analytic helper over `delta_lin` alone (no read count, no adapter term), so it does not
    /// reproduce D118's largest-`p` rule on `delta_PIR`. The `delta_target` gate is
    /// `keyword_pir_bench::rows::check_delta_target` on the composed `Bounds`. `kappa` and `w` are
    /// circular (`w = ceil((f + 8l)/kappa)`), hence the closure.
    pub fn max_kappa(
        &self,
        target: Log2Prob,
        geometry: impl Fn(PlainSpace) -> Option<MatrixShape>,
    ) -> Option<PlainSpace> {
        bounds::max_kappa(S::ERROR, self.cfg.centering, target, geometry)
    }

    fn lwe_params(&self) -> Result<LweParams> {
        Ok(LweParams::from_bits(
            self.cfg.lwe_dim,
            self.cfg.space.kappa(),
            self.cfg.centering,
        )?)
    }

    fn check_space(&self, space: PlainSpace) -> Result<()> {
        if space == self.cfg.space {
            Ok(())
        } else {
            Err(Error::Mismatch {
                what: "plaintext space differs from the PIR's",
            })
        }
    }

    /// The analytic plan of an arrangement: one function for `plan`, `plan_for`, `plan_matrix`.
    fn plan_shape(lwe_dim: u32, centering: Centering, m: MatrixShape) -> Result<Plan> {
        let kappa = m.space.kappa();
        let lwe = LweParams::from_bits(lwe_dim, kappa, centering)?;
        let omega = u32::try_from(m.omega()).map_err(|_| Error::TooLarge {
            what: "matrix columns",
            words: m.omega(),
            max: u64::from(u32::MAX),
        })?;
        let shape = Shape::new(m.rows, omega)?;
        if m.lanes == 0 || m.width == 0 {
            return Err(Error::invalid("a matrix needs lanes >= 1 and width >= 1"));
        }
        let n = lwe.lwe_dim();
        engine::check_hint_wire_words(n, omega)?;
        let sizes = Sizes {
            query: size::query_bytes(shape),
            answer: size::answer_bytes(shape),
            partial: size::answer_bytes(shape),
            hint: size::hint_bytes(n, shape),
            public: size::public_bytes(n, shape),
            client_resident: size::client_resident_bytes(n, shape),
            server_resident: size::database_bytes(shape),
        };
        Ok(Plan {
            sizes,
            work: Work {
                macs: shape.cells(),
                cells_processed: m.cells(),
            },
            bounds: bounds::bound_forms(S::ERROR, centering, m.rows, m.width, m.lanes, kappa)?,
            arrangement: m,
        })
    }

    /// The rows of each partition (resolved by the shape policy) and the common width, for the planned sum bounds.
    fn sum_geometry(&self, shapes: &[DbShape]) -> Result<(Vec<u32>, u32)> {
        let first = shapes
            .first()
            .ok_or(Error::invalid("plan_sum needs at least one shape"))?;
        let mut part_rows = Vec::with_capacity(shapes.len());
        for s in shapes {
            self.check_space(s.space)?;
            if s.width != first.width {
                return Err(Error::Mismatch {
                    what: "partition shapes differ in width",
                });
            }
            part_rows.push(self.cfg.shape.resolve(s.cells, s.width)?.0);
        }
        Ok((part_rows, first.width))
    }

    /// The engine's parameter bundle for `pp`; rejects a `pp` of another flavor or configuration.
    fn engine_params(&self, pp: &LwePublic) -> Result<PublicParams<S>> {
        if pp.flavor != flavor_id::<S>()? {
            return Err(Error::Mismatch {
                what: "public parameters of another LWE flavor",
            });
        }
        if u32::from(pp.kappa) != self.cfg.space.kappa() {
            return Err(Error::Mismatch {
                what: "public parameters of another plaintext space",
            });
        }
        // The server must not choose the LWE parameters the client encrypts under (ONR-005).
        if pp.lwe_dim != self.cfg.lwe_dim {
            return Err(Error::Mismatch {
                what: "public parameters with another LWE dimension than the client's",
            });
        }
        if pp.centering != self.cfg.centering {
            return Err(Error::Mismatch {
                what: "public parameters with another centering than the client's",
            });
        }
        let lwe = LweParams::from_bits(pp.lwe_dim, u32::from(pp.kappa), pp.centering)?;
        let omega = pp.omega()?;
        if pp.hint.lwe_dim() != pp.lwe_dim || pp.hint.cols() != omega {
            return Err(Error::Mismatch {
                what: "hint does not match the header",
            });
        }
        let shape = Shape::new(pp.rows, omega)?;
        Ok(PublicParams::new(lwe, shape, *pp.matrix_seed.as_bytes()))
    }

    /// The arrangement recorded in `pp`.
    fn shape_of(&self, pp: &LwePublic) -> MatrixShape {
        MatrixShape {
            rows: pp.rows,
            lanes: pp.lanes,
            width: pp.width,
            space: self.cfg.space,
        }
    }

    /// The `A` cache of `cpriv`, expanded on first use (limit-checked, ONR-005).
    fn ensure_a<'a>(&self, pp: &LwePublic, c: &'a mut LweClient) -> Result<&'a PublicMatrix> {
        if c.seed != *pp.matrix_seed.as_bytes() {
            return Err(Error::Mismatch {
                what: "client state belongs to another instance",
            });
        }
        if c.a.is_none() {
            c.a = Some(matrix::expand_public_matrix(
                &c.seed, pp.rows, pp.lwe_dim, &c.limits,
            )?);
        }
        c.a.as_ref().ok_or(Error::invariant("A cache"))
    }

    fn check_db(&self, pp: &LwePublic, db: &LweDb) -> Result<()> {
        let shape = db.0.shape();
        let lwe = db.0.lwe();
        if shape.rows() != pp.rows
            || u64::from(shape.cols()) != u64::from(pp.lanes) * u64::from(pp.width)
            || lwe.plaintext_bits() != u32::from(pp.kappa)
        {
            return Err(Error::Mismatch {
                what: "server database does not match the public parameters",
            });
        }
        Ok(())
    }

    /// The part of an answer that holds the cell of `lane`.
    fn lane_cells(pp: &LwePublic, lane: u32, y: &[u32]) -> Result<Vec<u16>> {
        if lane >= pp.lanes {
            return Err(Error::Mismatch {
                what: "query state lane exceeds the lanes of the public parameters",
            });
        }
        let w = usize::try_from(pp.width).map_err(|_| Error::invariant("width"))?;
        let from = usize::try_from(lane).map_err(|_| Error::invariant("lane"))? * w;
        let part = y
            .get(from..from + w)
            .ok_or(Error::invariant("lane outside the answer"))?;
        to_u16(part)
    }

    /// The limit checks of Setup (step 2), before anything is allocated.
    fn check_buffers(&self, limits: &Limits, rows: u32, lanes: u32, width: u32) -> Result<()> {
        let lwe = self.lwe_params()?;
        let omega = lanes
            .checked_mul(width)
            .ok_or(Error::invalid("lanes * width overflows u32"))?;
        let shape = Shape::new(rows, omega)?;
        PublicParams::<S>::new(lwe, shape, [0u8; 32]).validate(limits)?;
        Ok(())
    }

    /// Steps 3-7 of the setup pipeline on an arranged matrix (shared by `setup` and
    /// `setup_matrix`, so `setup(db) == setup_matrix(arrange(db))`).
    fn build(&self, matrix: CellMatrix, ctx: &mut BuildCtx) -> Result<PirSetup<Self>> {
        self.check_space(matrix.space())?;
        let (rows, lanes, width) = (matrix.rows(), matrix.lanes(), matrix.width());
        let limits = *ctx.limits();
        self.check_buffers(&limits, rows, lanes, width)?;
        let lwe = self.lwe_params()?;
        let n = lwe.lwe_dim();
        let flavor = flavor_id::<S>()?;
        let kappa = u8::try_from(lwe.plaintext_bits()).map_err(|_| Error::invariant("kappa"))?;
        // Derive BEFORE the closures: `phase` holds `&mut ctx` (E0502).
        let seed_bytes = *ctx.seed().derive(MATRIX_SEED_LABEL).as_bytes();
        let threads = ctx.threads().min(MAX_SETUP_THREADS);

        let database = ctx.phase("lift", || Database::lift(matrix, lwe, &limits))?;
        let a = ctx.phase("expand", || {
            if threads > 1 {
                matrix::expand_public_matrix_parallel_with_threads(
                    &seed_bytes,
                    rows,
                    n,
                    &limits,
                    threads,
                )
            } else {
                matrix::expand_public_matrix(&seed_bytes, rows, n, &limits)
            }
        })?;
        let hint = ctx.phase("hint", || {
            if threads > 1 {
                matrix::compute_hint_parallel_with_threads(&a, &database, &limits, threads)
            } else {
                matrix::compute_hint(&a, &database, &limits)
            }
        })?;
        Ok(PirSetup {
            public: LwePublic {
                rows,
                lanes,
                width,
                lwe_dim: n,
                kappa,
                centering: lwe.centering(),
                flavor,
                matrix_seed: Seed::from_bytes(seed_bytes),
                hint,
            },
            client: LweClient {
                a: Some(a),
                seed: seed_bytes,
                limits,
            },
            server: LweDb(database),
        })
    }

    /// `client_init` with an explicit allocation ceiling for the client's expansion of `A`.
    ///
    /// The first query expands `A` to `rho·n` words, where `rho` comes from the received `Public`
    /// (the server's header): under [`Limits::DEFAULT`] a few-KB `Public` can make the client
    /// allocate and fill 8 GiB. A client that wants a tighter bound than that, or a larger one
    /// (a tall FrodoPIR database of more than about 1.37 M rows at `n = 1566` needs more than the
    /// default), passes it here. A `rho·n` above `limits` is refused with [`Error::TooLarge`]
    /// before anything is allocated.
    ///
    /// # Errors
    ///
    /// [`Error::Mismatch`] if `pp` is of another flavor or configuration than this PIR's.
    pub fn client_init_with_limits(&self, pp: &LwePublic, limits: Limits) -> Result<LweClient> {
        self.engine_params(pp)?;
        Ok(LweClient {
            a: None,
            seed: *pp.matrix_seed.as_bytes(),
            limits,
        })
    }

    /// Warm path (bench only): the offline half of a query, `b0 = sᵀA + eᵀ` and `c = sᵀH`.
    ///
    /// # Errors
    ///
    /// [`Error::Mismatch`] if `pp` or `cpriv` belong to another instance.
    pub fn prepare<R: CryptoRng + ?Sized>(
        &self,
        pp: &LwePublic,
        cpriv: &mut LweClient,
        rng: &mut R,
    ) -> Result<LwePrepared> {
        let params = self.engine_params(pp)?;
        let a = self.ensure_a(pp, cpriv)?;
        Ok(LwePrepared(
            engine::prepare::<S, R>(&params, a, &pp.hint, rng)?,
            *pp.matrix_seed.as_bytes(),
        ))
    }

    /// Warm path (bench only): the online half, `qu = b0 + Δ·u_row`.
    ///
    /// # Errors
    ///
    /// [`Error::IndexOutOfRange`] past `rho·L`.
    pub fn query_prepared(
        &self,
        pp: &LwePublic,
        prepared: LwePrepared,
        index: u64,
    ) -> Result<(LweQuery, LwePreparedState)> {
        let params = self.engine_params(pp)?;
        check_instance(pp, &prepared.1)?;
        let (row, lane) = self.shape_of(pp).locate(index)?;
        let (q, st) =
            engine::query_prepared::<S>(&params, prepared.0, engine::QueryVector::Unit(row))?;
        let seed = *pp.matrix_seed.as_bytes();
        Ok((LweQuery(q), LwePreparedState { st, lane, seed }))
    }

    /// Warm path (bench only): decode the cell of a prepared query.
    ///
    /// # Errors
    ///
    /// [`Error::ShapeMismatch`] if the answer or the state has the wrong length.
    pub fn recover_prepared(
        &self,
        pp: &LwePublic,
        state: &LwePreparedState,
        answer: &LweAnswer,
    ) -> Result<Vec<u16>> {
        let params = self.engine_params(pp)?;
        check_instance(pp, &state.seed)?;
        let y = Zeroizing::new(engine::recover_prepared::<S>(
            &params, &state.st, &answer.0,
        )?);
        Self::lane_cells(pp, state.lane, &y)
    }

    /// Check that `pps` are non-empty and agree on everything a merge needs; returns the first.
    fn check_group<'a>(&self, pps: &[&'a LwePublic]) -> Result<&'a LwePublic> {
        let first = pps.first().ok_or(Error::invalid("at least one instance"))?;
        for pp in pps {
            self.engine_params(pp)?;
            if (pp.flavor, pp.kappa, pp.centering, pp.width, pp.lanes)
                != (
                    first.flavor,
                    first.kappa,
                    first.centering,
                    first.width,
                    first.lanes,
                )
            {
                return Err(Error::Mismatch {
                    what: "instances differ in flavor, kappa, centering or arrangement",
                });
            }
        }
        Ok(first)
    }
}

impl LwePir<Frodo> {
    /// A toy configuration for the conformance suites: `n = 64`, `kappa = 8`.
    #[doc(hidden)]
    pub fn tiny() -> Self {
        let space = PlainSpace::pow2(8).expect("kappa 8 is valid");
        LwePir {
            cfg: LweConfig {
                space,
                lwe_dim: 64,
                centering: Frodo::DEFAULT_CENTERING,
                shape: ShapePolicy::OnePerRow,
                kernel: KernelProfile::Reference,
                client_a: AExpansion::Resident,
            },
            _flavor: PhantomData,
        }
    }
}

impl LwePir<Simple> {
    /// A toy configuration for the conformance suites: `n = 64`, `kappa = 8`.
    #[doc(hidden)]
    pub fn tiny() -> Self {
        let space = PlainSpace::pow2(8).expect("kappa 8 is valid");
        LwePir {
            cfg: LweConfig {
                space,
                lwe_dim: 64,
                centering: Simple::DEFAULT_CENTERING,
                shape: ShapePolicy::Square,
                kernel: KernelProfile::Reference,
                client_a: AExpansion::Resident,
            },
            _flavor: PhantomData,
        }
    }
}

/// Append zero rows until `matrix` has `rows` rows (a `Fixed` shape with slack). The caller has
/// already checked `rows·omega` against the limits; a matrix of `rows` or more rows is returned
/// unchanged.
fn pad_rows(matrix: CellMatrix, rows: u32) -> Result<CellMatrix> {
    if matrix.rows() >= rows {
        return Ok(matrix);
    }
    let (space, lanes, width) = (matrix.space(), matrix.lanes(), matrix.width());
    let total = u64::from(rows) * u64::from(lanes) * u64::from(width);
    let total = usize::try_from(total).map_err(|_| Error::TooLarge {
        what: "matrix elements",
        words: total,
        max: u64_of(usize::MAX),
    })?;
    let mut data = matrix.into_data();
    data.resize(total, 0);
    CellMatrix::new(space, rows, lanes, width, data)
}

fn to_u16(v: &[u32]) -> Result<Vec<u16>> {
    v.iter()
        .map(|&x| u16::try_from(x).map_err(|_| Error::invariant("recovered element exceeds u16")))
        .collect()
}

// ---------------------------------------------------------------------------------------------
// Public, client, server, query, answer, state types
// ---------------------------------------------------------------------------------------------

/// `pp`: a 20-byte header, the 32-byte matrix seed and the hint `H = A·D` (row-major `n × omega`).
#[derive(Clone, PartialEq, Eq)]
pub struct LwePublic {
    pub(crate) rows: u32,
    pub(crate) lanes: u32,
    pub(crate) width: u32,
    pub(crate) lwe_dim: u32,
    pub(crate) kappa: u8,
    pub(crate) centering: Centering,
    pub(crate) flavor: u8,
    pub(crate) matrix_seed: Seed,
    pub(crate) hint: Hint,
}

impl LwePublic {
    /// Rows `rho`.
    pub fn rows(&self) -> u32 {
        self.rows
    }

    /// Lanes `L`.
    pub fn lanes(&self) -> u32 {
        self.lanes
    }

    /// Cell width `w`.
    pub fn width(&self) -> u32 {
        self.width
    }

    /// LWE dimension `n`.
    pub fn lwe_dim(&self) -> u32 {
        self.lwe_dim
    }

    /// The plaintext bit-width `kappa`.
    pub fn kappa(&self) -> u32 {
        u32::from(self.kappa)
    }

    /// The matrix seed (the only seed on a wire, S5).
    pub fn matrix_seed(&self) -> &Seed {
        &self.matrix_seed
    }

    /// The hint, row-major `n × omega`.
    pub fn hint(&self) -> &[u32] {
        self.hint.as_slice()
    }

    fn omega(&self) -> Result<u32> {
        self.lanes
            .checked_mul(self.width)
            .ok_or(Error::invalid("lanes * width overflows u32"))
    }
}

impl core::fmt::Debug for LwePublic {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("LwePublic")
            .field("flavor", &self.flavor)
            .field("kappa", &self.kappa)
            .field("lwe_dim", &self.lwe_dim)
            .field("rows", &self.rows)
            .field("lanes", &self.lanes)
            .field("width", &self.width)
            .finish_non_exhaustive()
    }
}

/// `cpriv`: the (lazily expanded) public matrix `Aᵀ`, and the allocation ceiling for it.
pub struct LweClient {
    a: Option<PublicMatrix>,
    seed: [u8; 32],
    limits: Limits,
}

impl core::fmt::Debug for LweClient {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("LweClient")
            .field("a_resident", &self.a.is_some())
            .finish_non_exhaustive()
    }
}

/// `DB~`: the lifted database, row-major `rho × omega` `u32`, canonical or centered.
pub struct LweDb(pub(crate) Database);

impl core::fmt::Debug for LweDb {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        let s = self.0.shape();
        write!(f, "LweDb({} x {})", s.rows(), s.cols())
    }
}

/// `qu`: `b + Δ·u_row`, length `rho`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LweQuery(pub(crate) Query);

impl LweQuery {
    /// The `rho` entries.
    pub fn as_slice(&self) -> &[u32] {
        self.0.as_slice()
    }
}

/// `ans` (and the `Partial` of the additive family): `qu · D`, length `omega`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LweAnswer(pub(crate) engine::Answer);

impl LweAnswer {
    /// The `omega` entries.
    pub fn as_slice(&self) -> &[u32] {
        self.0.as_slice()
    }
}

/// `st`: the negated secret (wiped on drop, never printed) and the lane of the queried cell.
///
/// The state also carries the matrix seed of the instance it was made for (public, in-memory
/// only, never on a wire): `recover*` and `recover_sum` refuse a state of another instance, or one
/// out of order, with [`Error::Mismatch`] instead of returning noise (F-LWEB-10).
pub struct LweState {
    st: QueryState,
    lane: u32,
    seed: [u8; 32],
}

/// The offline half of a warm query (bench only), bound to the instance it was prepared for.
pub struct LwePrepared(PreparedQuery, [u8; 32]);

/// The state of a warm query (bench only).
pub struct LwePreparedState {
    st: PreparedState,
    lane: u32,
    seed: [u8; 32],
}

// The queried lane is `index mod L` of the secret cell, so no `Debug` prints it (F-SEC-07).
impl core::fmt::Debug for LweState {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("LweState")
            .field("st", &self.st)
            .finish_non_exhaustive()
    }
}

impl core::fmt::Debug for LwePrepared {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_tuple("LwePrepared").field(&self.0).finish()
    }
}

impl core::fmt::Debug for LwePreparedState {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("LwePreparedState")
            .field("st", &self.st)
            .finish_non_exhaustive()
    }
}

/// `Mismatch` unless a state (or prepared query) made for the instance with matrix seed `made_for`
/// is used with `pp`.
fn check_instance(pp: &LwePublic, made_for: &[u8; 32]) -> Result<()> {
    if made_for == pp.matrix_seed.as_bytes() {
        Ok(())
    } else {
        Err(Error::Mismatch {
            what: "query state belongs to another instance",
        })
    }
}

// ---------------------------------------------------------------------------------------------
// Trait impls
// ---------------------------------------------------------------------------------------------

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

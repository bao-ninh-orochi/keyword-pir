//! The constructors, parameters, Setup phases and recovery helpers of `LwePir`.

use super::*;
use crate::bounds;
use crate::engine::{self, PublicParams};
use crate::matrix::{self, Database, PublicMatrix};
use crate::parallel::MAX_SETUP_THREADS;
use crate::params::{Centering, LweParams, Shape};
use crate::scheme::{Frodo, LweScheme, Simple};
use crate::size;
use core::marker::PhantomData;
use keyword_pir_core::rand_core::CryptoRng;
use keyword_pir_core::{
    BuildCtx, CellMatrix, DbShape, Error, Limits, Log2Prob, MatrixShape, PirSetup, PlainSpace,
    Plan, Result, Seed, Sizes, Work,
};
use zeroize::Zeroizing;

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

    pub(super) fn check_space(&self, space: PlainSpace) -> Result<()> {
        if space == self.cfg.space {
            Ok(())
        } else {
            Err(Error::Mismatch {
                what: "plaintext space differs from the PIR's",
            })
        }
    }

    /// The analytic plan of an arrangement: one function for `plan`, `plan_for`, `plan_matrix`.
    pub(super) fn plan_shape(lwe_dim: u32, centering: Centering, m: MatrixShape) -> Result<Plan> {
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
            upload: 0,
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
    pub(super) fn sum_geometry(&self, shapes: &[DbShape]) -> Result<(Vec<u32>, u32)> {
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
    pub(super) fn engine_params(&self, pp: &LwePublic) -> Result<PublicParams<S>> {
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
    pub(super) fn shape_of(&self, pp: &LwePublic) -> MatrixShape {
        MatrixShape {
            rows: pp.rows,
            lanes: pp.lanes,
            width: pp.width,
            space: self.cfg.space,
        }
    }

    /// The `A` cache of `cpriv`, expanded on first use (limit-checked, ONR-005).
    pub(super) fn ensure_a<'a>(
        &self,
        pp: &LwePublic,
        c: &'a mut LweClient,
    ) -> Result<&'a PublicMatrix> {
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

    pub(super) fn check_db(&self, pp: &LwePublic, db: &LweDb) -> Result<()> {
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
    pub(super) fn lane_cells(pp: &LwePublic, lane: u32, y: &[u32]) -> Result<Vec<u16>> {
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
    pub(super) fn check_buffers(
        &self,
        limits: &Limits,
        rows: u32,
        lanes: u32,
        width: u32,
    ) -> Result<()> {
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
    pub(super) fn build(&self, matrix: CellMatrix, ctx: &mut BuildCtx) -> Result<PirSetup<Self>> {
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
    pub(super) fn check_group<'a>(&self, pps: &[&'a LwePublic]) -> Result<&'a LwePublic> {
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

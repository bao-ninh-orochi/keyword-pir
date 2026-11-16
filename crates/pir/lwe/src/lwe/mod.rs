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

use keyword_pir_core::{CellMatrix, Error, Limits, PlainSpace, Result, Seed};

use crate::engine::{self, PreparedQuery, PreparedState, Query, QueryState};
use crate::matrix::{Database, Hint, PublicMatrix};
use crate::params::Centering;
use crate::scheme::{ErrorDist, Frodo, LweScheme, Simple};

mod additive;
mod build;
mod index;
mod linear;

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

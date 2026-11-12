// PORTED-FROM: LanePIR crates/lanepir-lwe/src/pir.rs @ 13b6a5a4cc3f17970893baf998638be9bd0509ad (Apache-2.0)
// Changed: crate-private engine module (was `pir.rs`). `Limits` comes from core and is checked with
// `check_limit`; `setup_parallel` (the env-var wrapper) is deleted, `setup`/`setup_parallel_with_threads`
// stay as the golden-digest entry points and the tests' oracles (`#[cfg(test)]` with `Setup`; the
// blanket `allow(dead_code)` is gone, D82 (1)). `QueryState.neg_secret`,
// `PreparedQuery.c` and `PreparedState.c` are `Zeroizing`, with hand-written redacted `Debug`.
// `sample_public_half` is split into `sample_secret` + `public_half` (RNG order unchanged: secret
// first, then error). Adds `Answer::add_assign` and `recover_sum` (one `matvec_accumulate(y, H_j, -s_j)` per instance, independent secrets, D82 (2)).
// `answer_fast` (feature `fast-kernel`) is the threaded-row-block twin of `answer`.
// rand 0.10: `rand::CryptoRng` becomes `rand_core::CryptoRng`; tests import `rand_core::SeedableRng`.
// Review round 2026-11-12: `add_delta_query` is split into the pure `validate_query` (run before
// anything is sampled or written) and an infallible apply; `PublicParams::validate` and
// `check_hint_wire_words` bound the hint by `u32::MAX` words; the pre-rounding `y` in `recover` and
// `recover_sum` is `Zeroizing`; `setup*` pass `limits` to `compute_hint*`; `Setup`'s `Debug` is short
// (its buffers print shapes). The `answer_rows_per_pass` doc no longer claims benches record it.

// PORTED-FROM: IKPIR crates/ikpir-common/src/backend/{frodo,simple}/backend.rs @ fcfb2b5
// (Apache-2.0)
// Changed: unified into one engine generic over `S: LweScheme` instead of two near-duplicate
// backends; `sample_slot`'s `b = sᵀA + eᵀ` loop, `compute_c` (`c = sᵀH`), and `client_decode`'s
// negated-secret cold matvec are the ported arithmetic. `QueryVector` accepts an arbitrary
// vector (Dense/Sparse/Unit) rather than IKPIR's one-hot `row: u32`; `Recover` decodes all `ω`
// columns rather than one record's width; `prepare`/`query_prepared` are value-based (move
// `PreparedQuery` by value) rather than IKPIR's `VecDeque<PreparedSlot>` queue; centering is
// explicit via `Database`/`LweParams` rather than assumed canonical; there is no SimplePIR
// reshape (LanePIR chooses ρ, ω directly, so `reshape_dims`/`translate` do not apply).

//! Setup, Query, Answer, and Recover: the LA-PIR protocol (`prop:lin` and Fig. `fig:lwe`
//! of the CSF paper).
//!
//! # Purpose
//!
//! The engine every other module in this crate builds toward: `setup`
//! (and its bit-identical `setup_parallel_with_threads` twin) run the offline phase;
//! `query`/`prepare`+`query_prepared` build a query, cold or via
//! the offline/online split IKPIR's benches call "warm"; `answer` is
//! the one-kernel-call Answer the paper times; `recover`/
//! `recover_prepared` decode all `ω` columns of the answer.
//!
//! # Design / architecture
//!
//! - **Arbitrary query vectors (`prop:lin`).** Unlike a one-hot index PIR,
//!   `QueryVector` accepts `Dense`, `Sparse`, or `Unit` — the LA-PIR
//!   property any-lane placement (the Ribbon adapter) relies on: `qᵀD` for
//!   an arbitrary public `q`, not just `D[i]` for an index `i`.
//! - **Query lifting.** `Δ·q[i]` is `q[i] << (32 − κ)`
//!   (`arith::lift_p_to_q`); any representative of `q[i] mod p` gives the
//!   same product since `Δp = 2^32`, so a query vector is never centered
//!   — only `D` is (centering changes the noise `eᵀD`, not the
//!   query). `Dense` rejects an out-of-range entry rather than reducing
//!   it silently, since a different representative of the same residue
//!   class would silently change which value the caller thought they
//!   queried.
//! - **Recover reads all `ω` columns.** IKPIR's one-hot `client_decode`
//!   only ever needed one record's width; an LA-PIR client needs the
//!   whole vector `qᵀD mod p`, so `recover`/`recover_prepared` decode
//!   every column of `H`/`c`. The cold path mirrors IKPIR's
//!   `client_decode`: `matvec_accumulate(residual, H, −s)`, the
//!   negated-secret trick that turns `residual −= sᵀH` into one call of
//!   the same accumulate-into kernel `answer` uses (data-independent
//!   negation, exact mod `2³²`).
//! - **Offline/online split.** `prepare` samples `(s, e)`, computes
//!   `b0 = sᵀA + eᵀ` and `c = sᵀH`, then drops `s`; `query_prepared`
//!   moves `b0` (no copy) and adds `Δ·q`. This is IKPIR's "warm" bench
//!   path (`PreparedSlot`'s `b`/`c`), reshaped as a value passed by move
//!   rather than a queue, since this crate has no persistent client
//!   object to own a `VecDeque`.
//!
//! # Related files
//!
//! `kernel/matvec.rs` (the kernel every hot loop here calls exactly once),
//! `arith.rs` (`lift_p_to_q`, `round_q_to_p`), `matrix.rs`
//! (`PublicMatrix`, `Database`, `Hint`, `compute_hint*`), `scheme.rs`
//! (`LweScheme::sample_secret`/`sample_error`), `params.rs`
//! (`LweParams`, `Shape`, `check_limit`), `parallel.rs`.

use core::marker::PhantomData;

use crate::arith;
use crate::error::LweError;
use crate::kernel::matvec;
#[cfg(test)]
use crate::matrix;
use crate::matrix::{Database, Hint, PublicMatrix};
use crate::params::{LweParams, Seed, Shape, check_limit};
use crate::scheme::LweScheme;
use keyword_pir_core::Limits;
use zeroize::Zeroizing;

/// The hint `H` (`n·ω` words) travels as a leaf vector whose word count is a `u32`, so a hint of
/// more than `u32::MAX` words can be neither encoded nor decoded. This bound holds whatever the
/// caller's [`Limits`] allow.
///
/// # Errors
///
/// [`LweError::AllocationTooLarge`] if `n·ω > u32::MAX`.
pub fn check_hint_wire_words(lwe_dim: u32, cols: u32) -> Result<(), LweError> {
    let words = u64::from(lwe_dim) * u64::from(cols);
    if words > u64::from(u32::MAX) {
        return Err(LweError::AllocationTooLarge {
            what: "hint (n*omega) on the wire",
            words,
            max: u64::from(u32::MAX),
        });
    }
    Ok(())
}

/// Public parameters for one LA-PIR instance: the LWE parameters, the
/// matrix shape, and the public-matrix seed.
#[derive(Clone, Debug)]
pub struct PublicParams<S> {
    lwe: LweParams,
    shape: Shape,
    // The public-matrix seed, recorded with the instance. Nothing reads it back: production keeps the
    // seed in `LwePublic`, and the engine functions take `A` as an argument.
    #[allow(dead_code)]
    seed: Seed,
    _scheme: PhantomData<S>,
}

impl<S: LweScheme> PublicParams<S> {
    /// Build public parameters from already-validated `lwe`/`shape` and a
    /// public seed.
    pub fn new(lwe: LweParams, shape: Shape, seed: Seed) -> Self {
        Self {
            lwe,
            shape,
            seed,
            _scheme: PhantomData,
        }
    }

    /// Check the three allocation bounds every large buffer this
    /// instance can produce is subject to — `ρ·n` (the public matrix),
    /// `n·ω` (the hint), and `ρ·ω` (the database) — **before** any of
    /// them is allocated.
    ///
    /// The hint is also bounded by `u32::MAX` words whatever `limits` say:
    /// its wire form counts words in a `u32` (see [`check_hint_wire_words`]).
    ///
    /// # Errors
    ///
    /// [`LweError::AllocationTooLarge`] if any of the three products
    /// exceeds `limits`, or the hint exceeds `u32::MAX` words.
    pub fn validate(&self, limits: &Limits) -> Result<(), LweError> {
        let (rows, cols, n) = (self.shape.rows(), self.shape.cols(), self.lwe.lwe_dim());
        check_limit(
            limits,
            "public matrix (rho*n)",
            u64::from(rows) * u64::from(n),
        )?;
        check_limit(limits, "hint (n*omega)", u64::from(n) * u64::from(cols))?;
        check_hint_wire_words(n, cols)?;
        check_limit(
            limits,
            "database (rho*omega)",
            u64::from(rows) * u64::from(cols),
        )?;
        Ok(())
    }

    /// The LWE parameters (`n`, `κ`, centering).
    pub fn lwe(&self) -> LweParams {
        self.lwe
    }

    /// The matrix shape `(ρ, ω)`.
    pub fn shape(&self) -> Shape {
        self.shape
    }
}

/// Output of the offline phase: the public parameters, the database, the
/// expanded public matrix, and the hint.
///
/// `Debug` is short: the three buffers print their shapes only. Test-only: see [`setup`].
#[cfg(test)]
#[derive(Debug)]
pub struct Setup<S> {
    /// The public parameters (`n`, `κ`, `(ρ, ω)`, seed).
    pub params: PublicParams<S>,
    /// The database `D`, lifted per `params.lwe().centering()`.
    pub db: Database,
    /// The expanded public matrix `Aᵀ`.
    pub matrix: PublicMatrix,
    /// The hint `H = A·D`.
    pub hint: Hint,
}

/// Reference (single-threaded) Setup: expand `A` from `seed`, compute
/// `H = A·D`.
///
/// # Purpose
///
/// A test-only reference Setup pipeline (expand, then hint) that the golden digests of
/// `engine_tests/golden.rs` pin. Production `LwePir::build` runs the same phases
/// inline (`lift`, `expand`, `hint`) rather than calling this function. Returns `A`
/// so an in-process client can reuse it without a second expansion; a server drops it.
///
/// # Errors
///
/// Everything [`PublicParams::validate`] and [`matrix::compute_hint`] can
/// return — validated before any of the three buffers is allocated.
///
/// # Complexity
///
/// `Θ(ρ·n)` to expand `A`, `Θ(ρ·n·ω)` to compute `H`.
#[cfg(test)]
pub fn setup<S: LweScheme>(
    db: Database,
    seed: Seed,
    limits: &Limits,
) -> Result<Setup<S>, LweError> {
    let params = PublicParams::<S>::new(db.lwe(), db.shape(), seed);
    params.validate(limits)?;
    let matrix =
        matrix::expand_public_matrix(&seed, db.shape().rows(), db.lwe().lwe_dim(), limits)?;
    let hint = matrix::compute_hint(&matrix, &db, limits)?;
    Ok(Setup {
        params,
        db,
        matrix,
        hint,
    })
}

/// Bit-identical parallel twin of [`setup`] with an explicit worker count,
/// so a test can force the fan-out regardless of the machine's core count.
#[cfg(test)]
pub fn setup_parallel_with_threads<S: LweScheme>(
    db: Database,
    seed: Seed,
    limits: &Limits,
    threads: usize,
) -> Result<Setup<S>, LweError> {
    let params = PublicParams::<S>::new(db.lwe(), db.shape(), seed);
    params.validate(limits)?;
    let matrix = matrix::expand_public_matrix_parallel_with_threads(
        &seed,
        db.shape().rows(),
        db.lwe().lwe_dim(),
        limits,
        threads,
    )?;
    let hint = matrix::compute_hint_parallel_with_threads(&matrix, &db, limits, threads)?;
    Ok(Setup {
        params,
        db,
        matrix,
        hint,
    })
}

/// A query vector `q ∈ Z_p^ρ`, given three ways.
#[derive(Clone, Copy, Debug)]
pub enum QueryVector<'a> {
    /// One coefficient per row, dense: `entries.len()` must equal `ρ`
    /// exactly.
    Dense(&'a [u32]),
    /// Sparse `(row, coefficient)` pairs; a row named twice has its
    /// coefficients added.
    Sparse(&'a [(u32, u32)]),
    /// One-hot convenience: coefficient `1` at `row`, `0` elsewhere.
    Unit(u32),
}

/// A client query `qu = b + Δ·q`, length `ρ`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Query {
    qu: Vec<u32>,
}

impl Query {
    /// The flat `ρ`-length buffer.
    pub fn as_slice(&self) -> &[u32] {
        &self.qu
    }

    /// Build a `Query` from an already-computed buffer (server-side
    /// deserialization; length is validated by [`answer`], not here).
    pub fn from_vec(v: Vec<u32>) -> Self {
        Self { qu: v }
    }
}

/// A server answer `ans = qu · D`, length `ω`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Answer {
    ans: Vec<u32>,
}

impl Answer {
    /// The flat `ω`-length buffer.
    pub fn as_slice(&self) -> &[u32] {
        &self.ans
    }

    /// Build an `Answer` from an already-computed buffer (client-side
    /// deserialization; length is validated by `recover*`, not here).
    pub fn from_vec(v: Vec<u32>) -> Self {
        Self { ans: v }
    }

    /// Wrapping elementwise sum `self += other` (the `Agg` of a homomorphic
    /// reduction: partial answers of equal length add in `Z_q`).
    ///
    /// # Errors
    ///
    /// [`LweError::VectorLengthMismatch`] if the lengths differ.
    pub fn add_assign(&mut self, other: &Answer) -> Result<(), LweError> {
        if self.ans.len() != other.ans.len() {
            return Err(LweError::VectorLengthMismatch {
                what: "answer",
                expected: self.ans.len(),
                got: other.ans.len(),
            });
        }
        for (a, &b) in self.ans.iter_mut().zip(&other.ans) {
            *a = a.wrapping_add(b);
        }
        Ok(())
    }
}

/// Cold-query client state: the negated secret `−s`, ready for
/// [`recover`]'s negated-secret matvec.
///
/// The secret is wiped on drop and never printed.
pub struct QueryState {
    neg_secret: Zeroizing<Vec<u32>>,
}

impl core::fmt::Debug for QueryState {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "QueryState(n = {})", self.neg_secret.len())
    }
}

/// The offline half of the warm path: `b0 = sᵀA + eᵀ` (length `ρ`) and
/// `c = sᵀH` (length `ω`). `s` itself is not retained.
///
/// `c` depends on the secret, so it is wiped on drop and never printed.
pub struct PreparedQuery {
    b0: Vec<u32>,
    c: Zeroizing<Vec<u32>>,
}

impl core::fmt::Debug for PreparedQuery {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(
            f,
            "PreparedQuery(rho = {}, omega = {})",
            self.b0.len(),
            self.c.len()
        )
    }
}

/// Warm-query client state: `c = sᵀH`, ready for [`recover_prepared`].
///
/// `c` depends on the secret, so it is wiped on drop and never printed.
pub struct PreparedState {
    c: Zeroizing<Vec<u32>>,
}

impl core::fmt::Debug for PreparedState {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "PreparedState(omega = {})", self.c.len())
    }
}

/// A fresh LWE secret `s` of length `n`, drawn from `rng` (wiped on drop).
fn sample_secret<S: LweScheme, R: rand_core::CryptoRng + ?Sized>(
    n: usize,
    rng: &mut R,
) -> Zeroizing<Vec<u32>> {
    let mut secret = Zeroizing::new(vec![0u32; n]);
    S::sample_secret(rng, &mut secret);
    secret
}

/// `b = sᵀA + eᵀ` (length `params.shape().rows()`) for the given secret,
/// sampling a fresh error `e` from `rng`.
fn public_half<S: LweScheme, R: rand_core::CryptoRng + ?Sized>(
    params: &PublicParams<S>,
    a: &PublicMatrix,
    secret: &[u32],
    rng: &mut R,
) -> Vec<u32> {
    let n = params.lwe().lwe_dim() as usize;
    let rows = params.shape().rows() as usize;

    let mut b = vec![0u32; rows];
    S::sample_error(rng, &mut b);

    let a_t = a.as_slice();
    for (i, bi) in b.iter_mut().enumerate() {
        let row = &a_t[i * n..(i + 1) * n];
        let mut acc = *bi;
        for k in 0..n {
            acc = acc.wrapping_add(row[k].wrapping_mul(secret[k]));
        }
        *bi = acc;
    }
    b
}

/// Validate `q` against `rows = ρ` and the plaintext modulus `p`, without touching anything: the
/// check `query` and `query_prepared` run before they sample, consume or write.
fn validate_query(q: QueryVector<'_>, rows: usize, modulus: u32) -> Result<(), LweError> {
    let bound = u32::try_from(rows).unwrap_or(u32::MAX);
    match q {
        QueryVector::Dense(entries) => {
            if entries.len() != rows {
                return Err(LweError::VectorLengthMismatch {
                    what: "query",
                    expected: rows,
                    got: entries.len(),
                });
            }
            if let Some(&e) = entries.iter().find(|&&e| e >= modulus) {
                return Err(LweError::QueryCoefficientOutOfRange { value: e, modulus });
            }
        }
        QueryVector::Sparse(entries) => {
            for &(row, coeff) in entries {
                if row as usize >= rows {
                    return Err(LweError::IndexOutOfRange {
                        what: "row",
                        index: row,
                        bound,
                    });
                }
                if coeff >= modulus {
                    return Err(LweError::QueryCoefficientOutOfRange {
                        value: coeff,
                        modulus,
                    });
                }
            }
        }
        QueryVector::Unit(row) => {
            if row as usize >= rows {
                return Err(LweError::IndexOutOfRange {
                    what: "row",
                    index: row,
                    bound,
                });
            }
        }
    }
    Ok(())
}

/// Add `Δ·q` into `dst` (length `ρ`). `q` must have passed [`validate_query`] for `dst.len()`
/// rows; this step cannot fail.
fn add_delta_query(dst: &mut [u32], kappa: u32, q: QueryVector<'_>) {
    match q {
        QueryVector::Dense(entries) => {
            for (d, &e) in dst.iter_mut().zip(entries) {
                *d = d.wrapping_add(arith::lift_p_to_q(e, kappa));
            }
        }
        QueryVector::Sparse(entries) => {
            for &(row, coeff) in entries {
                let d = &mut dst[row as usize];
                *d = d.wrapping_add(arith::lift_p_to_q(coeff, kappa));
            }
        }
        QueryVector::Unit(row) => {
            let d = &mut dst[row as usize];
            *d = d.wrapping_add(arith::lift_p_to_q(1, kappa));
        }
    }
}

fn check_matrix_matches<S: LweScheme>(
    params: &PublicParams<S>,
    a: &PublicMatrix,
) -> Result<(), LweError> {
    if a.rows() != params.shape().rows() || a.lwe_dim() != params.lwe().lwe_dim() {
        return Err(LweError::ParamsMismatch {
            what: "public matrix does not match public parameters",
        });
    }
    Ok(())
}

fn check_hint_matches<S: LweScheme>(params: &PublicParams<S>, hint: &Hint) -> Result<(), LweError> {
    if hint.lwe_dim() != params.lwe().lwe_dim() || hint.cols() != params.shape().cols() {
        return Err(LweError::ParamsMismatch {
            what: "hint does not match public parameters",
        });
    }
    Ok(())
}

/// Cold query: sample `(s, e)`, build `b = sᵀA + eᵀ + Δ·qᵀ`.
///
/// # Errors
///
/// [`LweError::ParamsMismatch`] if `a` does not match `params`; the
/// [`QueryVector`] validation errors (out-of-range index or coefficient,
/// or a `Dense` vector of the wrong length).
///
/// # Complexity
///
/// `Θ(ρ·n)`.
pub fn query<S: LweScheme, R: rand_core::CryptoRng + ?Sized>(
    params: &PublicParams<S>,
    a: &PublicMatrix,
    q: QueryVector<'_>,
    rng: &mut R,
) -> Result<(Query, QueryState), LweError> {
    check_matrix_matches(params, a)?;
    // Validate before anything is sampled: a rejected `q` leaves `rng` untouched.
    validate_query(
        q,
        params.shape().rows() as usize,
        params.lwe().plaintext_modulus(),
    )?;
    let secret = sample_secret::<S, R>(params.lwe().lwe_dim() as usize, rng);
    let mut b = public_half(params, a, &secret, rng);
    add_delta_query(&mut b, params.lwe().plaintext_bits(), q);
    let neg_secret: Zeroizing<Vec<u32>> =
        Zeroizing::new(secret.iter().map(|s| s.wrapping_neg()).collect());
    Ok((Query { qu: b }, QueryState { neg_secret }))
}

/// Offline half of the warm path: sample `(s, e)`, compute `b0 = sᵀA +
/// eᵀ` and `c = sᵀH`, then drop `s`.
///
/// # Errors
///
/// [`LweError::ParamsMismatch`] if `a` or `hint` does not match `params`.
///
/// # Complexity
///
/// `Θ(ρ·n + n·ω)`.
pub fn prepare<S: LweScheme, R: rand_core::CryptoRng + ?Sized>(
    params: &PublicParams<S>,
    a: &PublicMatrix,
    hint: &Hint,
    rng: &mut R,
) -> Result<PreparedQuery, LweError> {
    check_matrix_matches(params, a)?;
    check_hint_matches(params, hint)?;
    let secret = sample_secret::<S, R>(params.lwe().lwe_dim() as usize, rng);
    let b0 = public_half(params, a, &secret, rng);
    let mut c = Zeroizing::new(vec![0u32; params.shape().cols() as usize]);
    matvec::matvec_accumulate(&mut c, hint.as_slice(), &secret);
    Ok(PreparedQuery { b0, c })
}

/// Online half of the warm path: `qu = b0 + Δ·q`, moving `b0` (no copy).
///
/// `q` is validated before `b0` is written; `prepared` is consumed either way (callers that want to
/// retry validate `q` themselves first, as `LwePir::query_prepared` does through `locate`).
///
/// # Errors
///
/// The [`QueryVector`] validation errors (out-of-range index or
/// coefficient, or a `Dense` vector of the wrong length).
///
/// # Complexity
///
/// `Θ(nnz(q))` for `Sparse`/`Unit`, `Θ(ρ)` for `Dense`.
pub fn query_prepared<S: LweScheme>(
    params: &PublicParams<S>,
    prepared: PreparedQuery,
    q: QueryVector<'_>,
) -> Result<(Query, PreparedState), LweError> {
    let PreparedQuery { mut b0, c } = prepared;
    if b0.len() != params.shape().rows() as usize {
        return Err(LweError::VectorLengthMismatch {
            what: "prepared query",
            expected: params.shape().rows() as usize,
            got: b0.len(),
        });
    }
    validate_query(q, b0.len(), params.lwe().plaintext_modulus())?;
    add_delta_query(&mut b0, params.lwe().plaintext_bits(), q);
    Ok((Query { qu: b0 }, PreparedState { c }))
}

/// `ans = qu · D`: one call of the Answer kernel, after the length check
/// — the function every Answer-time bench times.
///
/// # Errors
///
/// [`LweError::VectorLengthMismatch`] if `qu.len() != ρ`.
///
/// # Complexity
///
/// `Θ(ρ·ω)`.
pub fn answer(db: &Database, qu: &Query) -> Result<Answer, LweError> {
    let shape = db.shape();
    if qu.as_slice().len() != shape.rows() as usize {
        return Err(LweError::VectorLengthMismatch {
            what: "query",
            expected: shape.rows() as usize,
            got: qu.as_slice().len(),
        });
    }
    let mut ans = vec![0u32; shape.cols() as usize];
    matvec::matvec_accumulate(&mut ans, db.lifted_cells(), qu.as_slice());
    Ok(Answer { ans })
}

/// [`answer`] on the fast profile: the same product over `threads` row blocks
/// (bit-equal to [`answer`]).
///
/// # Errors
///
/// [`LweError::VectorLengthMismatch`] if `qu.len() != ρ`.
#[cfg(feature = "fast-kernel")]
pub fn answer_fast(db: &Database, qu: &Query, threads: usize) -> Result<Answer, LweError> {
    let shape = db.shape();
    if qu.as_slice().len() != shape.rows() as usize {
        return Err(LweError::VectorLengthMismatch {
            what: "query",
            expected: shape.rows() as usize,
            got: qu.as_slice().len(),
        });
    }
    let mut ans = vec![0u32; shape.cols() as usize];
    crate::kernel::fast::matvec_accumulate_threaded(
        &mut ans,
        db.lifted_cells(),
        qu.as_slice(),
        threads,
    );
    Ok(Answer { ans })
}

/// Cold recover of all `ω` columns: `y = ans`, then
/// `matvec_accumulate(y, H, −s)` (IKPIR's negated-secret trick — exact
/// mod `2³²`, data-independent), then round each entry.
///
/// # Errors
///
/// [`LweError::VectorLengthMismatch`] if `ans`/`st` do not have the
/// expected length, or [`LweError::ParamsMismatch`] if `hint` does not
/// match `params`.
///
/// # Complexity
///
/// `Θ(n·ω)`.
pub fn recover<S: LweScheme>(
    params: &PublicParams<S>,
    hint: &Hint,
    st: &QueryState,
    ans: &Answer,
) -> Result<Vec<u32>, LweError> {
    check_hint_matches(params, hint)?;
    let cols = params.shape().cols() as usize;
    if ans.as_slice().len() != cols {
        return Err(LweError::VectorLengthMismatch {
            what: "answer",
            expected: cols,
            got: ans.as_slice().len(),
        });
    }
    let n = params.lwe().lwe_dim() as usize;
    if st.neg_secret.len() != n {
        return Err(LweError::VectorLengthMismatch {
            what: "query state",
            expected: n,
            got: st.neg_secret.len(),
        });
    }
    // `y = ans − sᵀH` (before rounding) with the public answer reveals `sᵀH`: wipe it on drop.
    let mut y = Zeroizing::new(ans.as_slice().to_vec());
    matvec::matvec_accumulate(&mut y, hint.as_slice(), &st.neg_secret);
    let kappa = params.lwe().plaintext_bits();
    Ok(y.iter().map(|&v| arith::round_q_to_p(v, kappa)).collect())
}

/// Recover of the SUM of `d` answers: `y = ans`, then one
/// `matvec_accumulate(y, H_j, −s_j)` per instance `j` (independent secrets and
/// independent hints), then round each entry.
///
/// All instances share `(n, ω, κ)`; the caller (`lwe.rs`) checks that.
///
/// # Errors
///
/// [`LweError::VectorLengthMismatch`] if the answer or a state has the wrong
/// length, or [`LweError::ParamsMismatch`] if a hint does not match its
/// parameters or the slices differ in length.
///
/// # Complexity
///
/// `Θ(d·n·ω)`.
pub fn recover_sum<S: LweScheme>(
    params: &[&PublicParams<S>],
    hints: &[&Hint],
    states: &[&QueryState],
    ans: &Answer,
) -> Result<Vec<u32>, LweError> {
    if params.is_empty() || params.len() != hints.len() || params.len() != states.len() {
        return Err(LweError::ParamsMismatch {
            what: "recover_sum needs equally many parameters, hints and states",
        });
    }
    let cols = params[0].shape().cols() as usize;
    if ans.as_slice().len() != cols {
        return Err(LweError::VectorLengthMismatch {
            what: "answer",
            expected: cols,
            got: ans.as_slice().len(),
        });
    }
    let mut y = Zeroizing::new(ans.as_slice().to_vec());
    for ((p, h), st) in params.iter().zip(hints).zip(states) {
        check_hint_matches(p, h)?;
        if p.shape().cols() as usize != cols {
            return Err(LweError::ParamsMismatch {
                what: "instances differ in width",
            });
        }
        let n = p.lwe().lwe_dim() as usize;
        if st.neg_secret.len() != n {
            return Err(LweError::VectorLengthMismatch {
                what: "query state",
                expected: n,
                got: st.neg_secret.len(),
            });
        }
        matvec::matvec_accumulate(&mut y, h.as_slice(), &st.neg_secret);
    }
    let kappa = params[0].lwe().plaintext_bits();
    Ok(y.iter().map(|&v| arith::round_q_to_p(v, kappa)).collect())
}

/// Warm recover of all `ω` columns: `round(ans − c)`.
///
/// # Errors
///
/// [`LweError::VectorLengthMismatch`] if `ans`/`st` do not have length
/// `ω`.
///
/// # Complexity
///
/// `Θ(ω)`.
pub fn recover_prepared<S: LweScheme>(
    params: &PublicParams<S>,
    st: &PreparedState,
    ans: &Answer,
) -> Result<Vec<u32>, LweError> {
    let cols = params.shape().cols() as usize;
    if ans.as_slice().len() != cols {
        return Err(LweError::VectorLengthMismatch {
            what: "answer",
            expected: cols,
            got: ans.as_slice().len(),
        });
    }
    if st.c.len() != cols {
        return Err(LweError::VectorLengthMismatch {
            what: "prepared state",
            expected: cols,
            got: st.c.len(),
        });
    }
    let kappa = params.lwe().plaintext_bits();
    Ok(ans
        .as_slice()
        .iter()
        .zip(st.c.iter())
        .map(|(&a, &c)| arith::round_q_to_p(a.wrapping_sub(c), kappa))
        .collect())
}

/// The register-blocking factor `answer`'s Answer-kernel call selects
/// for a given `ω` (accumulator width; `pp.lanes() * pp.width()` for a
/// `LwePublic`). The tables differ per architecture, so a bench that
/// reports a GB/s number should record this next to it to make the
/// number traceable to a dispatch arm; the library itself records nothing.
pub fn answer_rows_per_pass(width: usize) -> usize {
    matvec::matvec_rows_per_pass(width)
}

#[cfg(test)]
mod tests {
    //! Round-trip tests exercising every path this module exposes,
    //! independent of `engine_tests/lemma_1.rs`'s broader coverage: this module's
    //! own tests pin the plumbing (params/hint mismatch rejection, vector
    //! length checks, cold vs warm agreement) at small, fast shapes.

    use super::*;
    use crate::params::Centering;
    use crate::scheme::{Frodo, Simple};
    use rand_chacha::ChaCha20Rng;
    use rand_core::SeedableRng;

    fn make_db<S: LweScheme>(rows: u32, cols: u32, kappa: u32) -> Database {
        let lwe = LweParams::from_bits(64, kappa, S::DEFAULT_CENTERING).unwrap();
        let shape = Shape::new(rows, cols).unwrap();
        let p = lwe.plaintext_modulus();
        let cells: Vec<u32> = (0..u64::from(rows) * u64::from(cols))
            .map(|i| ((i.wrapping_mul(97)) % u64::from(p)) as u32)
            .collect();
        Database::from_zp(shape, lwe, cells, &Limits::DEFAULT).unwrap()
    }

    fn cold_roundtrip<S: LweScheme>() {
        let db = make_db::<S>(20, 13, 8);
        let seed = [0x9Cu8; 32];
        let setup = setup::<S>(db, seed, &Limits::DEFAULT).unwrap();
        let mut rng = ChaCha20Rng::from_seed([0x01u8; 32]);
        let q = vec![
            3u32, 7, 0, 200, 1, 0, 0, 0, 0, 0, 0, 0, 5, 9, 0, 0, 0, 0, 0, 250,
        ];
        let (qu, st) = query(
            &setup.params,
            &setup.matrix,
            QueryVector::Dense(&q),
            &mut rng,
        )
        .unwrap();
        let ans = answer(&setup.db, &qu).unwrap();
        let recovered = recover(&setup.params, &setup.hint, &st, &ans).unwrap();

        let expected = expected_qt_d(&setup.db, &q);
        assert_eq!(recovered, expected);
    }

    /// The noise vector `eᵀD` of a warm query, read off the ciphertext: `ans − c − Δ·qᵀD` (all mod
    /// `2³²`), where `c = sᵀH` is the warm state and `qᵀD` is computed from the lifted cells.
    fn noise_of(setup: &Setup<Frodo>, rng_seed: u8, row: u32, kappa: u32) -> Vec<u32> {
        let mut rng = ChaCha20Rng::from_seed([rng_seed; 32]);
        let prepared = prepare(&setup.params, &setup.matrix, &setup.hint, &mut rng).unwrap();
        let c = prepared.c.clone();
        let (qu, _st) = query_prepared(&setup.params, prepared, QueryVector::Unit(row)).unwrap();
        let ans = answer(&setup.db, &qu).unwrap();
        let cols = setup.params.shape().cols() as usize;
        let delta = 1u32 << (32 - kappa);
        (0..cols)
            .map(|j| {
                let qd = setup.db.lifted_cells()[row as usize * cols + j];
                ans.as_slice()[j]
                    .wrapping_sub(c[j])
                    .wrapping_sub(delta.wrapping_mul(qd))
            })
            .collect()
    }

    /// F-LWEB-15: the noise vector `eᵀD` does not depend on `q`. Two warm queries drawn from the same
    /// RNG seed share `(s, e)`; their noise vectors, read off the answers as `ans − c − Δ·qᵀD`, are
    /// equal, nonzero (the claim is not vacuous) and far below `Δ/2`. (The ciphertext-level
    /// `engine_tests::lemma_1::noise_event_does_not_depend_on_q` checks the query difference only.)
    #[test]
    fn noise_term_is_independent_of_q() {
        let kappa = 9;
        let db = make_db::<Frodo>(16, 9, kappa);
        let setup = setup::<Frodo>(db, [0xD3u8; 32], &Limits::DEFAULT).unwrap();
        let n1 = noise_of(&setup, 0x44, 2, kappa);
        let n2 = noise_of(&setup, 0x44, 11, kappa);
        assert_eq!(n1, n2, "the noise does not depend on the queried row");
        assert!(n1.iter().any(|&v| v != 0), "eᵀD is nonzero at this shape");
        let half_delta = 1i64 << (31 - kappa);
        assert!(
            n1.iter().all(|&v| i64::from(v as i32).abs() < half_delta),
            "decoding margin"
        );
        // A different (s, e) gives a different noise vector.
        assert_ne!(n1, noise_of(&setup, 0x45, 2, kappa));
    }

    fn warm_roundtrip<S: LweScheme>() {
        let db = make_db::<S>(20, 13, 8);
        let seed = [0x9Du8; 32];
        let setup = setup::<S>(db, seed, &Limits::DEFAULT).unwrap();
        let mut rng = ChaCha20Rng::from_seed([0x02u8; 32]);
        let prepared = prepare(&setup.params, &setup.matrix, &setup.hint, &mut rng).unwrap();
        let q = QueryVector::Unit(5);
        let (qu, st) = query_prepared(&setup.params, prepared, q).unwrap();
        let ans = answer(&setup.db, &qu).unwrap();
        let recovered = recover_prepared(&setup.params, &st, &ans).unwrap();

        let row5 = expected_row(&setup.db, 5);
        assert_eq!(recovered, row5);
    }

    /// Canonical `qᵀD mod p` for a dense query, computed directly from
    /// the database's own `zp_cell` (independent of `matvec`/centering
    /// internals).
    fn expected_qt_d(db: &Database, q: &[u32]) -> Vec<u32> {
        let shape = db.shape();
        let p = u64::from(db.lwe().plaintext_modulus());
        (0..shape.cols())
            .map(|col| {
                let mut acc = 0u64;
                for row in 0..shape.rows() {
                    acc += u64::from(q[row as usize]) * u64::from(db.zp_cell(row, col).unwrap());
                }
                (acc % p) as u32
            })
            .collect()
    }

    fn expected_row(db: &Database, row: u32) -> Vec<u32> {
        (0..db.shape().cols())
            .map(|col| db.zp_cell(row, col).unwrap())
            .collect()
    }

    #[test]
    fn cold_roundtrip_simple() {
        cold_roundtrip::<Simple>();
    }

    #[test]
    fn cold_roundtrip_frodo() {
        cold_roundtrip::<Frodo>();
    }

    #[test]
    fn warm_roundtrip_simple() {
        warm_roundtrip::<Simple>();
    }

    #[test]
    fn warm_roundtrip_frodo() {
        warm_roundtrip::<Frodo>();
    }

    #[test]
    fn cold_and_warm_agree_on_the_same_query() {
        let db = make_db::<Simple>(16, 9, 9);
        let seed = [0x9Eu8; 32];
        let setup = setup::<Simple>(db, seed, &Limits::DEFAULT).unwrap();

        let mut rng_cold = ChaCha20Rng::from_seed([0x10u8; 32]);
        let (qu_cold, st_cold) = query(
            &setup.params,
            &setup.matrix,
            QueryVector::Unit(4),
            &mut rng_cold,
        )
        .unwrap();
        let ans_cold = answer(&setup.db, &qu_cold).unwrap();
        let recovered_cold = recover(&setup.params, &setup.hint, &st_cold, &ans_cold).unwrap();

        let mut rng_warm = ChaCha20Rng::from_seed([0x20u8; 32]);
        let prepared = prepare(&setup.params, &setup.matrix, &setup.hint, &mut rng_warm).unwrap();
        let (qu_warm, st_warm) =
            query_prepared(&setup.params, prepared, QueryVector::Unit(4)).unwrap();
        let ans_warm = answer(&setup.db, &qu_warm).unwrap();
        let recovered_warm = recover_prepared(&setup.params, &st_warm, &ans_warm).unwrap();

        assert_eq!(recovered_cold, recovered_warm);
        assert_eq!(recovered_cold, expected_row(&setup.db, 4));
    }

    #[test]
    fn answer_rejects_query_length_mismatch() {
        let db = make_db::<Frodo>(10, 4, 8);
        let qu = Query::from_vec(vec![0u32; 9]);
        let err = answer(&db, &qu).unwrap_err();
        assert_eq!(
            err,
            LweError::VectorLengthMismatch {
                what: "query",
                expected: 10,
                got: 9
            }
        );
    }

    #[test]
    fn dense_query_rejects_wrong_length() {
        let db = make_db::<Frodo>(10, 4, 8);
        let setup = setup::<Frodo>(db, [0x30u8; 32], &Limits::DEFAULT).unwrap();
        let mut rng = ChaCha20Rng::from_seed([0x31u8; 32]);
        let err = query(
            &setup.params,
            &setup.matrix,
            QueryVector::Dense(&[0u32; 3]),
            &mut rng,
        )
        .unwrap_err();
        assert_eq!(
            err,
            LweError::VectorLengthMismatch {
                what: "query",
                expected: 10,
                got: 3
            }
        );
    }

    #[test]
    fn dense_query_rejects_out_of_range_entry() {
        let db = make_db::<Frodo>(2, 4, 8);
        let setup = setup::<Frodo>(db, [0x32u8; 32], &Limits::DEFAULT).unwrap();
        let mut rng = ChaCha20Rng::from_seed([0x33u8; 32]);
        let err = query(
            &setup.params,
            &setup.matrix,
            QueryVector::Dense(&[0u32, 256]),
            &mut rng,
        )
        .unwrap_err();
        assert_eq!(
            err,
            LweError::QueryCoefficientOutOfRange {
                value: 256,
                modulus: 256
            }
        );
    }

    #[test]
    fn sparse_query_rejects_row_out_of_range() {
        let db = make_db::<Frodo>(4, 4, 8);
        let setup = setup::<Frodo>(db, [0x34u8; 32], &Limits::DEFAULT).unwrap();
        let mut rng = ChaCha20Rng::from_seed([0x35u8; 32]);
        let err = query(
            &setup.params,
            &setup.matrix,
            QueryVector::Sparse(&[(9, 1)]),
            &mut rng,
        )
        .unwrap_err();
        assert_eq!(
            err,
            LweError::IndexOutOfRange {
                what: "row",
                index: 9,
                bound: 4
            }
        );
    }

    #[test]
    fn unit_query_rejects_row_out_of_range() {
        let db = make_db::<Frodo>(4, 4, 8);
        let setup = setup::<Frodo>(db, [0x36u8; 32], &Limits::DEFAULT).unwrap();
        let mut rng = ChaCha20Rng::from_seed([0x37u8; 32]);
        let err = query(&setup.params, &setup.matrix, QueryVector::Unit(4), &mut rng).unwrap_err();
        assert_eq!(
            err,
            LweError::IndexOutOfRange {
                what: "row",
                index: 4,
                bound: 4
            }
        );
    }

    #[test]
    fn sparse_duplicate_rows_add() {
        let db = make_db::<Frodo>(4, 3, 8);
        let setup = setup::<Frodo>(db, [0x38u8; 32], &Limits::DEFAULT).unwrap();
        let mut rng = ChaCha20Rng::from_seed([0x39u8; 32]);
        // Two entries at row 0 summing to 5, plus a unit at row 1: same
        // recovered vector as Dense([5, 1, 0, 0]).
        let (qu_sparse, st_sparse) = query(
            &setup.params,
            &setup.matrix,
            QueryVector::Sparse(&[(0, 2), (0, 3), (1, 1)]),
            &mut rng,
        )
        .unwrap();
        let ans_sparse = answer(&setup.db, &qu_sparse).unwrap();
        let recovered_sparse =
            recover(&setup.params, &setup.hint, &st_sparse, &ans_sparse).unwrap();

        assert_eq!(recovered_sparse, expected_qt_d(&setup.db, &[5, 1, 0, 0]));
    }

    #[test]
    fn recover_rejects_answer_length_mismatch() {
        let db = make_db::<Frodo>(4, 6, 8);
        let setup = setup::<Frodo>(db, [0x3Au8; 32], &Limits::DEFAULT).unwrap();
        let mut rng = ChaCha20Rng::from_seed([0x3Bu8; 32]);
        let (_, st) = query(&setup.params, &setup.matrix, QueryVector::Unit(0), &mut rng).unwrap();
        let bad_ans = Answer::from_vec(vec![0u32; 5]);
        let err = recover(&setup.params, &setup.hint, &st, &bad_ans).unwrap_err();
        assert_eq!(
            err,
            LweError::VectorLengthMismatch {
                what: "answer",
                expected: 6,
                got: 5
            }
        );
    }

    #[test]
    fn recover_prepared_rejects_answer_length_mismatch() {
        let db = make_db::<Frodo>(4, 6, 8);
        let setup = setup::<Frodo>(db, [0x3Cu8; 32], &Limits::DEFAULT).unwrap();
        let mut rng = ChaCha20Rng::from_seed([0x3Du8; 32]);
        let prepared = prepare(&setup.params, &setup.matrix, &setup.hint, &mut rng).unwrap();
        let (_, st) = query_prepared(&setup.params, prepared, QueryVector::Unit(0)).unwrap();
        let bad_ans = Answer::from_vec(vec![0u32; 2]);
        let err = recover_prepared(&setup.params, &st, &bad_ans).unwrap_err();
        assert_eq!(
            err,
            LweError::VectorLengthMismatch {
                what: "answer",
                expected: 6,
                got: 2
            }
        );
    }

    #[test]
    fn query_rejects_matrix_mismatch() {
        let db = make_db::<Frodo>(4, 4, 8);
        let setup = setup::<Frodo>(db, [0x3Eu8; 32], &Limits::DEFAULT).unwrap();
        let other = matrix::expand_public_matrix(&[0xFFu8; 32], 4, 32, &Limits::DEFAULT).unwrap();
        let mut rng = ChaCha20Rng::from_seed([0x3Fu8; 32]);
        let err = query(&setup.params, &other, QueryVector::Unit(0), &mut rng).unwrap_err();
        assert_eq!(
            err,
            LweError::ParamsMismatch {
                what: "public matrix does not match public parameters"
            }
        );
    }

    #[test]
    fn prepare_rejects_hint_mismatch() {
        let db_a = make_db::<Frodo>(4, 4, 8);
        let setup_a = setup::<Frodo>(db_a, [0x40u8; 32], &Limits::DEFAULT).unwrap();
        let db_b = make_db::<Frodo>(4, 9, 8);
        let setup_b = setup::<Frodo>(db_b, [0x41u8; 32], &Limits::DEFAULT).unwrap();
        let mut rng = ChaCha20Rng::from_seed([0x42u8; 32]);
        let err = prepare(&setup_a.params, &setup_a.matrix, &setup_b.hint, &mut rng).unwrap_err();
        assert_eq!(
            err,
            LweError::ParamsMismatch {
                what: "hint does not match public parameters"
            }
        );
    }

    /// `answer` is exactly one `matvec_accumulate` call after the length
    /// check: pinned by agreement with a from-scratch naive `qᵀD`
    /// computed without going through `matvec` at all.
    #[test]
    fn answer_matches_naive_matvec() {
        let db = make_db::<Frodo>(7, 5, 8);
        let q: Vec<u32> = vec![1, 2, 3, 4, 5, 6, 7];
        let qu = Query::from_vec(q.clone());
        let got = answer(&db, &qu).unwrap();

        let cols = db.shape().cols() as usize;
        let mut naive = vec![0u32; cols];
        let cells = db.lifted_cells();
        for (i, &qi) in q.iter().enumerate() {
            let row = &cells[i * cols..(i + 1) * cols];
            for (n, &cell) in naive.iter_mut().zip(row) {
                *n = n.wrapping_add(qi.wrapping_mul(cell));
            }
        }
        assert_eq!(got.as_slice(), naive.as_slice());
    }

    /// Setup validates the allocation bound before allocating: a tiny
    /// `Limits` rejects an otherwise-valid database.
    #[test]
    fn setup_rejects_over_limit_before_allocating() {
        let db = make_db::<Frodo>(1000, 1000, 8);
        let tiny = Limits {
            max_buffer_words: 10,
        };
        let err = setup::<Frodo>(db, [0x50u8; 32], &tiny).unwrap_err();
        assert!(
            matches!(err, LweError::AllocationTooLarge { .. }),
            "got {err:?}"
        );
    }

    #[test]
    fn setup_parallel_matches_reference() {
        let db_ref = make_db::<Simple>(64, 300, 9);
        let db_par = make_db::<Simple>(64, 300, 9);
        let seed = [0x60u8; 32];
        let reference = setup::<Simple>(db_ref, seed, &Limits::DEFAULT).unwrap();
        let parallel_setup =
            setup_parallel_with_threads::<Simple>(db_par, seed, &Limits::DEFAULT, 4).unwrap();
        assert_eq!(
            reference.matrix.as_slice(),
            parallel_setup.matrix.as_slice()
        );
        assert_eq!(reference.hint.as_slice(), parallel_setup.hint.as_slice());
    }

    #[test]
    fn centering_is_transparent_to_recover() {
        // Same logical database contents, one Centered (Simple defaults)
        // and one forced Canonical, must recover the same qT*D mod p.
        let lwe_centered = LweParams::from_bits(32, 9, Centering::Centered).unwrap();
        let lwe_canonical = LweParams::from_bits(32, 9, Centering::Canonical).unwrap();
        let shape = Shape::new(6, 4).unwrap();
        let p = lwe_centered.plaintext_modulus();
        let cells: Vec<u32> = (0..24).map(|i| (i * 37) % p).collect();

        let db_centered =
            Database::from_zp(shape, lwe_centered, cells.clone(), &Limits::DEFAULT).unwrap();
        let db_canonical =
            Database::from_zp(shape, lwe_canonical, cells, &Limits::DEFAULT).unwrap();

        let seed = [0x70u8; 32];
        // Build Setup by hand (mixed centering is not expressible through
        // one LweScheme), reusing the same seed for both so A is identical.
        let a = matrix::expand_public_matrix(&seed, 6, 32, &Limits::DEFAULT).unwrap();
        let hint_centered = matrix::compute_hint(&a, &db_centered, &Limits::DEFAULT).unwrap();
        let hint_canonical = matrix::compute_hint(&a, &db_canonical, &Limits::DEFAULT).unwrap();

        let params_centered = PublicParams::<Frodo>::new(lwe_centered, shape, seed);
        let params_canonical = PublicParams::<Frodo>::new(lwe_canonical, shape, seed);

        let mut rng1 = ChaCha20Rng::from_seed([0x71u8; 32]);
        let (qu1, st1) = query(&params_centered, &a, QueryVector::Unit(2), &mut rng1).unwrap();
        let ans1 = answer(&db_centered, &qu1).unwrap();
        let recovered1 = recover(&params_centered, &hint_centered, &st1, &ans1).unwrap();

        let mut rng2 = ChaCha20Rng::from_seed([0x72u8; 32]);
        let (qu2, st2) = query(&params_canonical, &a, QueryVector::Unit(2), &mut rng2).unwrap();
        let ans2 = answer(&db_canonical, &qu2).unwrap();
        let recovered2 = recover(&params_canonical, &hint_canonical, &st2, &ans2).unwrap();

        assert_eq!(recovered1, recovered2);
        assert_eq!(recovered1, expected_row(&db_canonical, 2));
    }
}

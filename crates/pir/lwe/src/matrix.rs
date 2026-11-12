// PORTED-FROM: LanePIR crates/lanepir-lwe/src/matrix.rs @ 13b6a5a4cc3f17970893baf998638be9bd0509ad (Apache-2.0)
// Changed: adds `Database::lift(CellMatrix, LweParams, &Limits)` (one fused u16 -> u32 pass,
// centering included); `Database::from_zp` is now `#[cfg(test)]` and keeps its body. `Limits` is
// core's and is checked with `check_limit`. The env-var wrappers `expand_public_matrix_parallel`
// and `compute_hint_parallel` are deleted (`*_with_threads` stay and take the count from the
// caller). Two tests added: `lift_equals_from_zp` and `lift_rejects_kappa_mismatch_and_over_limit`.
// FrodoPIR's default is centered (D116; LanePIR: canonical): `canonical_database_keeps_cells_unchanged_for_frodo`
// becomes `canonical_database_keeps_cells_unchanged` with an explicit `Centering::Canonical`, and
// `centered_database_stores_negatives_for_frodo` is added; the `Database` doc says both flavors center.
// Review round 2026-11-12: `lift` checks every cell against `p` in release builds too (the OR of
// all cells, one pass; `CellOutOfRange`); `compute_hint*` take a `&Limits` and check `n·ω` before
// allocating; `Database`, `PublicMatrix` and `Hint` have a short hand-written `Debug`. `Database::zp_cell`
// and `into_zp` are `#[cfg(test)]` like `from_zp`; `expand_public_matrix_parallel_with_threads` is `pub(crate)`.

// PORTED-FROM: IKPIR crates/ikpir-common/src/backend/frodo/backend.rs @ fcfb2b5 (Apache-2.0)
// Changed: only `compute_hint`/`compute_hint_parallel` are ported (the FrodoPIR and SimplePIR
// versions coincide once SimplePIR's internal reshape is removed — LanePIR chooses its own ρ, ω
// directly, so there is no reshape to translate through). The loop is
// otherwise the same i, k, j accumulation order, column-tiled identically for the parallel twin
// (bit-identical output, tested in tests/parallel_equivalence.rs). Row-major `H` is kept. The
// public-matrix sampling this file's `expand_public_matrix*` wraps is `sampler::
// sample_public_matrix(+_parallel_with_threads)`, itself ported into `sampler.rs`.

//! `PublicMatrix` (`Aᵀ`), `Database` (the lifted `D`), `Hint` (`H = A·D`),
//! and hint computation (`prop:lin` and Fig. `fig:lwe` of the CSF paper).
//!
//! # Purpose
//!
//! The three matrices the `prop:lin` construction is built from:
//! `PublicMatrix` (`Aᵀ`, expanded deterministically from a seed),
//! `Database` (the lifted `D`, canonical or centered per `Centering`),
//! and `Hint` (`H = A·D`, computed once at Setup and shipped to every
//! client). `compute_hint`/`compute_hint_parallel` are the reference
//! and bit-identical parallel implementations of `H`'s Setup-time matvec.
//!
//! # Design / architecture
//!
//! - **Reference loop order.** `compute_hint` runs IKPIR's loop
//!   nest — row `r` of `D`, then `k < n`, then column `j` — so the timed
//!   reference Setup stays methodologically comparable to the baselines'
//!   reported rebuild costs (RisePIR's and the other rebuild-time
//!   comparisons the paper's evaluation draws). `compute_hint_parallel`
//!   tiles the `n` dimension into disjoint row-bands of `H` and runs the
//!   same `(r, k, j)` accumulation order within each band: `u32` wrapping
//!   addition is associative and commutative, so the two are
//!   bit-identical regardless of how the `k`-dimension is partitioned
//!   (pinned in `engine_tests/parallel_equivalence.rs`).
//! - **No reshape.** Unlike IKPIR's `SimplePirBackend`, this crate never
//!   reshapes `(n_rows, row_width)` into a near-square matrix — `ρ` and
//!   `ω` are exactly the shape the caller (`lwe.rs`, or a test)
//!   chose, so `compute_hint`'s FrodoPIR- and SimplePIR-shaped IKPIR
//!   originals collapse into the one function here.
//! - **`Database` is built by one fused pass.** `Database::lift` reads the
//!   `u16` cells of a `CellMatrix`, validates each (`c < p`) and writes the lifted
//!   `u32` cell (centered or canonical) into a fresh buffer. `Database::from_zp`
//!   is the test-only constructor that takes a `Vec<u32>` and lifts it in place.
//! - **`PublicMatrix` is deliberately not `Clone`.** Every "extra" copy
//!   of `A` must be an explicit `expand_public_matrix` call, so
//!   accidental duplication of a multi-gigabyte buffer is impossible
//!   (mirrors IKPIR's `FrodoHintMaterial`/`SimpleHintMaterial`).
//!
//! # Related files
//!
//! `sampler.rs` (the ChaCha20 expansion `expand_public_matrix*` wraps),
//! `parallel.rs` (the fan-out `compute_hint_parallel*` uses), `params.rs`
//! (`Shape`, `LweParams`, `Limits`, `Centering`), `engine.rs` (`setup`/
//! `setup_parallel_with_threads` call both `expand_public_matrix*` and
//! `compute_hint*`; `answer`/`prepare`/`recover*` read `Database`/`Hint`
//! through the Answer kernel).

use crate::arith;
use crate::error::LweError;
use crate::parallel;
use crate::params::{Centering, LweParams, MAX_LWE_DIM, Seed, Shape, check_limit};
use crate::sampler;
use keyword_pir_core::{CellMatrix, Limits};

/// The public LWE matrix `Aᵀ`, row-major `ρ × n` (row `r` is the `r`-th
/// row of `Aᵀ`, i.e. column `r` of `A`).
///
/// # Purpose
///
/// Expanded deterministically from a public seed by [`expand_public_matrix`]
/// (or its parallel twin); consumed by [`compute_hint`] (`H = A·D`) and by
/// `pir::query`/`pir::prepare` (`b = sᵀA + eᵀ`).
///
/// Deliberately not `Clone`: every extra copy must be an explicit
/// `expand_public_matrix*` call.
pub struct PublicMatrix {
    a_t: Vec<u32>,
    rows: u32,
    lwe_dim: u32,
}

/// Shape only: the buffer holds up to 2^31 words.
impl core::fmt::Debug for PublicMatrix {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "PublicMatrix({} x {})", self.rows, self.lwe_dim)
    }
}

impl PublicMatrix {
    /// Row count `ρ`.
    pub fn rows(&self) -> u32 {
        self.rows
    }

    /// LWE dimension `n`.
    pub fn lwe_dim(&self) -> u32 {
        self.lwe_dim
    }

    /// The flat row-major `ρ × n` buffer.
    pub fn as_slice(&self) -> &[u32] {
        &self.a_t
    }
}

fn check_matrix_dims(rows: u32, lwe_dim: u32, limits: &Limits) -> Result<(), LweError> {
    if rows == 0 {
        return Err(LweError::ZeroDimension { what: "rows" });
    }
    if lwe_dim == 0 {
        return Err(LweError::ZeroLweDim);
    }
    if lwe_dim > MAX_LWE_DIM {
        return Err(LweError::LweDimTooLarge {
            got: lwe_dim,
            max: MAX_LWE_DIM,
        });
    }
    check_limit(
        limits,
        "public matrix",
        u64::from(rows) * u64::from(lwe_dim),
    )
}

/// Expand the public matrix `Aᵀ` from `seed`, row-major `rows × lwe_dim`.
///
/// # Errors
///
/// [`LweError::ZeroDimension`]/[`LweError::ZeroLweDim`] if `rows` or
/// `lwe_dim` is zero, [`LweError::LweDimTooLarge`] if `lwe_dim` exceeds
/// [`MAX_LWE_DIM`], or
/// [`LweError::AllocationTooLarge`] if `rows · lwe_dim` exceeds `limits` —
/// checked before the buffer is allocated.
///
/// # Complexity
///
/// `Θ(rows · lwe_dim)` ChaCha20 outputs.
pub fn expand_public_matrix(
    seed: &Seed,
    rows: u32,
    lwe_dim: u32,
    limits: &Limits,
) -> Result<PublicMatrix, LweError> {
    check_matrix_dims(rows, lwe_dim, limits)?;
    let a_t = sampler::sample_public_matrix(seed, rows, lwe_dim);
    Ok(PublicMatrix { a_t, rows, lwe_dim })
}

/// Bit-identical parallel twin of [`expand_public_matrix`] with an explicit
/// worker count, so a test can force the fan-out regardless of the machine's
/// core count.
pub(crate) fn expand_public_matrix_parallel_with_threads(
    seed: &Seed,
    rows: u32,
    lwe_dim: u32,
    limits: &Limits,
    threads: usize,
) -> Result<PublicMatrix, LweError> {
    check_matrix_dims(rows, lwe_dim, limits)?;
    let a_t = sampler::sample_public_matrix_parallel_with_threads(seed, rows, lwe_dim, threads);
    Ok(PublicMatrix { a_t, rows, lwe_dim })
}

/// The LA-PIR database `D ∈ Z_p^{ρ×ω}`, row-major, stored as `u32`
/// "lifted" cells: canonical `[0, p)` or centered `[−p/2, p/2)` per
/// [`Centering`] (both flavors default to centered, D116; the LanePIR repository
/// stored FrodoPIR's canonical).
pub struct Database {
    shape: Shape,
    lwe: LweParams,
    cells: Vec<u32>,
}

/// Shape only: the buffer is the server's whole database.
impl core::fmt::Debug for Database {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "Database({} x {})", self.shape.rows(), self.shape.cols())
    }
}

impl Database {
    /// Lift the adapter's [`CellMatrix`] (`u16` cells, canonical in `[0, p)`;
    /// checked here, since `CellMatrix::lane_mut` hands out unmasked
    /// elements) into a `Database` in ONE fused `u16 -> u32` pass,
    /// centering per `lwe.centering()` in the same pass. The `u16` buffer is
    /// consumed and freed when the pass ends.
    ///
    /// # Errors
    ///
    /// - [`LweError::ParamsMismatch`] if the matrix's `κ` differs from
    ///   `lwe.plaintext_bits()`.
    /// - [`LweError::AllocationTooLarge`] if `ρ·ω` exceeds `limits` or `ω`
    ///   does not fit `u32` (checked before allocating).
    /// - [`LweError::ZeroDimension`] if a dimension is zero.
    /// - [`LweError::CellOutOfRange`] if any cell is `≥ p` — checked, in
    ///   release builds too, before any cell is lifted.
    ///
    /// # Complexity
    ///
    /// `O(ρω)`.
    pub fn lift(m: CellMatrix, lwe: LweParams, limits: &Limits) -> Result<Self, LweError> {
        if m.space().kappa() != lwe.plaintext_bits() {
            return Err(LweError::ParamsMismatch {
                what: "matrix plaintext space differs from the LWE parameters",
            });
        }
        let omega = u32::try_from(m.omega()).map_err(|_| LweError::AllocationTooLarge {
            what: "database columns",
            words: m.omega(),
            max: u64::from(u32::MAX),
        })?;
        let shape = Shape::new(m.rows(), omega)?;
        check_limit(limits, "database", shape.cells())?;
        let bits = lwe.plaintext_bits();
        let p = lwe.plaintext_modulus();
        // `p` is a power of two, so every cell is `< p` iff the OR of all cells is: one branch-free
        // pass over the `u16` cells; the first offender is looked up only on the error path.
        if u32::from(m.as_slice().iter().fold(0u16, |acc, &c| acc | c)) >= p {
            let value = m
                .as_slice()
                .iter()
                .map(|&c| u32::from(c))
                .find(|&c| c >= p)
                .unwrap_or(p);
            return Err(LweError::CellOutOfRange { value, modulus: p });
        }
        let centered = lwe.centering() == Centering::Centered;
        let cells: Vec<u32> = m
            .into_data()
            .into_iter()
            .map(|c| {
                let c = u32::from(c);
                debug_assert!(c < p, "checked above");
                if centered {
                    arith::center_lift(c, bits)
                } else {
                    c
                }
            })
            .collect();
        Ok(Self { shape, lwe, cells })
    }

    /// Build a `Database` from canonical `Z_p` cells, validating every
    /// cell and then lifting in place per `lwe.centering()`.
    ///
    /// Test-only: production code lifts a `CellMatrix` with [`Database::lift`].
    ///
    /// Takes ownership with no copy: `cells` becomes the database's
    /// backing storage directly.
    ///
    /// # Errors
    ///
    /// - [`LweError::VectorLengthMismatch`] if `cells.len() != ρ·ω`.
    /// - [`LweError::AllocationTooLarge`] if `ρ·ω` exceeds `limits`.
    /// - [`LweError::CellOutOfRange`] if any cell is `≥ p` — checked
    ///   before any cell is lifted, so a rejected `Database` never leaves
    ///   partially-lifted cells behind.
    ///
    /// # Complexity
    ///
    /// `O(ρω)`.
    #[cfg(test)]
    pub fn from_zp(
        shape: Shape,
        lwe: LweParams,
        cells: Vec<u32>,
        limits: &Limits,
    ) -> Result<Self, LweError> {
        let want = shape.cells();
        check_limit(limits, "database", want)?;
        if cells.len() as u64 != want {
            return Err(LweError::VectorLengthMismatch {
                what: "database",
                expected: usize::try_from(want).unwrap_or(usize::MAX),
                got: cells.len(),
            });
        }
        let p = lwe.plaintext_modulus();
        if let Some(&bad) = cells.iter().find(|&&c| c >= p) {
            return Err(LweError::CellOutOfRange {
                value: bad,
                modulus: p,
            });
        }
        let mut cells = cells;
        if lwe.centering() == Centering::Centered {
            let bits = lwe.plaintext_bits();
            for c in cells.iter_mut() {
                *c = arith::center_lift(*c, bits);
            }
        }
        Ok(Self { shape, lwe, cells })
    }

    /// The database's shape `(ρ, ω)`.
    pub fn shape(&self) -> Shape {
        self.shape
    }

    /// The database's LWE parameters (dimension, `κ`, centering).
    pub fn lwe(&self) -> LweParams {
        self.lwe
    }

    /// The flat row-major `ρ × ω` buffer of lifted cells (canonical or
    /// centered per `self.lwe().centering()`) — what the Answer kernel
    /// reads directly.
    pub fn lifted_cells(&self) -> &[u32] {
        &self.cells
    }

    /// Read one cell, lifted back to its canonical `[0, p)` value.
    /// Diagnostic only — the Answer path never calls this per-cell.
    ///
    /// # Errors
    ///
    /// [`LweError::IndexOutOfRange`] if `row ≥ ρ` or `col ≥ ω`.
    #[cfg(test)]
    pub fn zp_cell(&self, row: u32, col: u32) -> Result<u32, LweError> {
        if row >= self.shape.rows() {
            return Err(LweError::IndexOutOfRange {
                what: "row",
                index: row,
                bound: self.shape.rows(),
            });
        }
        if col >= self.shape.cols() {
            return Err(LweError::IndexOutOfRange {
                what: "col",
                index: col,
                bound: self.shape.cols(),
            });
        }
        let idx = row as usize * self.shape.cols() as usize + col as usize;
        Ok(arith::to_canonical(
            self.cells[idx],
            self.lwe.plaintext_bits(),
            self.lwe.centering(),
        ))
    }

    /// Undo the lift: every cell, back to its canonical `[0, p)`
    /// representative. Test/diagnostic use.
    #[cfg(test)]
    pub fn into_zp(self) -> Vec<u32> {
        let bits = self.lwe.plaintext_bits();
        let centering = self.lwe.centering();
        self.cells
            .into_iter()
            .map(|x| arith::to_canonical(x, bits, centering))
            .collect()
    }
}

/// The Setup hint `H = A·D mod 2³²`, row-major `n × ω` (IKPIR layout).
///
/// # Purpose
///
/// `sᵀH = (sᵀA)D` lets the client cancel `sᵀAD` out of its answer without
/// ever computing `D` itself; held by both server and (a copy at) every
/// client. Row-major because `sᵀH` and the
/// full-`ω` recover are each exactly one Answer-kernel call this way.
#[derive(Clone, PartialEq, Eq)]
pub struct Hint {
    data: Vec<u32>,
    lwe_dim: u32,
    cols: u32,
}

/// Shape only: the buffer holds up to 2^32 words.
impl core::fmt::Debug for Hint {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "Hint({} x {})", self.lwe_dim, self.cols)
    }
}

impl Hint {
    /// LWE dimension `n` (row count).
    pub fn lwe_dim(&self) -> u32 {
        self.lwe_dim
    }

    /// Column count `ω`.
    pub fn cols(&self) -> u32 {
        self.cols
    }

    /// The flat row-major `n × ω` buffer.
    pub fn as_slice(&self) -> &[u32] {
        &self.data
    }

    /// Client-side constructor for a received hint.
    ///
    /// # Errors
    ///
    /// - [`LweError::ZeroLweDim`]/[`LweError::ZeroDimension`] if
    ///   `lwe_dim` or `cols` is zero.
    /// - [`LweError::AllocationTooLarge`] if `lwe_dim · cols` exceeds
    ///   `limits` — checked before `data`'s length is even inspected.
    /// - [`LweError::VectorLengthMismatch`] if `data.len() != lwe_dim ·
    ///   cols`.
    pub fn from_parts(
        lwe_dim: u32,
        cols: u32,
        data: Vec<u32>,
        limits: &Limits,
    ) -> Result<Self, LweError> {
        if lwe_dim == 0 {
            return Err(LweError::ZeroLweDim);
        }
        if cols == 0 {
            return Err(LweError::ZeroDimension { what: "cols" });
        }
        let want = u64::from(lwe_dim) * u64::from(cols);
        check_limit(limits, "hint", want)?;
        if data.len() as u64 != want {
            return Err(LweError::VectorLengthMismatch {
                what: "hint",
                expected: usize::try_from(want).unwrap_or(usize::MAX),
                got: data.len(),
            });
        }
        Ok(Self {
            data,
            lwe_dim,
            cols,
        })
    }
}

fn check_hint_shapes(
    a: &PublicMatrix,
    db: &Database,
    limits: &Limits,
) -> Result<(u32, u32, u32), LweError> {
    let shape = db.shape();
    if a.rows() != shape.rows() {
        return Err(LweError::ParamsMismatch {
            what: "public matrix row count does not match database row count",
        });
    }
    // Defence in depth: every caller has checked `n·ω` already, but the `vec!` below must not rely
    // on that (F-LWEB-19).
    check_limit(
        limits,
        "hint",
        u64::from(a.lwe_dim()) * u64::from(shape.cols()),
    )?;
    Ok((shape.rows(), a.lwe_dim(), shape.cols()))
}

/// Compute the reference (single-threaded) hint `H = A·D mod 2³²`.
///
/// # Purpose
///
/// The timed reference Setup's dominant cost. Loop nest is `r` (database
/// row), then `k` (LWE dimension), then `j` (column) — IKPIR's order,
/// kept so the reference Setup stays methodologically comparable to the
/// baselines' reported rebuild costs (RisePIR's and the other rebuild-time
/// comparisons the paper's evaluation draws).
///
/// There is deliberately **no `a[r,k] == 0` shortcut**: `A` is uniform
/// over `Z_{2^32}`, so a zero cell occurs with probability `2⁻³²`, and
/// the workspace is DRAM-bound at the square shape, not
/// branch-mispredict-bound, so skipping it can never pay for the test.
///
/// # Errors
///
/// [`LweError::ParamsMismatch`] if `a.rows() != db.shape().rows()`;
/// [`LweError::AllocationTooLarge`] if `n · ω` exceeds `limits` (checked before `H` is
/// allocated).
///
/// # Complexity
///
/// `Θ(ρ · n · ω)` wrapping multiply-add.
pub fn compute_hint(a: &PublicMatrix, db: &Database, limits: &Limits) -> Result<Hint, LweError> {
    let (rows, lwe_dim, cols) = check_hint_shapes(a, db, limits)?;
    let (rows_us, lwe_dim_us, cols_us) = (rows as usize, lwe_dim as usize, cols as usize);
    let mut h = vec![0u32; lwe_dim_us * cols_us];
    let a_t = a.as_slice();
    let d = db.lifted_cells();
    for r in 0..rows_us {
        let a_row = &a_t[r * lwe_dim_us..(r + 1) * lwe_dim_us];
        let d_row = &d[r * cols_us..(r + 1) * cols_us];
        for k in 0..lwe_dim_us {
            let ark = a_row[k];
            let h_row = &mut h[k * cols_us..(k + 1) * cols_us];
            for j in 0..cols_us {
                h_row[j] = h_row[j].wrapping_add(ark.wrapping_mul(d_row[j]));
            }
        }
    }
    Ok(Hint {
        data: h,
        lwe_dim,
        cols,
    })
}

/// Bit-identical parallel twin of [`compute_hint`], fanned out over
/// `threads` workers by disjoint bands of `H`'s `n` rows.
///
/// # Rationale
///
/// Worker `t` owns hint rows `[k₀, k₀ + band)` and runs the reference's
/// `(r, k, j)` nest restricted to that band — the bands are disjoint
/// output regions, so there is no reduction, and each cell `H[k, j]`
/// still accumulates over `r` in the reference's increasing order, which
/// is what makes the result bit-identical (`u32` wrapping addition is
/// associative and commutative, so *which* rows land in which band never
/// matters — only that each band's own accumulation order over `r`
/// matches the reference, which it does by construction). Falls back to
/// [`compute_hint`] when `threads <= 1` or below the multiply-accumulate
/// threshold `parallel::PAR_MIN_HINT_MACS`.
///
/// # Errors
///
/// Same as [`compute_hint`].
pub fn compute_hint_parallel_with_threads(
    a: &PublicMatrix,
    db: &Database,
    limits: &Limits,
    threads: usize,
) -> Result<Hint, LweError> {
    let (rows, lwe_dim, cols) = check_hint_shapes(a, db, limits)?;
    let (rows_us, lwe_dim_us, cols_us) = (rows as usize, lwe_dim as usize, cols as usize);
    let macs = u64::from(rows) * u64::from(lwe_dim) * u64::from(cols);
    if threads <= 1 || macs < parallel::PAR_MIN_HINT_MACS {
        return compute_hint(a, db, limits);
    }

    let mut h = vec![0u32; lwe_dim_us * cols_us];
    let chunk = parallel::balanced_chunk_len(h.len(), cols_us, threads);
    let a_t = a.as_slice();
    let d = db.lifted_cells();
    parallel::par_chunks_mut(&mut h, chunk, |offset, band| {
        let k0 = offset / cols_us;
        debug_assert_eq!(band.len() % cols_us, 0, "band must be whole hint rows");
        let band_rows = band.len() / cols_us;
        for r in 0..rows_us {
            let a_row = &a_t[r * lwe_dim_us + k0..r * lwe_dim_us + k0 + band_rows];
            let d_row = &d[r * cols_us..(r + 1) * cols_us];
            for (k, &ark) in a_row.iter().enumerate() {
                let h_row = &mut band[k * cols_us..(k + 1) * cols_us];
                for j in 0..cols_us {
                    h_row[j] = h_row[j].wrapping_add(ark.wrapping_mul(d_row[j]));
                }
            }
        }
    });
    Ok(Hint {
        data: h,
        lwe_dim,
        cols,
    })
}

#[cfg(test)]
mod tests {
    //! `compute_hint_matches_oracle` checks the hint matvec at several
    //! tile boundaries, `centered_database_stores_negatives_for_simple`
    //! and `centered_database_stores_negatives_for_frodo` pin that both
    //! flavors center (D116; the LanePIR repository kept FrodoPIR canonical);
    //! the rest cover `PublicMatrix`/`Database`/`Hint`'s own validated
    //! constructors.

    use super::*;
    use crate::scheme::{Frodo, LweScheme, Simple};

    fn naive_hint(a: &[u32], d: &[u32], rows: usize, lwe_dim: usize, cols: usize) -> Vec<u32> {
        let mut h = vec![0u32; lwe_dim * cols];
        for r in 0..rows {
            for k in 0..lwe_dim {
                let ark = a[r * lwe_dim + k];
                for j in 0..cols {
                    h[k * cols + j] =
                        h[k * cols + j].wrapping_add(ark.wrapping_mul(d[r * cols + j]));
                }
            }
        }
        h
    }

    fn make_cells(rows: u32, cols: u32, p: u32) -> Vec<u32> {
        (0..u64::from(rows) * u64::from(cols))
            .map(|i| ((i.wrapping_mul(2_654_435_761)) % u64::from(p)) as u32)
            .collect()
    }

    /// Naive-oracle equality at several `ω` values straddling
    /// `matvec`'s own dispatch-table tile boundaries (64, 65) plus a
    /// couple of unaligned widths, and a couple of `ρ`/`n` combinations.
    #[test]
    fn compute_hint_matches_oracle() {
        for &(rows, lwe_dim, cols) in &[
            (5u32, 6u32, 1u32),
            (9, 4, 63),
            (9, 4, 64),
            (9, 4, 65),
            (3, 7, 200),
        ] {
            let seed = [0x24u8; 32];
            let lwe = LweParams::from_bits(lwe_dim, 8, Centering::Canonical).unwrap();
            let limits = Limits::DEFAULT;
            let a = expand_public_matrix(&seed, rows, lwe_dim, &limits).unwrap();
            let shape = Shape::new(rows, cols).unwrap();
            let cells = make_cells(rows, cols, lwe.plaintext_modulus());
            let db = Database::from_zp(shape, lwe, cells.clone(), &limits).unwrap();

            let got = compute_hint(&a, &db, &Limits::DEFAULT).unwrap();
            let expected = naive_hint(
                a.as_slice(),
                &cells,
                rows as usize,
                lwe_dim as usize,
                cols as usize,
            );
            assert_eq!(
                got.as_slice(),
                expected.as_slice(),
                "rows={rows} lwe_dim={lwe_dim} cols={cols}"
            );
        }
    }

    /// Simple centers: a canonical cell `≥ p/2` is stored as a negative
    /// two's-complement `u32` and reads back correctly (reachability:
    /// such a cell actually exists in the fixture). `Canonical` stores
    /// cells unchanged.
    #[test]
    fn centered_database_stores_negatives_for_simple() {
        let lwe =
            LweParams::from_bits(Simple::DEFAULT_LWE_DIM, 9, Simple::DEFAULT_CENTERING).unwrap();
        let shape = Shape::new(2, 3).unwrap();
        let p = lwe.plaintext_modulus();
        let cells = vec![0u32, p / 2, p - 1, 100, 200, 300];
        let db = Database::from_zp(shape, lwe, cells.clone(), &Limits::DEFAULT).unwrap();

        let negatives: Vec<i32> = db
            .lifted_cells()
            .iter()
            .map(|&c| c as i32)
            .filter(|&v| v < 0)
            .collect();
        assert!(
            !negatives.is_empty(),
            "fixture must exercise a centered negative cell"
        );

        for (i, &c) in cells.iter().enumerate() {
            assert_eq!(db.zp_cell((i / 3) as u32, (i % 3) as u32).unwrap(), c);
        }
        assert_eq!(db.into_zp(), cells);
    }

    /// Frodo centers too (D116): its default stores exactly the cells
    /// Simple's does, `p/2 ↦ −p/2` and `p − 1 ↦ −1`, and reads them back.
    #[test]
    fn centered_database_stores_negatives_for_frodo() {
        let lwe =
            LweParams::from_bits(Frodo::DEFAULT_LWE_DIM, 9, Frodo::DEFAULT_CENTERING).unwrap();
        let simple =
            LweParams::from_bits(Simple::DEFAULT_LWE_DIM, 9, Simple::DEFAULT_CENTERING).unwrap();
        let shape = Shape::new(2, 3).unwrap();
        let p = lwe.plaintext_modulus();
        let cells = vec![0u32, p / 2, p - 1, 100, 200, 300];
        let db = Database::from_zp(shape, lwe, cells.clone(), &Limits::DEFAULT).unwrap();
        let db_simple = Database::from_zp(shape, simple, cells.clone(), &Limits::DEFAULT).unwrap();
        assert_eq!(db.lifted_cells(), db_simple.lifted_cells());
        let signed: Vec<i32> = db.lifted_cells().iter().map(|&c| c as i32).collect();
        assert_eq!(signed, vec![0, -256, -1, 100, 200, -212]);
        assert_eq!(db.into_zp(), cells);
    }

    /// `Canonical` (LanePIR's FrodoPIR representation) never negates:
    /// every stored cell equals its input.
    #[test]
    fn canonical_database_keeps_cells_unchanged() {
        let lwe = LweParams::from_bits(Frodo::DEFAULT_LWE_DIM, 9, Centering::Canonical).unwrap();
        let shape = Shape::new(2, 3).unwrap();
        let p = lwe.plaintext_modulus();
        let cells = vec![0u32, p / 2, p - 1, 100, 200, 300];
        let db = Database::from_zp(shape, lwe, cells.clone(), &Limits::DEFAULT).unwrap();
        assert_eq!(db.lifted_cells(), cells.as_slice());
    }

    /// `lift` (the production path) equals the test-only `from_zp` for both
    /// centerings, on a width-1 shape, a ragged shape and a wide one.
    #[test]
    fn lift_equals_from_zp() {
        use keyword_pir_core::PlainSpace;
        for centering in [Centering::Canonical, Centering::Centered] {
            for &(rows, lanes, width) in &[(5u32, 1u32, 1u32), (4, 3, 5), (3, 2, 65)] {
                let lwe = LweParams::from_bits(8, 9, centering).unwrap();
                let omega = lanes * width;
                let cells32 = make_cells(rows, omega, lwe.plaintext_modulus());
                let cells16: Vec<u16> =
                    cells32.iter().map(|&c| u16::try_from(c).unwrap()).collect();
                let space = PlainSpace::pow2(9).unwrap();
                let m = CellMatrix::new(space, rows, lanes, width, cells16).unwrap();
                let lifted = Database::lift(m, lwe, &Limits::DEFAULT).unwrap();
                let shape = Shape::new(rows, omega).unwrap();
                let reference = Database::from_zp(shape, lwe, cells32, &Limits::DEFAULT).unwrap();
                assert_eq!(lifted.lifted_cells(), reference.lifted_cells());
                assert_eq!(lifted.shape(), reference.shape());
            }
        }
    }

    #[test]
    fn lift_rejects_kappa_mismatch_and_over_limit() {
        use keyword_pir_core::PlainSpace;
        let lwe = LweParams::from_bits(8, 9, Centering::Canonical).unwrap();
        let m = CellMatrix::new(PlainSpace::pow2(8).unwrap(), 2, 1, 2, vec![0u16; 4]).unwrap();
        assert!(matches!(
            Database::lift(m, lwe, &Limits::DEFAULT),
            Err(LweError::ParamsMismatch { .. })
        ));
        let m = CellMatrix::new(PlainSpace::pow2(9).unwrap(), 2, 1, 2, vec![0u16; 4]).unwrap();
        let tiny = Limits {
            max_buffer_words: 3,
        };
        assert!(matches!(
            Database::lift(m, lwe, &tiny),
            Err(LweError::AllocationTooLarge { .. })
        ));
    }

    #[test]
    fn database_rejects_wrong_length() {
        let lwe = LweParams::from_bits(64, 8, Centering::Canonical).unwrap();
        let shape = Shape::new(2, 3).unwrap();
        let err = Database::from_zp(shape, lwe, vec![0u32; 5], &Limits::DEFAULT).unwrap_err();
        assert_eq!(
            err,
            LweError::VectorLengthMismatch {
                what: "database",
                expected: 6,
                got: 5
            }
        );
    }

    #[test]
    fn database_rejects_cell_out_of_range() {
        let lwe = LweParams::from_bits(64, 8, Centering::Canonical).unwrap();
        let shape = Shape::new(1, 2).unwrap();
        let err = Database::from_zp(shape, lwe, vec![0u32, 256], &Limits::DEFAULT).unwrap_err();
        assert_eq!(
            err,
            LweError::CellOutOfRange {
                value: 256,
                modulus: 256
            }
        );
    }

    #[test]
    fn expand_public_matrix_rejects_zero_rows() {
        let err = expand_public_matrix(&[0u8; 32], 0, 64, &Limits::DEFAULT).unwrap_err();
        assert_eq!(err, LweError::ZeroDimension { what: "rows" });
    }

    #[test]
    fn hint_from_parts_rejects_length_mismatch() {
        let err = Hint::from_parts(4, 5, vec![0u32; 19], &Limits::DEFAULT).unwrap_err();
        assert_eq!(
            err,
            LweError::VectorLengthMismatch {
                what: "hint",
                expected: 20,
                got: 19
            }
        );
    }

    #[test]
    fn compute_hint_rejects_row_mismatch() {
        let seed = [0x11u8; 32];
        let limits = Limits::DEFAULT;
        let a = expand_public_matrix(&seed, 4, 8, &limits).unwrap();
        let lwe = LweParams::from_bits(8, 8, Centering::Canonical).unwrap();
        let shape = Shape::new(5, 3).unwrap();
        let db = Database::from_zp(shape, lwe, make_cells(5, 3, 256), &limits).unwrap();
        let err = compute_hint(&a, &db, &Limits::DEFAULT).unwrap_err();
        assert_eq!(
            err,
            LweError::ParamsMismatch {
                what: "public matrix row count does not match database row count"
            }
        );
    }

    /// F-LWEB-19: `compute_hint*` check the hint size against `Limits` themselves.
    #[test]
    fn compute_hint_checks_limits_before_allocating() {
        let seed = [0x12u8; 32];
        let a = expand_public_matrix(&seed, 4, 8, &Limits::DEFAULT).unwrap();
        let lwe = LweParams::from_bits(8, 8, Centering::Canonical).unwrap();
        let shape = Shape::new(4, 3).unwrap();
        let db = Database::from_zp(shape, lwe, make_cells(4, 3, 256), &Limits::DEFAULT).unwrap();
        // n * omega = 8 * 3 = 24 words.
        let tight = Limits {
            max_buffer_words: 23,
        };
        let want = LweError::AllocationTooLarge {
            what: "hint",
            words: 24,
            max: 23,
        };
        assert_eq!(compute_hint(&a, &db, &tight).unwrap_err(), want);
        assert_eq!(
            compute_hint_parallel_with_threads(&a, &db, &tight, 4).unwrap_err(),
            want
        );
        let exact = Limits {
            max_buffer_words: 24,
        };
        assert!(compute_hint(&a, &db, &exact).is_ok());
    }

    /// F-LWEB-18: the `Debug` forms print the shape, never a buffer.
    #[test]
    fn debug_forms_are_o1_in_the_buffer_size() {
        let a = expand_public_matrix(&[0x13u8; 32], 6, 8, &Limits::DEFAULT).unwrap();
        let lwe = LweParams::from_bits(8, 8, Centering::Canonical).unwrap();
        let shape = Shape::new(6, 40).unwrap();
        let db = Database::from_zp(shape, lwe, make_cells(6, 40, 256), &Limits::DEFAULT).unwrap();
        let h = compute_hint(&a, &db, &Limits::DEFAULT).unwrap();
        assert_eq!(format!("{a:?}"), "PublicMatrix(6 x 8)");
        assert_eq!(format!("{db:?}"), "Database(6 x 40)");
        assert_eq!(format!("{h:?}"), "Hint(8 x 40)");
    }
}

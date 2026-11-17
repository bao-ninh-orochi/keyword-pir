// PORTED-FROM: interleaved-bff-pir crates/ibff-respire/src/db.rs @ 7e440a716e416635608548d506045081bfbf953b (Apache-2.0)
// Changed: `RespireDb::from_records(config, RecordMatrix)` becomes `from_cells(config, &CellArray)` (the framework's
//   cells over `Z_{2^kappa}` at the boundary: `cell(i)` is record `i`, the `u16` elements are widened to `u32`).
//   Errors are `keyword_pir_core::Error`: `Mismatch` (modulus, more cells than the shape holds, wider than
//   `D3`), `TooLarge` (the `Limits` ceiling, or more records than a `u32` row count), `InvalidParams`
//   (`check_shape`). A hand-written `Debug` (the workspace lint `missing_debug_implementations`).

//! `RespireDb` / `RespireView` — the server's preprocessed database and the
//! client's public view of it.
//!
//! # Purpose
//!
//! Turns a [`keyword_pir_core::CellArray`] (cells over `Z_p`, `p = 2^κ`) into the
//! buffer the vendored first-dimension product reads, and records the shape
//! the client needs to bound its row indices.
//!
//! # Design
//!
//! - **Cells are records.** Cell `r` is Respire record `r`; a cell is one
//!   record. Records are packed `D1 / D3` to a ring element,
//!   record `r` at ring element `⌊r / (D1/D3)⌋`, at the coefficients
//!   `(D1/D3)·c + (r mod D1/D3)` of it. A query's private rotation moves the
//!   record to the coefficients `(D1/D3)·c` and the projection keeps exactly
//!   those, so position inside the ring element never reaches the answer.
//! - **Coefficient order.** Element `c` of a cell (`c < width ≤ D3`) is
//!   coefficient `c` of the record; the remaining `D3 − width` coefficients
//!   are zero. A decode returns the same order.
//! - **Padding.** An array with fewer than `DB_SIZE = DIM1 · 2^ν2 · D1/D3`
//!   cells is padded with zero records; more cells are an error. The padding is
//!   public and counted in `processed_rows`.
//! - **Preprocessing.** Each ring element is NTT'd modulo the two CRT primes
//!   of `Q1` and the two residues of an evaluation point are packed into one
//!   `u64` (vendored `encode_db`).
//!
//! # Invariants
//!
//! - `cells ≤ DB_SIZE` and `width ≤ D3`.
//! - The buffer has exactly `D1 · DIM1 · 2^ν2` words (checked again by the
//!   vendored `answer_one`).
//!
//! # Related files
//!
//! `params.rs`, `respire/scheme.rs` (`encode_db`).

use std::marker::PhantomData;

use keyword_pir_core::{CellArray, Error};

use crate::params::{RespireConfig, ShapeInfo, check_shape};
use crate::respire::scheme::Respire;

/// The server's preprocessed database (one partition, or the full array).
pub struct RespireDb<S: Respire> {
    rows: u32,
    width: u32,
    data: S::Database,
    shape: PhantomData<fn() -> S>,
}

impl<S: Respire> std::fmt::Debug for RespireDb<S> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RespireDb")
            .field("rows", &self.rows)
            .field("width", &self.width)
            .finish_non_exhaustive()
    }
}

/// The client-side public view of one database: its record shape.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RespireView {
    /// Number of records stored (the largest valid row index plus one).
    pub rows: u32,
    /// Coefficients per record (`≤ D3`).
    pub width: u32,
}

impl<S: Respire> RespireDb<S> {
    /// Preprocess `cells` under the shape `S`; cell `r` is record `r`.
    ///
    /// # Errors
    ///
    /// - [`Error::InvalidParams`] for a shape the backend cannot drive.
    /// - [`Error::Mismatch`] if the cell modulus is not `p`, there are more cells
    ///   than the shape holds, or the cells are wider than `D3`.
    /// - [`Error::TooLarge`] if the buffer would exceed `config.limits`.
    ///
    /// # Complexity
    ///
    /// One pair of NTTs of `D1` points per `D1 / D3` records:
    /// `O((rows / (D1/D3)) · D1 log D1)`.
    pub fn from_cells(config: &RespireConfig, cells: &CellArray) -> Result<Self, Error> {
        check_shape::<S>()?;
        let shape = ShapeInfo::of::<S>();
        if u64::from(cells.space().modulus()) != shape.p {
            return Err(Error::Mismatch {
                what: "cell modulus differs from the Respire plaintext modulus",
            });
        }
        if cells.len() > shape.db_records {
            return Err(Error::Mismatch {
                what: "more records than the database shape holds (DIM1 * 2^nu2 * D1/D3)",
            });
        }
        if u64::from(cells.width()) > shape.d3 as u64 {
            return Err(Error::Mismatch {
                what: "record width exceeds the record size D3",
            });
        }
        // The buffer is `db_words` `u64` words, counted as two `u32` words.
        config
            .limits
            .check("respire database", shape.db_words.saturating_mul(2))?;

        // `rows` is a `u32`; a shape that holds more records than that is refused here.
        let rows = u32::try_from(cells.len()).map_err(|_| Error::TooLarge {
            what: "respire records",
            words: cells.len(),
            max: u64::from(u32::MAX),
        })?;
        let width = cells.width();
        let data = S::encode_db(|i| match cells.cell(i as u64) {
            Some(cell) => {
                let coeffs: Vec<u32> = cell.iter().map(|&x| u32::from(x)).collect();
                S::record_from_coeffs(&coeffs)
            }
            // Records past the array are zero records.
            None => S::record_from_coeffs(&[]),
        });
        Ok(Self {
            rows,
            width,
            data,
            shape: PhantomData,
        })
    }

    /// The client-side view of this database.
    pub fn view(&self) -> RespireView {
        RespireView {
            rows: self.rows,
            width: self.width,
        }
    }

    /// Number of records stored.
    pub fn rows(&self) -> u32 {
        self.rows
    }

    /// Coefficients per record.
    pub fn width(&self) -> u32 {
        self.width
    }

    /// The preprocessed buffer.
    pub fn data(&self) -> &S::Database {
        &self.data
    }

    /// Bytes of the preprocessed buffer.
    pub fn bytes(&self) -> u64 {
        ShapeInfo::of::<S>().db_words * 8
    }
}

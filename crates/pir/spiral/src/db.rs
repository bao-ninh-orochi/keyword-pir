// PORTED-FROM: interleaved-bff-pir crates/ibff-spiral/src/db.rs @ 7e440a716e416635608548d506045081bfbf953b (Apache-2.0)
// Changed: the input is `&CellMatrix` (`u16` elements, one record per matrix row of `omega = lanes * width` elements) instead of `ibff_pir::RecordMatrix`; errors are `keyword_pir_core::Error` (`Mismatch` for the modulus, `ShapeMismatch` for the row count and the width, `TooLarge` for the allocation bound); `SpiralView::width` is `omega`. Phase 2: one doc line names `SpiralPir` instead of the phase-2 wrapper. P14: the ring degree is `POLY_LEN` = `LATTICE.ring_degree` = 4096, so an item has `n^2 * 4096` coefficients (docs, the width error message and the `omega` bound comment).

//! `SpiralDb` / `SpiralView` — the server's preprocessed database and the
//! client's public view of it.
//!
//! # Purpose
//!
//! Turns a [`CellMatrix`] (rows over `Z_p`, `p = 2^κ`) into the
//! buffer the vendored first-dimension product reads, and records the shape
//! the client needs to bound its row indices.
//!
//! # Design
//!
//! - **Rows are items.** Row `r` of the matrix (`ω = lanes · width` elements) is item `r`; item `r` sits at
//!   first-dimension row `⌊r / 2^ν2⌋`, fold index `r mod 2^ν2` (the index
//!   split of the query). A matrix with fewer than `dim0 · 2^ν2` rows is
//!   padded with zero items; more rows are an error.
//! - **Coefficient order.** Cell `t` of a row (`t < width ≤ n² · 4096`) is
//!   coefficient `t mod 4096` of the polynomial of trial `⌊t / 4096⌋`. A
//!   decode returns the same order, so a row survives the round trip
//!   coefficient for coefficient, and the coefficientwise sum of two rows is
//!   the sum of their items (the position condition's premise).
//! - **Preprocessing.** Each non-zero polynomial is recentered modulo `q`,
//!   NTT'd and its two CRT residues packed into one `u64` (vendored
//!   `store_item`); all-zero polynomials are skipped (NTT of zero is zero).
//!
//! # Invariants
//!
//! - `rows ≤ params.num_items()` and `width ≤ n² · 4096`.
//! - The buffer has exactly `db_words(params)` words.
//! - The database remembers its parameter object, and the server steps
//!   refuse a query or key built for another one.
//!
//! # Related files
//!
//! `params.rs`, `spiral/server.rs` (`store_item`, `answer_partial`); the
//! `IndexPir` wrapper `SpiralPir` (`pir.rs`) is the user of this module.

use keyword_pir_core::{CellMatrix, Error, Result};

use crate::params::{POLY_LEN, SpiralParams};
use crate::spiral::params::Params;
use crate::spiral::server::{db_words, store_item};

/// The server's preprocessed database (one partition, or the full array).
#[derive(Debug)]
pub struct SpiralDb {
    params: Params,
    rows: u32,
    width: u32,
    data: Vec<u64>,
}

/// The client-side public view of one database: its record shape.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SpiralView {
    /// Number of records stored (the largest valid row index plus one).
    pub rows: u32,
    /// Cells per record (`≤ n² · 4096`).
    pub width: u32,
}

impl SpiralDb {
    /// Preprocess `records` under `params`.
    ///
    /// # Errors
    ///
    /// - [`Error::Mismatch`] if the matrix modulus is not `p`.
    /// - [`Error::ShapeMismatch`] if it has more rows than the database shape
    ///   holds, or its row width `ω` exceeds the item capacity `n² · 4096`.
    /// - [`Error::TooLarge`] if the buffer would exceed the parameter set's
    ///   limit.
    ///
    /// # Complexity
    ///
    /// One NTT per non-zero item polynomial: `O(rows · n² · d log d)`.
    pub fn from_records(params: &SpiralParams, records: &CellMatrix) -> Result<Self> {
        let inner = params.vendored();
        if records.space().modulus() != params.plaintext_modulus() {
            return Err(Error::Mismatch {
                what: "record modulus differs from the Spiral plaintext modulus",
            });
        }
        let capacity = params.config().num_items();
        if u64::from(records.rows()) > capacity {
            return Err(Error::ShapeMismatch {
                what: "records (dim0 * 2^nu2 items at most)",
                expected: capacity,
                got: u64::from(records.rows()),
            });
        }
        let item_coefficients = params.config().item_coefficients();
        if records.omega() > item_coefficients {
            return Err(Error::ShapeMismatch {
                what: "record width (n^2 * ring-degree coefficients at most)",
                expected: item_coefficients,
                got: records.omega(),
            });
        }
        let words = db_words(inner) as u64;
        params
            .limits()
            .check("spiral database", words.saturating_mul(2))?;

        // `omega <= n^2 * 4096 <= 2^16`, checked above.
        let (rows, width) = (records.rows(), records.omega() as u32);
        let trials = inner.n * inner.n;
        let mut data = vec![0u64; words as usize];
        let mut coeffs = vec![0u64; POLY_LEN];
        for r in 0..rows {
            let row = records.row(r).ok_or(Error::IndexOutOfRange {
                what: "record",
                index: u64::from(r),
                bound: u64::from(rows),
            })?;
            for trial in 0..trials {
                let lo = trial * POLY_LEN;
                if lo >= row.len() {
                    break;
                }
                let part = &row[lo..row.len().min(lo + POLY_LEN)];
                if part.iter().all(|&c| c == 0) {
                    continue;
                }
                coeffs.iter_mut().for_each(|c| *c = 0);
                for (c, &v) in coeffs.iter_mut().zip(part) {
                    *c = u64::from(v);
                }
                store_item(inner, &mut data, 0, trial, r as usize, &coeffs);
            }
        }
        Ok(Self {
            params: inner.clone(),
            rows,
            width,
            data,
        })
    }

    /// The client-side view of this database.
    pub fn view(&self) -> SpiralView {
        SpiralView {
            rows: self.rows,
            width: self.width,
        }
    }

    /// Number of records stored.
    pub fn rows(&self) -> u32 {
        self.rows
    }

    /// Cells per record.
    pub fn width(&self) -> u32 {
        self.width
    }

    /// The parameter object the database was built under.
    pub fn vendored_params(&self) -> &Params {
        &self.params
    }

    /// The preprocessed buffer (`db_words` `u64` words).
    pub fn words(&self) -> &[u64] {
        &self.data
    }

    /// Bytes of the preprocessed buffer.
    pub fn bytes(&self) -> u64 {
        self.data.len() as u64 * 8
    }
}

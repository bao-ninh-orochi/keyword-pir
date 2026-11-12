// PORTED-FROM: LanePIR crates/lanepir-ribbon/src/solve.rs @ 13b6a5a4cc3f17970893baf998638be9bd0509ad (Apache-2.0)
// Changed: `LaneRecords` comes from core and supplies kappa through `space()` (so `SolveParams` is just `rho` and `PlaintextBitsOutOfRange` is gone); the free-row stream is the small `FreeRows` trait (implemented for `ChaCha20Rng`) instead of `rand::RngCore`, so the draw order stays one documented place (D60); shapes are validated with checked arithmetic, and the pivot-only independence pre-check rejects more than `rho` bands before any record or `w`-wide buffer is allocated; `u16` bit packing uses `u16::from` instead of `as`; the algorithm, the draw order and the statistics are unchanged; tests are re-based on core's `Insertion` and the infallible `Lane::try_insert`.

//! The per-lane `Z_{2^kappa}` solver (`lem:lift`, Lemma 1; algorithm: `fig:anylane` step 3): `kappa` Hensel-lifting
//! passes of an `F_2` solve on one echelon form, replay by re-insertion, back-substitution with
//! uniformly random free rows, and an independent verifier.
//!
//! # Design
//!
//! - **Replay by re-insertion, not stored traces.** Stored pivots never change and a rejected walk
//!   leaves the lane untouched, so re-inserting a lane's accepted bands, in acceptance order,
//!   against a freshly emptied pivot table reproduces every walk exactly: same accept/free
//!   decisions, same rows XORed against, every pass, because those decisions are a function of the
//!   band vectors alone, never of the right-hand side. This is `lane::walk` run again with
//!   an `on_xor` callback that folds a right-hand-side bit plane along the identical path.
//! - **The residual is recomputed, never stored.** `b_k^(nu)` is bit `nu` of
//!   `r_k - a(k)^T D_{<nu}`, computed in `u16` wrapping arithmetic (exact mod `2^16`, which
//!   contains `2^kappa`).
//! - **Free rows come from the caller's [`FreeRows`] only**, drawn pass by pass, rows descending,
//!   `ceil(w / 64)` words per row ascending, the last word masked to `w mod 64` bits: a fixed order,
//!   so a given stream reproduces `D` bit for bit, whatever the thread count of the caller. This
//!   module never seeds its own randomness.
//! - **Dependence is checked, not assumed.** A pivot-only replay runs first; a band that reduces to
//!   zero returns [`RibbonError::DependentBands`] with its position rather than a wrong `D`, before
//!   any record or `w`-wide buffer is allocated.
use keyword_pir_core::lane::LaneRecords;
use keyword_pir_core::{PlainSpace, rand_core};
use rand_chacha::ChaCha20Rng;

use crate::band::Band;
use crate::error::RibbonError;
use crate::lane::{WalkEnd, walk};
use crate::word::BandWord;

/// The source of the uniformly random free rows of the solution. The draw order is fixed by
/// [`solve_lane`] and documented there; implementations only supply words.
pub trait FreeRows {
    /// The next uniformly random 64-bit word.
    fn next_u64(&mut self) -> u64;
}

impl FreeRows for ChaCha20Rng {
    fn next_u64(&mut self) -> u64 {
        rand_core::Rng::next_u64(self)
    }
}

/// A [`LaneRecords`] backed by one flat, row-major `n x w` slice: every record already
/// materialized in memory, `n = data.len() / cells`. A helper for tests and small lanes.
#[derive(Clone, Copy, Debug)]
pub struct SliceRecords<'a> {
    /// The element space of the records.
    pub space: PlainSpace,
    /// The record width `w`, in cells (`0` makes every record empty).
    pub cells: u32,
    /// The `n x w` records, row-major, every entry below the modulus.
    pub data: &'a [u16],
}

impl LaneRecords for SliceRecords<'_> {
    fn len(&self) -> usize {
        match usize::try_from(self.cells) {
            Ok(0) | Err(_) => 0,
            Ok(w) => self.data.len() / w,
        }
    }

    fn record_cells(&self) -> u32 {
        self.cells
    }

    fn space(&self) -> PlainSpace {
        self.space
    }

    /// Total: an out-of-range `pos` or an `out` shorter than `cells` writes zeros instead of
    /// panicking.
    fn write_record(&self, pos: usize, out: &mut [u16]) {
        let w = self.cells as usize;
        let src = pos
            .checked_mul(w)
            .and_then(|a| Some(a..a.checked_add(w)?))
            .and_then(|range| self.data.get(range));
        match (src, out.get_mut(..w)) {
            (Some(src), Some(dst)) => dst.copy_from_slice(src),
            _ => out.fill(0),
        }
    }
}

/// A solved lane: `D in Z_{2^kappa}^{rho x w}`, row-major, every entry below the modulus.
#[derive(Debug)]
pub struct LaneSolution {
    rows: u32,
    cols: u32,
    data: Vec<u16>,
}

impl LaneSolution {
    /// The row count `rho`.
    #[must_use]
    pub fn rows(&self) -> u32 {
        self.rows
    }

    /// The column count `w`.
    #[must_use]
    pub fn cols(&self) -> u32 {
        self.cols
    }

    /// Row `i`'s `w` cells.
    ///
    /// # Panics
    /// If `i >= self.rows()`.
    #[must_use]
    pub fn row(&self, i: u32) -> &[u16] {
        let w = self.cols as usize;
        &self.data[i as usize * w..(i as usize + 1) * w]
    }

    /// The full `rho x w` buffer, row-major.
    #[must_use]
    pub fn as_slice(&self) -> &[u16] {
        &self.data
    }

    /// The full buffer, by value.
    #[must_use]
    pub fn into_data(self) -> Vec<u16> {
        self.data
    }
}

/// Running counters from one [`solve_lane`] call (the cost terms of the solve).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SolveStats {
    /// The number of keys solved, `n`.
    pub keys: u32,
    /// The number of rows with no pivot (`rho - n`), drawn uniformly at random in every pass.
    pub free_rows: u32,
    /// The number of Hensel-lifting passes run, `kappa`.
    pub passes: u32,
    /// The replay's XOR-step count in one pass (`theta`): identical in every pass.
    pub reinsert_steps_per_pass: u64,
    /// Total row-XORs (`w`-element rows) of the back-substitutions across all passes.
    pub backsub_row_xors: u64,
    /// Total row operations of the residual recomputations, for passes `nu > 0` only.
    pub residual_row_ops: u64,
}

/// The validated shape of a solve: `(w, w64)`.
///
/// Checks `rho >= 1`, `w >= 1`, `records.len() == bands.len()`, that every band fits `rho`, and
/// that every buffer size fits in `usize`, all before anything is allocated.
fn validate<W: BandWord>(
    rho: u32,
    bands: &[Band<W>],
    records: &(impl LaneRecords + ?Sized),
) -> Result<(usize, usize), RibbonError> {
    if rho == 0 {
        return Err(RibbonError::ZeroRows);
    }
    let w = records.record_cells();
    if w == 0 {
        return Err(RibbonError::ShapeMismatch {
            what: "record_cells (w) must be at least 1",
        });
    }
    if records.len() != bands.len() {
        return Err(RibbonError::RecordShapeMismatch {
            expected: u32::try_from(bands.len()).unwrap_or(u32::MAX),
            got: u32::try_from(records.len()).unwrap_or(u32::MAX),
        });
    }
    let beta = W::BITS;
    for band in bands {
        if u64::from(band.start()) + u64::from(beta) > u64::from(rho) {
            return Err(RibbonError::ShapeMismatch {
                what: "band start + beta exceeds rho",
            });
        }
    }
    let w_usize = w as usize;
    let w64 = w_usize.div_ceil(64);
    let overflow = RibbonError::ShapeMismatch {
        what: "lane buffers overflow usize",
    };
    for factor in [rho as usize, bands.len()] {
        factor.checked_mul(w_usize).ok_or(overflow)?;
        factor.checked_mul(w64).ok_or(overflow)?;
    }
    Ok((w_usize, w64))
}

/// `out <- record - a(k)^T D` (`u16` wrapping arithmetic): `record` copied in, then one row of `d`
/// subtracted per set bit of `band`'s coefficient word. `d` is a `rho x w` row-major buffer
/// (either a partial solution, for the bit-plane step, or a finished one, for [`verify_lane`]).
///
/// Returns the number of rows subtracted (`|c(k)|`), for [`SolveStats::residual_row_ops`].
fn residual_row<W: BandWord>(record: &[u16], band: &Band<W>, d: &[u16], out: &mut [u16]) -> u64 {
    out.copy_from_slice(record);
    let w = out.len();
    let mut rows = 0u64;
    for j in band.coeffs().set_bits() {
        let row = (band.start() + j) as usize;
        let drow = &d[row * w..(row + 1) * w];
        for (o, dv) in out.iter_mut().zip(drow) {
            *o = o.wrapping_sub(*dv);
        }
        rows += 1;
    }
    rows
}

/// Solves `M D = R` over `Z_{2^kappa}` for the lane whose accepted bands are `bands` (acceptance
/// order) and whose records are `records` (`lem:lift`, Lemma 1; algorithm: `fig:anylane` step 3). `kappa` is
/// `records.space().kappa()`.
///
/// Free rows (rows with no pivot in the replayed echelon form) are drawn from `free`, pass by
/// pass, rows descending (`rho - 1 .. 0`), `ceil(w / 64)` words per row ascending, the last word
/// masked to `w mod 64` bits.
///
/// # Errors
/// - [`RibbonError::ZeroRows`] if `rho == 0`.
/// - [`RibbonError::ShapeMismatch`] if `records.record_cells() == 0`, a band's `start + beta`
///   exceeds `rho`, or a buffer size overflows.
/// - [`RibbonError::RecordShapeMismatch`] if `records.len() != bands.len()`.
/// - [`RibbonError::DependentBands`] if replaying `bands` against a fresh pivot table rejects one
///   (including more than `rho` bands); the position is the first dependent band.
///
/// # Complexity
/// `kappa * (theta + O(rho beta))` operations on `w`-element rows.
pub fn solve_lane<W: BandWord, R: FreeRows + ?Sized>(
    rho: u32,
    bands: &[Band<W>],
    records: &(impl LaneRecords + ?Sized),
    free: &mut R,
) -> Result<(LaneSolution, SolveStats), RibbonError> {
    let (w_usize, w64) = validate(rho, bands, records)?;
    let w = records.record_cells();
    let kappa = records.space().kappa();
    let n = bands.len();
    // Independence first, on the pivot table alone (no right-hand side, `rho` words): a dependent
    // list, including one with more than `rho` bands, fails here with its exact position before
    // any record or `w`-wide buffer is allocated.
    let mut piv = vec![W::ZERO; rho as usize];
    for (k, band) in bands.iter().enumerate() {
        match walk(&piv, band, |_| ()) {
            (WalkEnd::Free(s), c, _) => piv[s as usize] = c,
            (WalkEnd::Dependent, _, _) => return Err(RibbonError::DependentBands { position: k }),
        }
    }
    let rem = w_usize % 64;
    let mask_last: u64 = if rem == 0 {
        u64::MAX
    } else {
        (1u64 << rem) - 1
    };

    // Load every record once, and precompute the start-ascending visiting order for cache
    // locality in the residual loop: the bit planes stay indexed by insertion position `k`.
    let mut records_buf = vec![0u16; n * w_usize];
    for (k, chunk) in records_buf.chunks_exact_mut(w_usize).enumerate() {
        records.write_record(k, chunk);
    }
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by_key(|&i| bands[i].start());

    let rho_usize = rho as usize;
    let mut d = vec![0u16; rho_usize * w_usize];
    let mut planes = vec![0u64; n * w64];
    let mut rhs = vec![0u64; rho_usize * w64];
    let mut x = vec![0u64; rho_usize * w64];
    let mut t = vec![0u16; w_usize];
    let mut b_buf = vec![0u64; w64];

    let mut reinsert_steps_per_pass = 0u64;
    let mut backsub_row_xors = 0u64;
    let mut residual_row_ops = 0u64;

    for nu in 0..kappa {
        // (a) Bit plane nu of every residual r_k - a(k)^T D_{<nu}.
        planes.fill(0);
        let nu_mask: u16 = if nu == 0 { 0 } else { (1u16 << nu) - 1 };
        for &k in &order {
            let rec = &records_buf[k * w_usize..(k + 1) * w_usize];
            if nu > 0 {
                residual_row_ops += residual_row(rec, &bands[k], &d, &mut t);
            } else {
                t.copy_from_slice(rec);
            }
            debug_assert!(
                t.iter().all(|&v| v & nu_mask == 0),
                "residual bits below the current pass must already be zero (Hensel induction)"
            );
            let base = k * w64;
            for (e, &cell) in t.iter().enumerate() {
                let bit = u64::from((cell >> nu) & 1);
                planes[base + e / 64] |= bit << (e % 64);
            }
        }

        // (b) Replay by re-insertion, folding the bit plane's rhs along the identical walk.
        piv.fill(W::ZERO);
        let mut steps_this_pass = 0u64;
        for (k, band) in bands.iter().enumerate() {
            b_buf.copy_from_slice(&planes[k * w64..(k + 1) * w64]);
            let (end, c, steps) = walk(&piv, band, |row| {
                let base = row as usize * w64;
                for (bv, rv) in b_buf.iter_mut().zip(&rhs[base..base + w64]) {
                    *bv ^= *rv;
                }
            });
            steps_this_pass += steps;
            match end {
                WalkEnd::Free(s) => {
                    piv[s as usize] = c;
                    let base = s as usize * w64;
                    rhs[base..base + w64].copy_from_slice(&b_buf);
                }
                WalkEnd::Dependent => return Err(RibbonError::DependentBands { position: k }),
            }
        }
        if nu == 0 {
            reinsert_steps_per_pass = steps_this_pass;
        } else {
            debug_assert_eq!(
                steps_this_pass, reinsert_steps_per_pass,
                "the same echelon form must serve every pass (`lem:lift`)"
            );
        }

        // (c) Back-substitution, rows rho-1 down to 0; free rows are drawn from `free`.
        for i in (0..rho_usize).rev() {
            let base = i * w64;
            if piv[i].is_zero() {
                for word in &mut x[base..base + w64] {
                    *word = free.next_u64();
                }
                x[base + w64 - 1] &= mask_last;
            } else {
                x[base..base + w64].copy_from_slice(&rhs[base..base + w64]);
                for j in piv[i].clear_lowest_set_bit().set_bits() {
                    let other = i + j as usize;
                    debug_assert!(
                        other < rho_usize,
                        "pivot word bit must stay within rho rows"
                    );
                    let obase = other * w64;
                    for wi in 0..w64 {
                        x[base + wi] ^= x[obase + wi];
                    }
                    backsub_row_xors += 1;
                }
            }
        }

        // (d) Accumulate bit nu into D.
        for i in 0..rho_usize {
            let xbase = i * w64;
            let dbase = i * w_usize;
            for e in 0..w_usize {
                let bit = (x[xbase + e / 64] >> (e % 64)) & 1;
                d[dbase + e] |= u16::from(bit != 0) << nu;
            }
        }
    }

    // n <= rho is guaranteed here: the pivot-only independence pre-check rejected more than rho bands.
    let keys = u32::try_from(n).unwrap_or(u32::MAX);
    let stats = SolveStats {
        keys,
        free_rows: rho - keys,
        passes: kappa,
        reinsert_steps_per_pass,
        backsub_row_xors,
        residual_row_ops,
    };
    Ok((
        LaneSolution {
            rows: rho,
            cols: w,
            data: d,
        },
        stats,
    ))
}

/// Independently checks `M D = R` over `Z_{2^kappa}` for `solution`, recomputing every residual
/// from scratch ("the same loop at `nu = kappa`") and sharing no state with [`solve_lane`].
///
/// # Errors
/// - The same shape errors as [`solve_lane`].
/// - [`RibbonError::RowShapeMismatch`] if `solution`'s row count is not `rho`, and
///   [`RibbonError::RecordShapeMismatch`] if its column count is not `records.record_cells()`.
/// - [`RibbonError::VerifyFailed`] at the first `(key, cell)` where `record - a(k)^T D` is not
///   zero mod `2^kappa`.
///
/// # Complexity
/// `O(sum over k of popcount(a(k)) * w)` row operations.
pub fn verify_lane<W: BandWord>(
    rho: u32,
    bands: &[Band<W>],
    records: &(impl LaneRecords + ?Sized),
    solution: &LaneSolution,
) -> Result<(), RibbonError> {
    let (w_usize, _) = validate(rho, bands, records)?;
    let w = records.record_cells();
    if solution.rows() != rho {
        return Err(RibbonError::RowShapeMismatch {
            expected: rho,
            got: solution.rows(),
        });
    }
    if solution.cols() != w {
        return Err(RibbonError::RecordShapeMismatch {
            expected: w,
            got: solution.cols(),
        });
    }
    let mask = records.space().mask();
    let mut rec = vec![0u16; w_usize];
    let mut acc = vec![0u16; w_usize];
    for (k, band) in bands.iter().enumerate() {
        records.write_record(k, &mut rec);
        residual_row(&rec, band, solution.as_slice(), &mut acc);
        for (e, &v) in acc.iter().enumerate() {
            if v & mask != 0 {
                return Err(RibbonError::VerifyFailed {
                    position: k,
                    cell: u32::try_from(e).unwrap_or(u32::MAX),
                });
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lane::Lane;
    use keyword_pir_core::lane::Insertion;
    use rand::RngExt;
    use rand_core::{Rng, SeedableRng};

    fn rng(seed: u8) -> ChaCha20Rng {
        ChaCha20Rng::from_seed([seed; 32])
    }

    fn space(kappa: u32) -> PlainSpace {
        PlainSpace::pow2(kappa).unwrap()
    }

    /// Builds a single lane's bands by inserting `attempts` random valid `u32`-word bands through
    /// the real elimination, keeping only the accepted ones: genuinely `F_2`-independent input.
    fn independent_bands(rho: u32, attempts: u32, seed: u8) -> Vec<Band<u32>> {
        let mut rng = rng(seed);
        let mut lane = Lane::<u32>::new(rho).unwrap();
        let mut accepted = Vec::new();
        for _ in 0..attempts {
            let start = rng.random_range(0..=(rho - 32));
            let mut bytes = [0u8; 4];
            rng.fill_bytes(&mut bytes);
            bytes[0] |= 1;
            let band = Band::<u32>::from_le_bytes(start, &bytes, rho).unwrap();
            if let Insertion::Accepted { .. } = lane.try_insert(&band) {
                accepted.push(band);
            }
        }
        accepted
    }

    fn random_records(n: usize, w: u32, kappa: u32, seed: u8) -> Vec<u16> {
        let mut rng = rng(seed);
        let mask = if kappa == 16 {
            0xFFFF
        } else {
            (1u16 << kappa) - 1
        };
        (0..n * w as usize)
            .map(|_| rng.random::<u16>() & mask)
            .collect()
    }

    fn recs(kappa: u32, cells: u32, data: &[u16]) -> SliceRecords<'_> {
        SliceRecords {
            space: space(kappa),
            cells,
            data,
        }
    }

    #[test]
    fn solve_lane_rejects_zero_rho() {
        let records = recs(9, 4, &[]);
        let err = solve_lane::<u32, _>(0, &[], &records, &mut rng(1)).unwrap_err();
        assert_eq!(err, RibbonError::ZeroRows);
    }

    #[test]
    fn solve_lane_rejects_zero_width() {
        let records = recs(9, 0, &[]);
        let err = solve_lane::<u32, _>(64, &[], &records, &mut rng(1)).unwrap_err();
        assert_eq!(
            err,
            RibbonError::ShapeMismatch {
                what: "record_cells (w) must be at least 1"
            }
        );
    }

    #[test]
    fn solve_lane_rejects_record_band_count_mismatch() {
        let bands = independent_bands(64, 5, 1);
        let data = vec![0u16; 3 * 4]; // 3 records, but `bands` has its own count
        let records = recs(9, 4, &data);
        let err = solve_lane::<u32, _>(64, &bands, &records, &mut rng(1)).unwrap_err();
        assert_eq!(
            err,
            RibbonError::RecordShapeMismatch {
                expected: u32::try_from(bands.len()).unwrap(),
                got: 3,
            }
        );
    }

    #[test]
    fn solve_lane_rejects_band_exceeding_rho() {
        // Valid against rho = 100 but not against rho = 40.
        let band = Band::<u32>::new(50, 1, 100).unwrap();
        let data = vec![0u16; 4];
        let records = recs(9, 4, &data);
        let err = solve_lane::<u32, _>(40, &[band], &records, &mut rng(1)).unwrap_err();
        assert_eq!(
            err,
            RibbonError::ShapeMismatch {
                what: "band start + beta exceeds rho"
            }
        );
    }

    #[test]
    fn solve_lane_rejects_more_bands_than_rows_before_allocating() {
        let band = Band::<u32>::new(0, 1, 32).unwrap();
        let bands = vec![band; 33];
        let data = vec![0u16; 33];
        let records = recs(9, 1, &data);
        let err = solve_lane::<u32, _>(32, &bands, &records, &mut rng(1)).unwrap_err();
        // Every copy of one band is dependent on the first.
        assert_eq!(err, RibbonError::DependentBands { position: 1 });
    }

    #[test]
    fn solve_lane_rejects_dependent_bands() {
        // Two bands sharing a start; their XOR renormalized is in their span.
        let rho = 64;
        let s = 10u32;
        let (c0, c1) = (0b0011u32, 0b0101u32);
        let b0 = Band::<u32>::new(s, c0, rho).unwrap();
        let b1 = Band::<u32>::new(s, c1, rho).unwrap();
        let xor = c0 ^ c1;
        let tz = xor.trailing_zeros();
        let b2 = Band::<u32>::new(s + tz, xor >> tz, rho).unwrap();
        let data = random_records(3, 4, 9, 2);
        let records = recs(9, 4, &data);
        let err = solve_lane::<u32, _>(rho, &[b0, b1, b2], &records, &mut rng(1)).unwrap_err();
        assert_eq!(err, RibbonError::DependentBands { position: 2 });
    }

    #[test]
    fn empty_lane_gives_every_row_free_and_random() {
        let (rho, kappa) = (40, 9);
        let records = recs(kappa, 4, &[]);
        let (solution, stats) = solve_lane::<u32, _>(rho, &[], &records, &mut rng(3)).unwrap();
        assert_eq!((stats.keys, stats.free_rows, stats.passes), (0, rho, kappa));
        assert_eq!(stats.reinsert_steps_per_pass, 0);
        assert_eq!((solution.rows(), solution.cols()), (rho, 4));
        assert!(verify_lane::<u32>(rho, &[], &records, &solution).is_ok());
    }

    #[test]
    fn small_hand_checked_system_is_solved_exactly() {
        // rho = 32, kappa = 1 (a pure F_2 system): band0 pivots row 0 with c = 1; band1 starts at
        // row 0 with coeffs 0b101, XORs against band0's pivot and lands at row 2. So D[0] = R[0]
        // and D[2] = R[0] xor R[1] (mod 2), every other row free.
        let rho = 32;
        let b0 = Band::<u32>::new(0, 1, rho).unwrap();
        let b1 = Band::<u32>::new(0, 0b101, rho).unwrap();
        let bands = [b0, b1];
        let data: [u16; 2] = [1, 0];
        let records = recs(1, 1, &data);
        let (solution, stats) = solve_lane::<u32, _>(rho, &bands, &records, &mut rng(4)).unwrap();
        assert_eq!((stats.keys, stats.free_rows), (2, rho - 2));
        assert_eq!(stats.reinsert_steps_per_pass, 1);
        assert_eq!(solution.row(0)[0], 1);
        assert_eq!(solution.row(2)[0], 1);
        assert!(verify_lane::<u32>(rho, &bands, &records, &solution).is_ok());
    }

    #[test]
    fn solve_lane_solution_satisfies_the_system_for_several_kappa() {
        for &kappa in &[1u32, 2, 5, 9, 16] {
            let rho = 256;
            let bands = independent_bands(rho, 400, 10 + u8::try_from(kappa).unwrap());
            let w = 6u32;
            let data = random_records(bands.len(), w, kappa, 20 + u8::try_from(kappa).unwrap());
            let records = recs(kappa, w, &data);
            let (solution, stats) =
                solve_lane::<u32, _>(rho, &bands, &records, &mut rng(30)).unwrap();
            assert_eq!(stats.passes, kappa);
            assert_eq!(stats.keys, u32::try_from(bands.len()).unwrap());
            verify_lane::<u32>(rho, &bands, &records, &solution)
                .unwrap_or_else(|e| panic!("kappa={kappa}: {e}"));
        }
    }

    #[test]
    fn verify_lane_detects_corruption() {
        let (rho, kappa) = (128, 9);
        let bands = independent_bands(rho, 200, 5);
        let w = 4u32;
        let mut data = random_records(bands.len(), w, kappa, 6);
        let records = recs(kappa, w, &data);
        let (solution, _) = solve_lane::<u32, _>(rho, &bands, &records, &mut rng(7)).unwrap();
        assert!(verify_lane::<u32>(rho, &bands, &records, &solution).is_ok());
        data[0] ^= 1;
        let corrupted = recs(kappa, w, &data);
        let err = verify_lane::<u32>(rho, &bands, &corrupted, &solution).unwrap_err();
        assert!(matches!(err, RibbonError::VerifyFailed { .. }));
    }

    #[test]
    fn verify_lane_rejects_solution_shape_mismatch() {
        let rho = 64;
        let bands = independent_bands(rho, 100, 8);
        let w = 3u32;
        let data = random_records(bands.len(), w, 9, 9);
        let records = recs(9, w, &data);
        let (solution, _) = solve_lane::<u32, _>(rho, &bands, &records, &mut rng(11)).unwrap();
        let err = verify_lane::<u32>(rho + 1, &bands, &records, &solution);
        assert_eq!(
            err,
            Err(RibbonError::RowShapeMismatch {
                expected: rho + 1,
                got: rho
            })
        );
        // The message names rows, not cells, in both the crate error and the core error (#246).
        let msg = err.unwrap_err().to_string();
        assert!(msg.contains("rows") && !msg.contains("cells"), "{msg}");
        let core = keyword_pir_core::Error::from(RibbonError::RowShapeMismatch {
            expected: rho + 1,
            got: rho,
        });
        assert!(core.to_string().contains("solution rows"), "{core}");
        // A column mismatch is still a record-cell mismatch.
        let wide_data = random_records(bands.len(), w + 1, 9, 9);
        let wider = recs(9, w + 1, &wide_data);
        assert!(matches!(
            verify_lane::<u32>(rho, &bands, &wider, &solution),
            Err(RibbonError::RecordShapeMismatch { .. })
        ));
    }

    #[test]
    fn solution_is_deterministic_for_a_seed() {
        let (rho, kappa) = (96, 9);
        let bands = independent_bands(rho, 150, 12);
        let w = 5u32;
        let data = random_records(bands.len(), w, kappa, 13);
        let records = recs(kappa, w, &data);
        let (sol1, _) = solve_lane::<u32, _>(rho, &bands, &records, &mut rng(99)).unwrap();
        let (sol2, _) = solve_lane::<u32, _>(rho, &bands, &records, &mut rng(99)).unwrap();
        assert_eq!(sol1.as_slice(), sol2.as_slice());
    }

    /// #249: `write_record` is total for an out-of-range position or a short buffer.
    #[test]
    fn slice_records_write_record_is_total() {
        let data = [1u16, 2, 3, 4, 5, 6];
        let r = recs(9, 2, &data);
        let mut out = [9u16; 2];
        r.write_record(1, &mut out);
        assert_eq!(out, [3, 4]);
        r.write_record(3, &mut out);
        assert_eq!(out, [0, 0]);
        r.write_record(usize::MAX, &mut out);
        assert_eq!(out, [0, 0]);
        let mut short = [9u16; 1];
        r.write_record(0, &mut short);
        assert_eq!(short, [0]);
    }

    #[test]
    fn slice_records_len_and_is_empty() {
        let data = [0u16; 12];
        let r = recs(9, 4, &data);
        assert_eq!(r.len(), 3);
        assert!(!r.is_empty());
        assert!(recs(9, 4, &[]).is_empty());
        assert_eq!(recs(9, 0, &data).len(), 0);
    }
}

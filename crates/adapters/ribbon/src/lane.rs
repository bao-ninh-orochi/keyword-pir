// PORTED-FROM: LanePIR crates/lanepir-ribbon/src/lane.rs @ 13b6a5a4cc3f17970893baf998638be9bd0509ad (Apache-2.0)
// Changed: a `Lane` holds only the elimination state (pivot table and pivot count), so a rejected insert leaves it bitwise equal (D80 (4), law T1); `keys`, `LaneStats` and `Lane::into_keys_and_stats` are removed (the placer in core keeps ids and statistics); `Lane` derives `Clone` and `PartialEq`; `try_insert` is infallible, returns core's `Insertion` (no `row` field) and rejects an item that does not fit the lane with zero steps instead of an error; the walk and the module documentation are otherwise unchanged.

//! On-the-fly Gaussian elimination for one lane: `walk` and [`Lane`]. A rejected walk leaves the
//! lane untouched.
//!
//! This is the placement test of `fig:anylane` (step 2b, Section `sec:placement`): a lane keeps at most one pivot
//! per row, and offering a band runs Ribbon's on-the-fly elimination against it
//! (Dietzfelbinger-Walzer) - no matrix is ever formed or stored. `walk` is the elimination step
//! itself, factored out so the solver's replay by re-insertion (`solve.rs`) reuses the identical
//! walk with its own right-hand-side callback.
//!
//! # Design
//!
//! - **`walk` never mutates.** It borrows `pivots: &[W]` immutably and returns the row to store at
//!   (`WalkEnd::Free`) or a verdict that the band is dependent, leaving the caller to decide what
//!   to write. "A rejected walk leaves the lane untouched" is a consequence of the type.
//! - **`on_xor` reports the trace.** Every row the walk XORs against is reported through `on_xor`,
//!   in visiting order, exactly once. `Lane::try_insert` passes a no-op; the solver's replay passes
//!   a callback that folds the right-hand side of each XORed row into the new band's residual.
//! - **Bounded, not short.** A walk takes at most `rho - s(k)` steps (`s` strictly increases every
//!   iteration), not `beta`: the XOR can set bits beyond the incoming band's span.
//! - **A full lane is skipped by its pivot count**, not walked: a lane with `rho` pivots spans
//!   `F_2^rho` and rejects every band, so the placer calls `is_full` first.
use keyword_pir_core::lane::Insertion;

use crate::band::Band;
use crate::error::RibbonError;
use crate::word::BandWord;

/// Where an elimination walk ([`walk`]) ends: a free row to store the (possibly reduced) band at,
/// or a verdict that the band is a linear combination of the lane's existing pivots.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum WalkEnd {
    /// Row `s` has no pivot: the walk's final `(s, c)` can be stored there.
    Free(u32),
    /// The band reduced to zero: it is a linear combination of the lane's existing pivots.
    Dependent,
}

/// The on-the-fly elimination walk (`fig:anylane`, step 2b).
///
/// Starting from `band`'s `(s, c)`, repeatedly looks up `pivots[s]`: an absent pivot ends the walk
/// at `Free(s)`; a present one is XORed into `c` (reported through `on_xor(s)`, and counted as one
/// step), and if that leaves `c` zero the walk ends `Dependent`; otherwise `s` advances by `c`'s new
/// trailing-zero count and the walk continues. `pivots` is borrowed immutably throughout, and the
/// step count always equals the number of `on_xor` calls.
///
/// # Complexity
/// At most `pivots.len() - band.start()` steps, since `s` strictly increases each step and stays
/// `< pivots.len()` throughout.
pub(crate) fn walk<W: BandWord>(
    pivots: &[W],
    band: &Band<W>,
    mut on_xor: impl FnMut(u32),
) -> (WalkEnd, W, u64) {
    let mut s = band.start();
    let mut c = band.coeffs();
    let mut steps: u64 = 0;
    loop {
        // Invariant: every row this (s, c) pair could still touch is in bounds.
        debug_assert!(
            c.set_bits()
                .all(|j| u64::from(s) + u64::from(j) < pivots.len() as u64),
            "walk invariant broken: s + hb(c) must stay < rho"
        );
        let p = pivots[s as usize];
        if p.is_zero() {
            return (WalkEnd::Free(s), c, steps);
        }
        on_xor(s);
        steps += 1;
        c = c.xor(p);
        if c.is_zero() {
            return (WalkEnd::Dependent, c, steps);
        }
        let tz = c.trailing_zeros();
        s += tz;
        c = c.shr(tz);
    }
}

/// One Ribbon lane: a `rho`-row pivot table over a [`BandWord`] of width `beta`, built by repeated
/// [`Lane::try_insert`] calls (`fig:anylane`, step 2b).
///
/// A lane never removes a pivot once stored ("stored pivots never change") and is mutated only by
/// an accepted insert, so a rejected insert leaves it bitwise equal (law T1). It keeps no key list
/// and no statistics: the placer keeps the accepted ids in acceptance order, which is the order the
/// solver's replay depends on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lane<W> {
    /// Row `i` holds the pivot word, `W::ZERO` for "no pivot at this row". Length is `rho`.
    pivots: Vec<W>,
    /// The number of non-zero rows in `pivots`.
    pivot_count: u32,
}

impl<W: BandWord> Lane<W> {
    /// Creates an empty lane of `rho` rows.
    ///
    /// # Errors
    /// - [`RibbonError::ZeroRows`] if `rho == 0`.
    /// - [`RibbonError::RowsBelowBeta`] if `rho < beta` (`W::BITS`): no band could ever fit.
    pub fn new(rho: u32) -> Result<Self, RibbonError> {
        if rho == 0 {
            return Err(RibbonError::ZeroRows);
        }
        if rho < W::BITS {
            return Err(RibbonError::RowsBelowBeta { rho, beta: W::BITS });
        }
        Ok(Self {
            pivots: vec![W::ZERO; rho as usize],
            pivot_count: 0,
        })
    }

    /// The lane's row count `rho`.
    #[must_use]
    pub fn rows(&self) -> u32 {
        u32::try_from(self.pivots.len()).unwrap_or(u32::MAX)
    }

    /// The number of rows with a stored pivot (the number of accepted bands).
    #[must_use]
    pub fn pivot_count(&self) -> u32 {
        self.pivot_count
    }

    /// `true` iff every row has a pivot: the lane spans `F_2^rho` and rejects every band. The
    /// placer checks this before offering a band, so a full lane is skipped without a walk.
    #[must_use]
    pub fn is_full(&self) -> bool {
        self.pivot_count == self.rows()
    }

    /// The stored pivot at `row`, or `None` if `row` has no pivot or is out of range.
    #[must_use]
    pub fn pivot(&self, row: u32) -> Option<W> {
        match self.pivots.get(row as usize) {
            Some(w) if !w.is_zero() => Some(*w),
            _ => None,
        }
    }

    /// Offers `band` to this lane: runs the elimination walk and, on a free row, writes the reduced
    /// coefficient word there and reports [`Insertion::Accepted`]. On a dependent band the lane is
    /// left exactly as it was and this reports [`Insertion::Rejected`].
    ///
    /// A band that does not fit the lane (`start + beta > rows`, a band hashed against another
    /// rho) is rejected with zero steps and leaves the lane unchanged; it never panics.
    ///
    /// # Complexity
    /// At most `self.rows() - band.start()` steps.
    pub fn try_insert(&mut self, band: &Band<W>) -> Insertion {
        if u64::from(band.start()) + u64::from(W::BITS) > u64::from(self.rows()) {
            return Insertion::Rejected { steps: 0 };
        }
        let (end, c, steps) = walk(&self.pivots, band, |_| ());
        match end {
            WalkEnd::Free(row) => {
                self.pivots[row as usize] = c;
                self.pivot_count += 1;
                Insertion::Accepted { steps }
            }
            WalkEnd::Dependent => Insertion::Rejected { steps },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn band32(start: u32, coeffs: u32, rho: u32) -> Band<u32> {
        Band::new(start, coeffs, rho).unwrap()
    }

    #[test]
    fn new_rejects_zero_rows() {
        assert_eq!(Lane::<u32>::new(0).unwrap_err(), RibbonError::ZeroRows);
    }

    #[test]
    fn new_rejects_rows_below_beta() {
        assert_eq!(
            Lane::<u32>::new(31).unwrap_err(),
            RibbonError::RowsBelowBeta { rho: 31, beta: 32 }
        );
        assert!(Lane::<u32>::new(32).is_ok());
    }

    #[test]
    fn empty_lane_accepts_any_band() {
        for coeffs in [1u32, 0b11, 0xFFFF_FFFF, 0b1010_0001] {
            let mut lane = Lane::<u32>::new(64).unwrap();
            let ins = lane.try_insert(&band32(10, coeffs, 64));
            assert_eq!(ins, Insertion::Accepted { steps: 0 });
            assert_eq!(lane.pivot(10), Some(coeffs));
        }
    }

    #[test]
    fn a_band_that_does_not_fit_is_rejected_without_a_panic() {
        let mut lane = Lane::<u32>::new(64).unwrap();
        // Constructed against rho = 100, so start + beta = 68 + 32 = 100 fits there, not here.
        let before = lane.clone();
        let ins = lane.try_insert(&band32(68, 1, 100));
        assert_eq!(ins, Insertion::Rejected { steps: 0 });
        assert_eq!(lane, before);
    }

    #[test]
    fn second_band_at_same_row_is_accepted_by_xor_reduction() {
        let mut lane = Lane::<u32>::new(64).unwrap();
        let b1 = band32(0, 0b0011, 64);
        let b2 = band32(0, 0b0101, 64);
        assert_eq!(lane.try_insert(&b1), Insertion::Accepted { steps: 0 });
        // b2 ^ b1 = 0b0110, trailing_zeros = 1, so it lands at row 1 after one step.
        assert_eq!(lane.try_insert(&b2), Insertion::Accepted { steps: 1 });
        assert_eq!(lane.pivot(1), Some(0b0011));
        assert_eq!(lane.pivot_count(), 2);
    }

    #[test]
    fn duplicate_band_is_rejected_and_lane_is_bitwise_unchanged() {
        let mut lane = Lane::<u32>::new(64).unwrap();
        let b = band32(0, 0b0011, 64);
        lane.try_insert(&b);
        let before = lane.clone();
        let ins = lane.try_insert(&b);
        assert!(matches!(ins, Insertion::Rejected { .. }));
        assert_eq!(lane, before);
    }

    #[test]
    fn lane_fills_to_full_and_reports_is_full() {
        // rho == beta: every band's start is forced to 0. Band i = (0, 1 | (1 << i)) walks to
        // "XOR against pivot 0 (always exactly 1), land at row i with reduced coeffs = 1".
        let rho = 32u32;
        let mut lane = Lane::<u32>::new(rho).unwrap();
        assert_eq!(
            lane.try_insert(&band32(0, 1, rho)),
            Insertion::Accepted { steps: 0 }
        );
        for i in 1..rho {
            assert_eq!(
                lane.try_insert(&band32(0, 1 | (1 << i), rho)),
                Insertion::Accepted { steps: 1 }
            );
        }
        assert!(lane.is_full());
        assert_eq!(lane.pivot_count(), rho);
        // A full lane rejects everything.
        assert!(matches!(
            lane.try_insert(&band32(0, 0b11, rho)),
            Insertion::Rejected { .. }
        ));
    }
}

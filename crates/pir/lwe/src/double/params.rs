// PORTED-FROM: simplepir pir/params.go @ e9020b03bf2872c75b8954e749e32408b5db87ed (MIT)
// PORTED-FROM: simplepir pir/database.go @ e9020b03bf2872c75b8954e749e32408b5db87ed (MIT)
// Changed: `Params` (the Go struct) keeps `N`, `L`, `M`, `P` and drops `Sigma`, `Logq` (`q = 2^32` and
// sigma = 6.4 are constants here) and the `PickParams` table lookup, which `p = 2^kappa` from the
// caller replaces; the `params.csv` rows of DoublePIR (`p_double`, n = 1024) are kept as a test-only
// table. `Delta()` is `big_delta`, the lowercase `delta()` keeps its name. `ApproxSquareDatabaseDims`
// and `ApproxDatabaseDims` take the cell count `N` and the cell width `w` (the reference's
// `Num_DB_entries` branch "several Z_p elements per entry", `Ne = w`, `Packing = 0`; the packing branch
// is not ported); the integer square root is `u64::isqrt` instead of `math.Floor(math.Sqrt(..))` (the
// same value below 2^52); every product is checked and a result above `u32` is `TooLarge`.
// `SetupDB`'s `X` is not stored: `X = Ne = w` always (the loop `for Ne % X != 0` never runs).
// `ReconstructElem` is in `protocol.rs`. `MakeDB`'s layout (`Data[(i / M) * Ne + j][i % M]`) is in
// `mod.rs` (`load_db`).

//! The numbers DoublePIR is parameterised by: `Params`, `delta`, rounding, and the database
//! dimensions `(l, m)`.

use keyword_pir_core::{Error, Result};

/// `log2 q`: `q = 2^32` is native `u32` wrapping arithmetic (`LOGQ` in `utils.go` of the tests).
pub(crate) const LOGQ: u32 = 32;

/// Ratio between the first-level and the second-level database (`COMP_RATIO` in `double_pir.go`):
/// the database has at least `COMP_RATIO * n` columns.
pub(crate) const COMP_RATIO: u64 = 64;

/// The plaintext modulus `p`, the LWE dimension `n` and the database dimensions of a DoublePIR
/// instance (`Params` in `params.go`, without `Sigma` and `Logq`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Params {
    /// LWE secret dimension `n` (`N` in the Go struct).
    pub(crate) n: u64,
    /// Database height `l`.
    pub(crate) l: u64,
    /// Database width `m`.
    pub(crate) m: u64,
    /// Plaintext modulus `p`.
    pub(crate) p: u64,
}

impl Params {
    /// `Delta = floor(q / p)` (`Delta()` in `params.go`).
    pub(crate) fn big_delta(&self) -> u64 {
        (1u64 << LOGQ) / self.p
    }

    /// `ceil(log q / log p)`, the number of base-`p` digits of an element of `Z_q` (`delta()`).
    pub(crate) fn delta(&self) -> u64 {
        digits_of(self.p)
    }

    /// `Round(x)`: the nearest multiple of `Delta`, divided by `Delta`, modulo `p` (`Round`).
    pub(crate) fn round(&self, x: u64) -> u64 {
        let big = self.big_delta();
        ((x + big / 2) / big) % self.p
    }
}

/// `ceil(32 / log2 p)` as `delta()` computes it, in `f64`.
pub(crate) fn digits_of(p: u64) -> u64 {
    // `p` is at most 2^10 here, so the float divisions are exact on every power of two.
    (f64::from(LOGQ) / (p as f64).log2()).ceil() as u64
}

fn too_large(what: &'static str, v: u64) -> Error {
    Error::TooLarge {
        what,
        words: v,
        max: u64::from(u32::MAX),
    }
}

/// `ApproxSquareDatabaseDims`: the near-square `(l, m)` with `l * m >= N * w` and `w | l`.
pub(crate) fn approx_square_database_dims(cells: u64, width: u64) -> Result<(u64, u64)> {
    let db_elems = cells
        .checked_mul(width)
        .ok_or_else(|| too_large("database elements", u64::MAX))?;
    let mut l = db_elems.isqrt();
    let rem = l % width;
    if rem != 0 {
        l += width - rem;
    }
    // `l >= 1`: `db_elems >= 1` is checked by the caller.
    let m = db_elems.div_ceil(l);
    Ok((l, m))
}

/// `ApproxDatabaseDims`: the smallest `(l, m)` with `l * m >= N * w`, `w | l` and
/// `m >= lower_bound_m`.
pub(crate) fn approx_database_dims(
    cells: u64,
    width: u64,
    lower_bound_m: u64,
) -> Result<(u64, u64)> {
    if cells == 0 || width == 0 {
        return Err(Error::invalid(
            "a database needs at least one cell of width >= 1",
        ));
    }
    let (l, m) = approx_square_database_dims(cells, width)?;
    if m >= lower_bound_m {
        return Ok((l, m));
    }
    let m = lower_bound_m;
    let db_elems = cells * width; // checked in the square case above
    let mut l = db_elems.div_ceil(m);
    let rem = l % width;
    if rem != 0 {
        l += width - rem;
    }
    Ok((l, m))
}

/// The `(l, m)` of `N` cells of width `w` at LWE dimension `n`: `ApproxDatabaseDims(N, d, p,
/// COMP_RATIO * n)` (`PickParams` in `double_pir.go`), as `u32` for the matrix dimensions.
pub(crate) fn pick_dims(cells: u64, width: u32, lwe_dim: u32) -> Result<(u32, u32)> {
    let (l, m) = approx_database_dims(cells, u64::from(width), COMP_RATIO * u64::from(lwe_dim))?;
    let l = u32::try_from(l).map_err(|_| too_large("database height l", l))?;
    let m = u32::try_from(m).map_err(|_| too_large("database width m", m))?;
    Ok((l, m))
}

/// The rows of `params.csv` for DoublePIR at `n = 2^10`, `q = 2^32`, sigma = 6.4: `(log m,
/// p_double)`. `PickParams` takes the first row whose `m` bound covers `max(l, m)`.
#[cfg(test)]
pub(crate) const PARAMS_CSV_DOUBLE: [(u32, u64); 9] = [
    (13, 929),
    (14, 781),
    (15, 657),
    (16, 552),
    (17, 464),
    (18, 390),
    (19, 328),
    (20, 276),
    (21, 231),
];

#[cfg(test)]
mod tests {
    use super::*;

    fn p(pow: u32) -> Params {
        Params {
            n: 64,
            l: 3,
            m: 4,
            p: 1 << pow,
        }
    }

    #[test]
    fn delta_and_rounding_follow_the_reference() {
        for (kappa, digits) in [(1, 32), (2, 16), (3, 11), (8, 4), (9, 4), (10, 4)] {
            let q = p(kappa);
            assert_eq!(q.delta(), digits, "kappa {kappa}");
            assert_eq!(q.big_delta(), 1u64 << (32 - kappa));
        }
        // A non-power-of-two `p` of params.csv: 929 needs 4 digits, Delta = floor(2^32 / 929).
        let odd = Params {
            n: 1024,
            l: 1,
            m: 1,
            p: 929,
        };
        assert_eq!((odd.delta(), odd.big_delta()), (4, 4_623_215));
        // Round rounds to the nearest multiple of Delta and wraps modulo p.
        let q = p(8);
        let big = q.big_delta();
        assert_eq!(q.round(3 * big + big / 2 - 1), 3);
        assert_eq!(q.round(3 * big + big / 2), 4);
        assert_eq!(q.round((1 << 32) - 1), 0, "wraps past p * Delta");
    }

    /// The reference's `ApproxDatabaseDims`, transcribed with floats exactly as in `database.go`
    /// (the cell width `w` is `Ne`), against the integer version.
    fn reference_dims(n_cells: u64, w: u64, lower: u64) -> (u64, u64) {
        let db_elems = n_cells * w;
        let mut l = (db_elems as f64).sqrt().floor() as u64;
        let rem = l % w;
        if rem != 0 {
            l += w - rem;
        }
        let m = (db_elems as f64 / l as f64).ceil() as u64;
        if m >= lower {
            return (l, m);
        }
        let m = lower;
        let mut l = (db_elems as f64 / m as f64).ceil() as u64;
        let rem = l % w;
        if rem != 0 {
            l += w - rem;
        }
        (l, m)
    }

    #[test]
    fn dims_match_the_float_transcription_and_the_invariants() {
        for n in [64u32, 256, 1024] {
            for width in [1u64, 2, 3, 7, 235, 918] {
                for cells in [1u64, 2, 7, 64, 1000, 4097, 65_536, 1_000_000, 3_000_000] {
                    let lower = COMP_RATIO * u64::from(n);
                    let got = approx_database_dims(cells, width, lower).unwrap();
                    assert_eq!(
                        got,
                        reference_dims(cells, width, lower),
                        "N={cells} w={width}"
                    );
                    let (l, m) = got;
                    assert_eq!(l % width, 0, "w must divide l");
                    assert!(l * m >= cells * width, "covers the database");
                    assert!(m >= lower || l * m >= cells * width);
                }
            }
        }
    }

    /// Hand-computed points of the reference algorithm (`n = 1024`, `64 n = 65536`).
    #[test]
    fn dims_golden() {
        // N = 1e6, w = 235: db_elems = 2.35e8, the square shape has m < 65536, so m = 65536 and
        // l = ceil(2.35e8 / 65536) = 3586, rounded up to a multiple of 235: 3760.
        assert_eq!(pick_dims(1_000_000, 235, 1024).unwrap(), (3760, 65_536));
        // N = 7, w = 3, n = 64: db_elems = 21; sqrt = 4 -> 6; m = 4 < 4096, so m = 4096, l = 1 -> 3.
        assert_eq!(pick_dims(7, 3, 64).unwrap(), (3, 4096));
        // A square case: N = 2^26 one-element cells at n = 128 (64 n = 8192 = sqrt N): (8192, 8192).
        assert_eq!(pick_dims(1 << 26, 1, 128).unwrap(), (8192, 8192));
    }

    #[test]
    fn dims_refuse_empty_and_huge() {
        assert!(pick_dims(0, 3, 64).is_err());
        assert!(pick_dims(1, 0, 64).is_err());
        assert!(pick_dims(u64::MAX, 3, 64).is_err());
        assert!(pick_dims(1 << 40, u32::MAX, 64).is_err());
    }
}

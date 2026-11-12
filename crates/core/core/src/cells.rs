//! Cells, matrices, relaxed databases, probes, geometry and query vectors (D5, D19, D52).
//!
//! Numeric types: kappa, widths, rows and lanes are `u32`; positions, indices and cell counts are `u64`;
//! `Sparse` holds `(u32, u16)`. Conversions that can lose data use `try_from`; the `as usize` casts widen a `u32`
//! and are lossless.
use crate::error::{Error, Result};

/// The plaintext space `Z_{2^kappa}`, `kappa` in `1..=16`. The field is private so prime moduli can be added later.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PlainSpace {
    kappa: u8,
}

impl PlainSpace {
    /// Largest supported `kappa` (elements are stored as `u16`).
    pub const MAX_KAPPA: u32 = 16;

    /// The space `Z_{2^kappa}`; `kappa` outside `1..=16` is [`Error::InvalidParams`].
    pub fn pow2(kappa: u32) -> Result<Self> {
        match u8::try_from(kappa) {
            Ok(k) if (1..=Self::MAX_KAPPA).contains(&kappa) => Ok(PlainSpace { kappa: k }),
            _ => Err(Error::invalid("kappa must be in 1..=16")),
        }
    }

    /// Bits per element.
    #[must_use]
    pub fn kappa(self) -> u32 {
        u32::from(self.kappa)
    }

    /// The modulus `p = 2^kappa`.
    #[must_use]
    pub fn modulus(self) -> u32 {
        1u32 << self.kappa
    }

    /// Mask of the low `kappa` bits; `wrapping_add` followed by this mask is arithmetic mod `p`.
    #[must_use]
    pub fn mask(self) -> u16 {
        u16::try_from(self.modulus() - 1).unwrap_or(u16::MAX)
    }
}

fn check_elements(what: &'static str, space: PlainSpace, data: &[u16]) -> Result<()> {
    let p = space.modulus();
    match data.iter().find(|&&x| u32::from(x) >= p) {
        Some(&bad) => Err(Error::ValueOutOfRange {
            what,
            value: u64::from(bad),
            modulus: u64::from(p),
        }),
        None => Ok(()),
    }
}

fn to_usize(what: &'static str, v: u64) -> Result<usize> {
    usize::try_from(v).map_err(|_| Error::TooLarge {
        what,
        words: v,
        max: u64::try_from(usize::MAX).unwrap_or(u64::MAX),
    })
}

/// `N` cells of `w` elements, row-major: cell `i` is `data[i*w .. (i+1)*w]`. Paper: `DB in C^N`, `C = Z_p^w`.
///
/// Invariants, checked once in [`CellArray::new`]: `width > 0`, `len % width == 0`, every element `< p`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CellArray {
    space: PlainSpace,
    width: u32,
    data: Vec<u16>,
}

impl CellArray {
    /// Validate and wrap `data` as cells of `width` elements.
    pub fn new(space: PlainSpace, width: u32, data: Vec<u16>) -> Result<Self> {
        if width == 0 {
            return Err(Error::invalid("cell width must be positive"));
        }
        let w = to_usize("cell width", u64::from(width))?;
        if data.len() % w != 0 {
            return Err(Error::ShapeMismatch {
                what: "cell array length (not a multiple of the width)",
                expected: u64::from(width),
                got: u64::try_from(data.len()).unwrap_or(u64::MAX),
            });
        }
        check_elements("cell element", space, &data)?;
        Ok(CellArray { space, width, data })
    }

    /// Like [`CellArray::new`], but without the pass over the elements: the caller guarantees that every
    /// element is `< p`. Meant for data re-cut from an existing array (a partition, zero padding), where the
    /// check would be a second `O(N * w)` pass. The shape (`width > 0`, `len % width == 0`) is still
    /// validated; a debug build also checks the elements.
    pub fn new_trusted(space: PlainSpace, width: u32, data: Vec<u16>) -> Result<Self> {
        if width == 0 {
            return Err(Error::invalid("cell width must be positive"));
        }
        let w = to_usize("cell width", u64::from(width))?;
        if data.len() % w != 0 {
            return Err(Error::ShapeMismatch {
                what: "cell array length (not a multiple of the width)",
                expected: u64::from(width),
                got: u64::try_from(data.len()).unwrap_or(u64::MAX),
            });
        }
        debug_assert!(
            check_elements("cell element", space, &data).is_ok(),
            "new_trusted: an element is not below p"
        );
        Ok(CellArray { space, width, data })
    }

    /// `cells` zero cells of `width` elements. The allocation is `cells * width` elements; callers that take the
    /// shape from untrusted input check it against [`Limits`] first.
    pub fn zeros(space: PlainSpace, width: u32, cells: u64) -> Result<Self> {
        if width == 0 {
            return Err(Error::invalid("cell width must be positive"));
        }
        let total = cells
            .checked_mul(u64::from(width))
            .ok_or_else(|| Error::invalid("cell array size overflows u64"))?;
        let data = vec![0; to_usize("cell array elements", total)?];
        Ok(CellArray { space, width, data })
    }

    /// The element space.
    #[must_use]
    pub fn space(&self) -> PlainSpace {
        self.space
    }

    /// Elements per cell.
    #[must_use]
    pub fn width(&self) -> u32 {
        self.width
    }

    /// Number of cells `N`.
    #[must_use]
    pub fn len(&self) -> u64 {
        u64::try_from(self.data.len() / self.width as usize).unwrap_or(u64::MAX)
    }

    /// True if there are no cells.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.data.is_empty()
    }

    /// Cell `i`, or `None` past the end.
    #[must_use]
    pub fn cell(&self, i: u64) -> Option<&[u16]> {
        let w = self.width as usize;
        let lo = usize::try_from(i).ok()?.checked_mul(w)?;
        self.data.get(lo..lo.checked_add(w)?)
    }

    /// Mutable cell `i`, or `None` past the end. Writing an element `>= p` breaks the invariant: callers mask.
    pub fn cell_mut(&mut self, i: u64) -> Option<&mut [u16]> {
        let w = self.width as usize;
        let lo = usize::try_from(i).ok()?.checked_mul(w)?;
        self.data.get_mut(lo..lo.checked_add(w)?)
    }

    /// All elements, row-major.
    #[must_use]
    pub fn as_slice(&self) -> &[u16] {
        &self.data
    }

    /// Take the element buffer.
    #[must_use]
    pub fn into_data(self) -> Vec<u16> {
        self.data
    }

    /// Reshape, reusing the element buffer: cell `i` goes to row `i / lanes`, lane `i % lanes`. The tail is padded
    /// with zero cells to a whole number of rows (the buffer is reallocated if the padding exceeds its capacity). An empty array and `lanes == 0` are
    /// [`Error::InvalidParams`], as for [`CellMatrix::new`] (a matrix has at least one row).
    pub fn into_matrix(mut self, lanes: u32) -> Result<CellMatrix> {
        if lanes == 0 {
            return Err(Error::invalid("lanes must be positive"));
        }
        if self.data.is_empty() {
            return Err(Error::invalid("cannot reshape an empty cell array"));
        }
        let rows = self.len().div_ceil(u64::from(lanes));
        let rows32 = u32::try_from(rows).map_err(|_| Error::TooLarge {
            what: "matrix rows",
            words: rows,
            max: u64::from(u32::MAX),
        })?;
        let total = rows
            .checked_mul(u64::from(lanes))
            .and_then(|x| x.checked_mul(u64::from(self.width)))
            .ok_or_else(|| Error::invalid("matrix size overflows u64"))?;
        self.data.resize(to_usize("matrix elements", total)?, 0);
        Ok(CellMatrix {
            space: self.space,
            rows: rows32,
            lanes,
            width: self.width,
            data: self.data,
        })
    }
}

/// A `rho x (L*w)` row-major matrix over `Z_p`. Paper: `DB in Z_p^{rho x omega}`, `omega = L*w`; lane `mu` is
/// columns `[mu*w, (mu+1)*w)`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CellMatrix {
    space: PlainSpace,
    rows: u32,
    lanes: u32,
    width: u32,
    data: Vec<u16>,
}

impl CellMatrix {
    /// A zero `rows x lanes x width` matrix. The allocation is `rows * lanes * width` elements; callers that take
    /// the shape from untrusted input check it against [`Limits`] first.
    pub fn zeros(space: PlainSpace, rows: u32, lanes: u32, width: u32) -> Result<Self> {
        if rows == 0 || lanes == 0 || width == 0 {
            return Err(Error::invalid("matrix dimensions must be positive"));
        }
        let total = u64::from(rows)
            .checked_mul(u64::from(lanes))
            .and_then(|x| x.checked_mul(u64::from(width)))
            .ok_or_else(|| Error::invalid("matrix size overflows u64"))?;
        let data = vec![0; to_usize("matrix elements", total)?];
        Ok(CellMatrix {
            space,
            rows,
            lanes,
            width,
            data,
        })
    }

    /// Validate and wrap `data` as a `rows x lanes x width` matrix.
    pub fn new(
        space: PlainSpace,
        rows: u32,
        lanes: u32,
        width: u32,
        data: Vec<u16>,
    ) -> Result<Self> {
        if rows == 0 || lanes == 0 || width == 0 {
            return Err(Error::invalid("matrix dimensions must be positive"));
        }
        let want = u128::from(rows) * u128::from(lanes) * u128::from(width);
        if u128::try_from(data.len()).ok() != Some(want) {
            return Err(Error::ShapeMismatch {
                what: "matrix element count",
                expected: u64::try_from(want).unwrap_or(u64::MAX),
                got: u64::try_from(data.len()).unwrap_or(u64::MAX),
            });
        }
        check_elements("matrix element", space, &data)?;
        Ok(CellMatrix {
            space,
            rows,
            lanes,
            width,
            data,
        })
    }

    /// The element space.
    #[must_use]
    pub fn space(&self) -> PlainSpace {
        self.space
    }

    /// Rows `rho`.
    #[must_use]
    pub fn rows(&self) -> u32 {
        self.rows
    }

    /// Lanes `L`.
    #[must_use]
    pub fn lanes(&self) -> u32 {
        self.lanes
    }

    /// Elements per cell `w`.
    #[must_use]
    pub fn width(&self) -> u32 {
        self.width
    }

    /// Columns `omega = L*w`.
    #[must_use]
    pub fn omega(&self) -> u64 {
        u64::from(self.lanes) * u64::from(self.width)
    }

    fn omega_usize(&self) -> usize {
        self.lanes as usize * self.width as usize
    }

    /// Row `r` (all `omega` elements), or `None` past the end.
    #[must_use]
    pub fn row(&self, r: u32) -> Option<&[u16]> {
        let om = self.omega_usize();
        let lo = (r as usize).checked_mul(om)?;
        self.data.get(lo..lo.checked_add(om)?)
    }

    /// Strided read view of lane `mu`, or `None` past the last lane.
    #[must_use]
    pub fn lane(&self, mu: u32) -> Option<LaneView<'_>> {
        if mu >= self.lanes {
            return None;
        }
        Some(LaneView {
            data: &self.data[mu as usize * self.width as usize..],
            row_stride: self.omega_usize(),
            width: self.width as usize,
            rows: self.rows as usize,
        })
    }

    /// Strided write view of lane `mu`: a solver writes its lane in place.
    pub fn lane_mut(&mut self, mu: u32) -> Option<LaneViewMut<'_>> {
        if mu >= self.lanes {
            return None;
        }
        let (stride, width, rows) = (self.omega_usize(), self.width as usize, self.rows as usize);
        Some(LaneViewMut {
            data: &mut self.data[mu as usize * width..],
            row_stride: stride,
            width,
            rows,
        })
    }

    /// All elements, row-major.
    #[must_use]
    pub fn as_slice(&self) -> &[u16] {
        &self.data
    }

    /// Take the element buffer.
    #[must_use]
    pub fn into_data(self) -> Vec<u16> {
        self.data
    }
}

/// Strided read view of one lane of a [`CellMatrix`]: `rho` rows of `w` elements.
#[derive(Clone, Copy, Debug)]
pub struct LaneView<'a> {
    data: &'a [u16],
    row_stride: usize,
    width: usize,
    rows: usize,
}

impl<'a> LaneView<'a> {
    /// Number of rows `rho`.
    #[must_use]
    pub fn rows(&self) -> usize {
        self.rows
    }

    /// The `w` elements of row `r`.
    ///
    /// # Panics
    /// If `r >= rows()`; the view is a hot-loop accessor, so the bound is the caller's (use `rows()`).
    #[must_use]
    pub fn row(&self, r: usize) -> &'a [u16] {
        let lo = r * self.row_stride;
        &self.data[lo..lo + self.width]
    }
}

/// Strided write view of one lane of a [`CellMatrix`].
#[derive(Debug)]
pub struct LaneViewMut<'a> {
    data: &'a mut [u16],
    row_stride: usize,
    width: usize,
    rows: usize,
}

impl LaneViewMut<'_> {
    /// Number of rows `rho`.
    #[must_use]
    pub fn rows(&self) -> usize {
        self.rows
    }

    /// The `w` elements of row `r`.
    ///
    /// # Panics
    /// If `r >= rows()`.
    #[must_use]
    pub fn row(&self, r: usize) -> &[u16] {
        let lo = r * self.row_stride;
        &self.data[lo..lo + self.width]
    }

    /// Mutable `w` elements of row `r`.
    ///
    /// # Panics
    /// If `r >= rows()`.
    pub fn row_mut(&mut self, r: usize) -> &mut [u16] {
        let lo = r * self.row_stride;
        &mut self.data[lo..lo + self.width]
    }
}

/// Probe `j` of a key: cell `pos` of partition `part` (single-array adapters use `part = 0`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub struct Probe {
    /// Partition index.
    pub part: u32,
    /// Position inside the partition.
    pub pos: u64,
}

/// Adapter output (paper Defs. 2 and 3): `d` partitions or one array. All parts share space and width.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RelaxedDb {
    parts: Vec<CellArray>,
}

impl RelaxedDb {
    /// At least one part; all parts share space and width (Sigma_hom adds cells).
    pub fn new(parts: Vec<CellArray>) -> Result<Self> {
        let first = parts
            .first()
            .ok_or_else(|| Error::invalid("a relaxed database needs at least one part"))?;
        if parts.iter().any(|p| p.space() != first.space()) {
            return Err(Error::Mismatch {
                what: "parts differ in plaintext space",
            });
        }
        if let Some(p) = parts.iter().find(|p| p.width() != first.width()) {
            return Err(Error::ShapeMismatch {
                what: "part cell width",
                expected: u64::from(first.width()),
                got: u64::from(p.width()),
            });
        }
        Ok(RelaxedDb { parts })
    }

    /// A single-array database.
    #[must_use]
    pub fn single(a: CellArray) -> Self {
        RelaxedDb { parts: vec![a] }
    }

    /// The partitions.
    #[must_use]
    pub fn parts(&self) -> &[CellArray] {
        &self.parts
    }

    /// Take the partitions.
    #[must_use]
    pub fn into_parts(self) -> Vec<CellArray> {
        self.parts
    }

    /// Cells over all parts.
    pub fn total_cells(&self) -> u64 {
        self.parts.iter().map(CellArray::len).sum()
    }

    /// The cell a probe names, or `None` if the part or position is out of range.
    #[must_use]
    pub fn cell(&self, p: &Probe) -> Option<&[u16]> {
        self.parts.get(p.part as usize)?.cell(p.pos)
    }

    /// Concatenate the parts in order (the stacked view).
    pub fn flatten(self) -> Result<CellArray> {
        let mut it = self.parts.into_iter();
        let mut acc = it
            .next()
            .ok_or_else(|| Error::invalid("a relaxed database needs at least one part"))?;
        for p in it {
            acc.data.extend_from_slice(&p.data);
        }
        Ok(acc)
    }
}

/// Public geometry of a relaxed database, derived from `pp_R` alone.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Geometry {
    /// Cells of each part.
    pub part_lens: Vec<u64>,
    /// Elements per cell.
    pub cell_width: u32,
}

impl Geometry {
    /// Number of parts.
    #[must_use]
    pub fn parts(&self) -> usize {
        self.part_lens.len()
    }

    /// Cells over all parts (saturating: `pp` comes from the server).
    #[must_use]
    pub fn total_cells(&self) -> u64 {
        self.part_lens
            .iter()
            .fold(0u64, |a, &l| a.saturating_add(l))
    }

    /// Position of a probe in the stacked array; `None` for an out-of-range part or position (ONR-005).
    #[must_use]
    pub fn flat_index(&self, p: &Probe) -> Option<u64> {
        let len = *self.part_lens.get(p.part as usize)?;
        if p.pos >= len {
            return None;
        }
        let before = self.part_lens[..p.part as usize]
            .iter()
            .try_fold(0u64, |a, &l| a.checked_add(l))?;
        before.checked_add(p.pos)
    }
}

/// Shape of a flat cell array: `cells` cells of `width` elements.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DbShape {
    /// Number of cells `N`.
    pub cells: u64,
    /// Elements per cell.
    pub width: u32,
    /// Element space.
    pub space: PlainSpace,
}

/// Shape of a PIR matrix: `rows x lanes` cells of `width` elements.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MatrixShape {
    /// Rows `rho`.
    pub rows: u32,
    /// Lanes `L`.
    pub lanes: u32,
    /// Elements per cell `w`.
    pub width: u32,
    /// Element space.
    pub space: PlainSpace,
}

impl MatrixShape {
    /// Cells `rho * L`.
    #[must_use]
    pub fn cells(&self) -> u64 {
        u64::from(self.rows) * u64::from(self.lanes)
    }

    /// Columns `omega = L * w`.
    #[must_use]
    pub fn omega(&self) -> u64 {
        u64::from(self.lanes) * u64::from(self.width)
    }

    /// THE layout convention of the framework: cell `i` is in row `i / L`, lane `i % L`.
    ///
    /// [`Error::IndexOutOfRange`] past `rho * L`.
    pub fn locate(&self, index: u64) -> Result<(u32, u32)> {
        if index >= self.cells() {
            return Err(Error::IndexOutOfRange {
                what: "cell",
                index,
                bound: self.cells(),
            });
        }
        let l = u64::from(self.lanes);
        let row = u32::try_from(index / l).map_err(|_| Error::invariant("row exceeds u32"))?;
        let lane = u32::try_from(index % l).map_err(|_| Error::invariant("lane exceeds u32"))?;
        Ok((row, lane))
    }
}

/// `x in Z_p^rho` for a linear-answer PIR (Def. 7). Owned (D19); validated against `rho` and `p` by the PIR.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum QueryVector {
    /// The unit vector `u_row`.
    Unit(u32),
    /// `(row, coefficient)` pairs: sorted by row, unique rows, nonzero coefficients.
    Sparse(Vec<(u32, u16)>),
    /// Exactly `rho` coefficients.
    Dense(Vec<u16>),
}

impl QueryVector {
    /// Check the vector against `rows` and the plaintext space (law N4): a coefficient `>= p`, a row `>= rows`, a
    /// `Dense` vector of the wrong length or a non-canonical `Sparse` vector is a typed error.
    ///
    /// Not part of the 04 listing; the testkit and every linear PIR need exactly this check.
    pub fn validate(&self, rows: u32, space: PlainSpace) -> Result<()> {
        let p = space.modulus();
        let coeff = |c: u16| -> Result<()> {
            if u32::from(c) >= p {
                Err(Error::ValueOutOfRange {
                    what: "query coefficient",
                    value: u64::from(c),
                    modulus: u64::from(p),
                })
            } else {
                Ok(())
            }
        };
        let row = |r: u32| -> Result<()> {
            if r >= rows {
                Err(Error::IndexOutOfRange {
                    what: "query row",
                    index: u64::from(r),
                    bound: u64::from(rows),
                })
            } else {
                Ok(())
            }
        };
        match self {
            QueryVector::Unit(r) => row(*r),
            QueryVector::Sparse(s) => {
                let mut prev: Option<u32> = None;
                for &(r, c) in s {
                    row(r)?;
                    coeff(c)?;
                    if c == 0 || prev.is_some_and(|q| q >= r) {
                        return Err(Error::invalid(
                            "sparse query vector must be sorted, unique and nonzero",
                        ));
                    }
                    prev = Some(r);
                }
                Ok(())
            }
            QueryVector::Dense(d) => {
                if d.len() != rows as usize {
                    return Err(Error::ShapeMismatch {
                        what: "dense query length",
                        expected: u64::from(rows),
                        got: u64::try_from(d.len()).unwrap_or(u64::MAX),
                    });
                }
                d.iter().try_for_each(|&c| coeff(c))
            }
        }
    }
}

/// Allocation ceiling in `u32` words, checked against the full product BEFORE allocating.
///
/// The unit is always stated at the call: [`Limits::check`] takes `u32` words, [`Limits::check_u16`] takes a count
/// of `u16` elements (cell elements, payload cells) and converts it, two elements per word rounded up. A site that
/// allocates several buffers at once sums them in words and checks once, so the ceiling bounds what is live
/// together, not each buffer alone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    /// The ceiling in `u32` words.
    pub max_buffer_words: u64,
}

impl Limits {
    /// 2^31 words (8 GiB), as in `lanepir-lwe`.
    pub const DEFAULT: Limits = Limits {
        max_buffer_words: 1 << 31,
    };

    /// `Ok` if `words` `u32` words are at most `max_buffer_words`, else [`Error::TooLarge`].
    pub fn check(&self, what: &'static str, words: u64) -> Result<()> {
        if words > self.max_buffer_words {
            Err(Error::TooLarge {
                what,
                words,
                max: self.max_buffer_words,
            })
        } else {
            Ok(())
        }
    }

    /// [`Limits::check`] for `elems` `u16` elements: `ceil(elems / 2)` words (the error reports words).
    pub fn check_u16(&self, what: &'static str, elems: u64) -> Result<()> {
        self.check(what, elems.div_ceil(2))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sp(k: u32) -> PlainSpace {
        PlainSpace::pow2(k).unwrap()
    }

    #[test]
    fn plain_space() {
        assert!(PlainSpace::pow2(0).is_err() && PlainSpace::pow2(17).is_err());
        assert_eq!(
            (sp(9).modulus(), sp(9).mask(), sp(16).mask()),
            (512, 511, u16::MAX)
        );
    }

    #[test]
    fn cell_array_validates() {
        assert!(CellArray::new(sp(3), 0, vec![]).is_err());
        assert!(CellArray::new(sp(3), 2, vec![1, 2, 3]).is_err());
        assert_eq!(
            CellArray::new(sp(3), 1, vec![8]).unwrap_err().kind(),
            crate::ErrorKind::ValueOutOfRange
        );
        let a = CellArray::new(sp(3), 2, vec![1, 2, 3, 4, 5, 6]).unwrap();
        assert_eq!(
            (a.len(), a.cell(2), a.cell(3)),
            (3, Some(&[5, 6][..]), None)
        );
        assert_eq!(a.cell(u64::MAX), None);
    }

    #[test]
    fn new_trusted_checks_the_shape_and_keeps_the_data() {
        assert!(CellArray::new_trusted(sp(3), 0, vec![]).is_err());
        assert!(CellArray::new_trusted(sp(3), 2, vec![1, 2, 3]).is_err());
        let a = CellArray::new_trusted(sp(3), 2, vec![1, 2, 3, 4, 5, 6]).unwrap();
        assert_eq!(a, CellArray::new(sp(3), 2, vec![1, 2, 3, 4, 5, 6]).unwrap());
    }

    #[test]
    fn matrix_reshape_and_lanes() {
        let a = CellArray::new(sp(4), 2, (0..10).collect()).unwrap(); // 5 cells
        let m = a.into_matrix(2).unwrap();
        assert_eq!((m.rows(), m.lanes(), m.omega()), (3, 2, 4));
        assert_eq!(m.as_slice().len(), 12);
        assert_eq!(m.row(1), Some(&[4, 5, 6, 7][..]));
        assert_eq!(m.row(3), None);
        let l1 = m.lane(1).unwrap();
        assert_eq!(
            (l1.rows(), l1.row(0), l1.row(1), l1.row(2)),
            (3, &[2, 3][..], &[6, 7][..], &[0, 0][..])
        );
        assert!(m.lane(2).is_none());
        let mut m = m;
        m.lane_mut(0).unwrap().row_mut(2).copy_from_slice(&[9, 9]);
        assert_eq!(m.row(2), Some(&[9, 9, 0, 0][..]));
        assert!(CellMatrix::new(sp(4), 3, 2, 2, vec![0; 11]).is_err());
    }

    #[test]
    fn relaxed_db_and_geometry() {
        let p = |n: usize| CellArray::new(sp(4), 1, (0..n as u16).collect()).unwrap();
        let db = RelaxedDb::new(vec![p(3), p(2)]).unwrap();
        assert_eq!(db.total_cells(), 5);
        assert_eq!(db.cell(&Probe { part: 1, pos: 1 }), Some(&[1][..]));
        assert_eq!(db.cell(&Probe { part: 2, pos: 0 }), None);
        let g = Geometry {
            part_lens: vec![3, 2],
            cell_width: 1,
        };
        assert_eq!(g.flat_index(&Probe { part: 1, pos: 1 }), Some(4));
        assert_eq!(g.flat_index(&Probe { part: 1, pos: 2 }), None);
        assert_eq!(g.flat_index(&Probe { part: 9, pos: 0 }), None);
        assert_eq!(db.flatten().unwrap().as_slice(), &[0, 1, 2, 0, 1]);
        assert!(RelaxedDb::new(vec![]).is_err());
        let w2 = CellArray::new(sp(4), 2, vec![0, 0]).unwrap();
        assert!(RelaxedDb::new(vec![p(1), w2]).is_err());
    }

    #[test]
    fn locate_and_vectors() {
        let s = MatrixShape {
            rows: 3,
            lanes: 4,
            width: 2,
            space: sp(8),
        };
        assert_eq!(
            (s.cells(), s.omega(), s.locate(7).unwrap()),
            (12, 8, (1, 3))
        );
        assert!(s.locate(12).is_err());
        assert!(QueryVector::Unit(2).validate(3, sp(8)).is_ok());
        assert!(QueryVector::Unit(3).validate(3, sp(8)).is_err());
        assert!(QueryVector::Dense(vec![0; 2]).validate(3, sp(8)).is_err());
        assert!(
            QueryVector::Dense(vec![256, 0, 0])
                .validate(3, sp(8))
                .is_err()
        );
        assert!(
            QueryVector::Sparse(vec![(0, 1), (2, 5)])
                .validate(3, sp(8))
                .is_ok()
        );
        assert!(
            QueryVector::Sparse(vec![(2, 1), (2, 5)])
                .validate(3, sp(8))
                .is_err()
        );
        assert!(
            QueryVector::Sparse(vec![(0, 0)])
                .validate(3, sp(8))
                .is_err()
        );
    }

    #[test]
    fn limits() {
        assert!(Limits::DEFAULT.check("a", 1 << 31).is_ok());
        assert_eq!(
            Limits::DEFAULT
                .check("a", (1 << 31) + 1)
                .unwrap_err()
                .kind(),
            crate::ErrorKind::TooLarge
        );
    }

    /// `check_u16` counts two elements per word, rounded up, and reports words.
    #[test]
    fn limits_u16_elements_are_half_as_many_words() {
        let l = Limits {
            max_buffer_words: 10,
        };
        assert!(l.check_u16("a", 20).is_ok());
        assert!(l.check_u16("a", 0).is_ok());
        for elems in [21, 22] {
            match l.check_u16("a", elems).unwrap_err() {
                Error::TooLarge {
                    words: 11, max: 10, ..
                } => {}
                e => panic!("{elems}: {e:?}"),
            }
        }
        assert!(l.check_u16("a", u64::MAX).is_err());
    }
}

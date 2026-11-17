// PORTED-FROM: simplepir pir/pir.c @ e9020b03bf2872c75b8954e749e32408b5db87ed (MIT)
// PORTED-FROM: simplepir pir/matrix.go @ e9020b03bf2872c75b8954e749e32408b5db87ed (MIT)
// Changed: safe scalar Rust. The C kernels (`matMul`, `matMulVec`, `matMulVecPacked`,
// `matMulTransposedPacked`, `transpose`) keep their loop structure and their 8-way blocking;
// the C reads and writes past the end of its arrays when `aRows` (resp. `bRows`) is not a multiple
// of 8 (the Go wrapper allocates `Rows + 8` and drops them), here the last block is simply shorter.
// Every accumulation is `u32` wrapping arithmetic (`q = 2^32`). The Go `Matrix` methods used by
// DoublePIR (`Transpose`, `Expand`, `ConcatCols`, `Squish`, `Contract`, `Round`, `Add`, `Sub`,
// `TransposeAndExpandAndConcatColsAndSquish`) are methods of `Matrix` with the same arithmetic;
// `MatrixRand`, `MatrixGaussian`, `Unsquish`, `Concat`, `SelectRows`, `RowsDeepCopy`, `SelectColumn`,
// `DropLastRows` and the printing helpers are not ported (the samplers of this crate replace the
// first two, the rest are plumbing the Rust code does with slices). Every Go `panic` on a bad
// dimension is a typed `Error`, checked before any loop; `MatrixMulVecPacked` and
// `MatrixMulTransposedPacked` require `basis == 10` and `compression == 3` (the Go test
// `compression != 3 && basis != 10` accepts a wrong value of one of them). `Squish` refuses a
// value that does not fit `basis` bits.

//! The kernels of DoublePIR: dense and packed (`squished`) matrix products over `Z_{2^32}`, and the
//! base-`p` decomposition (`Expand` / `Contract`) of the first-level answer and of the hint.
//!
//! A packed matrix stores `COMPRESSION = 3` entries of `BASIS = 10` bits in each `u32` word, so a
//! database over `Z_p` with `p <= 2^10` is read three entries per memory access (the online
//! computation is memory-bound).

use keyword_pir_core::{Error, Result};

use super::params::Params;

/// Bits per packed entry (`BASIS` in `pir.c`).
pub(crate) const BASIS: u32 = 10;
/// Entries per packed word (`COMPRESSION` in `pir.c`, `Squishing` in `database.go`).
pub(crate) const COMPRESSION: usize = 3;
/// The mask of one packed entry (`MASK`).
const MASK: u32 = (1 << BASIS) - 1;

/// A row-major matrix over `Z_{2^32}` (`Matrix` in `matrix.go`).
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Matrix {
    pub(crate) rows: usize,
    pub(crate) cols: usize,
    pub(crate) data: Vec<u32>,
}

/// Shape only: the buffer can hold secrets and up to 2^31 words.
impl core::fmt::Debug for Matrix {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "Matrix({} x {})", self.rows, self.cols)
    }
}

/// Wipes the buffer (a matrix that held a decrypted intermediate is wrapped in `Zeroizing`).
impl zeroize::Zeroize for Matrix {
    fn zeroize(&mut self) {
        self.data.zeroize();
    }
}

fn shape_error(what: &'static str, expected: usize, got: usize) -> Error {
    Error::ShapeMismatch {
        what,
        expected: keyword_pir_core::num::u64_of(expected),
        got: keyword_pir_core::num::u64_of(got),
    }
}

impl Matrix {
    /// `MatrixZeros`.
    pub(crate) fn zeros(rows: usize, cols: usize) -> Result<Self> {
        let len = rows
            .checked_mul(cols)
            .ok_or(Error::invariant("matrix size overflows usize"))?;
        Ok(Matrix {
            rows,
            cols,
            data: vec![0; len],
        })
    }

    /// A matrix over the given buffer; `data.len()` must be `rows * cols`.
    pub(crate) fn from_vec(rows: usize, cols: usize, data: Vec<u32>) -> Result<Self> {
        if rows.checked_mul(cols) != Some(data.len()) {
            return Err(shape_error(
                "matrix buffer",
                rows.saturating_mul(cols),
                data.len(),
            ));
        }
        Ok(Matrix { rows, cols, data })
    }

    /// `Get`; the caller has checked the indices.
    #[cfg(test)]
    pub(crate) fn get(&self, i: usize, j: usize) -> u32 {
        self.data[i * self.cols + j]
    }

    /// `Add(val)`: every entry plus `val`.
    pub(crate) fn add(&mut self, val: u32) {
        for x in &mut self.data {
            *x = x.wrapping_add(val);
        }
    }

    /// `Sub(val)`: every entry minus `val`.
    pub(crate) fn sub(&mut self, val: u32) {
        for x in &mut self.data {
            *x = x.wrapping_sub(val);
        }
    }

    /// `Transpose`.
    pub(crate) fn transpose(&mut self) {
        if self.cols == 1 || self.rows == 1 {
            core::mem::swap(&mut self.rows, &mut self.cols);
            return;
        }
        let mut out = vec![0u32; self.data.len()];
        transpose(&mut out, &self.data, self.rows, self.cols);
        self.data = out;
        core::mem::swap(&mut self.rows, &mut self.cols);
    }

    /// `Expand(mod, delta)`: represent every entry with `delta` base-`modulus` digits (least
    /// significant first, in consecutive rows) and map the digits from `[0, mod)` to
    /// `[-mod/2, mod/2)`.
    pub(crate) fn expand(&mut self, modulus: u32, delta: usize) -> Result<()> {
        if modulus < 2 || delta == 0 {
            return Err(Error::invalid("expand needs a modulus >= 2 and delta >= 1"));
        }
        let mut n = Matrix::zeros(self.rows * delta, self.cols)?;
        for i in 0..self.rows {
            for j in 0..self.cols {
                let mut val = self.data[i * self.cols + j];
                for f in 0..delta {
                    let new_val = val % modulus;
                    n.data[(i * delta + f) * self.cols + j] = new_val.wrapping_sub(modulus / 2);
                    val /= modulus;
                }
            }
        }
        *self = n;
        Ok(())
    }

    /// `ConcatCols(n)`: split the columns into `n` groups (`j mod n`) and stack the groups on top of
    /// each other, so `rows * n` rows and `cols / n` columns.
    pub(crate) fn concat_cols(&mut self, n: usize) -> Result<()> {
        if n == 1 {
            return Ok(());
        }
        if n == 0 || self.cols % n != 0 {
            return Err(Error::invalid(
                "concat_cols: n must divide the number of columns",
            ));
        }
        let mut m2 = Matrix::zeros(self.rows * n, self.cols / n)?;
        for i in 0..self.rows {
            for j in 0..self.cols {
                let col = j / n;
                let row = i + self.rows * (j % n);
                m2.data[row * m2.cols + col] = self.data[i * self.cols + j];
            }
        }
        *self = m2;
        Ok(())
    }

    /// `TransposeAndExpandAndConcatColsAndSquish(mod, delta, concat, basis, d)`: the second-level
    /// database built from the first-level answer, in one pass: transpose, expand into `delta`
    /// base-`mod` digits (here the digits stay in `[0, mod)`), `concat_cols(concat)`, then pack
    /// `d` columns per word with `basis` bits each.
    pub(crate) fn transpose_and_expand_and_concat_cols_and_squish(
        &mut self,
        modulus: u32,
        delta: usize,
        concat: usize,
        basis: u32,
        d: usize,
    ) -> Result<()> {
        if concat == 0 || self.rows % concat != 0 || d == 0 || modulus < 2 {
            return Err(Error::invalid(
                "bad input to transpose_and_expand_and_concat_cols_and_squish",
            ));
        }
        let out_rows = self.cols * delta * concat;
        let out_cols = (self.rows / concat).div_ceil(d);
        let mut n = Matrix::zeros(out_rows, out_cols)?;
        for j in 0..self.rows {
            for i in 0..self.cols {
                let mut val = self.data[i + j * self.cols];
                for f in 0..delta {
                    let new_val = val % modulus;
                    let r = (i * delta + f) + self.cols * delta * (j % concat);
                    let c = j / concat;
                    // `c % d < d <= 3` and `new_val < 2^basis`: the shifted digit stays in its field.
                    let packed = new_val << (basis * (c % d) as u32);
                    let cell = &mut n.data[r * n.cols + c / d];
                    *cell = cell.wrapping_add(packed);
                    val /= modulus;
                }
            }
        }
        *self = n;
        Ok(())
    }

    /// `Contract(mod, delta)`, the inverse of [`Matrix::expand`]: every `delta` consecutive rows
    /// (centered digits) become one entry.
    pub(crate) fn contract(&mut self, modulus: u32, delta: usize) -> Result<()> {
        if delta == 0 || self.rows % delta != 0 || modulus < 2 {
            return Err(Error::invalid(
                "contract: delta must divide the number of rows",
            ));
        }
        let modulus = u64::from(modulus);
        let mut n = Matrix::zeros(self.rows / delta, self.cols)?;
        for i in 0..n.rows {
            for j in 0..n.cols {
                // `Reconstruct_from_base_p` of the digits `(v + mod/2) mod mod`, truncated to `u32`.
                let mut res = 0u64;
                let mut coeff = 1u64;
                for f in 0..delta {
                    let v = u64::from(self.data[(i * delta + f) * self.cols + j]);
                    res = res.wrapping_add(coeff.wrapping_mul((v + modulus / 2) % modulus));
                    coeff = coeff.wrapping_mul(modulus);
                }
                n.data[i * n.cols + j] = res as u32;
            }
        }
        *self = n;
        Ok(())
    }

    /// `Squish(basis, delta)`: pack `delta` consecutive entries of a row into one word, `basis`
    /// bits each (entries must be below `2^basis`); the last word of a row is zero-padded.
    pub(crate) fn squish(&mut self, basis: u32, delta: usize) -> Result<()> {
        if delta == 0 || basis == 0 || basis as usize * delta > 32 {
            return Err(Error::invalid(
                "squish: delta entries of basis bits must fit a u32",
            ));
        }
        let mut n = Matrix::zeros(self.rows, self.cols.div_ceil(delta))?;
        for i in 0..n.rows {
            for j in 0..n.cols {
                for k in 0..delta {
                    if delta * j + k < self.cols {
                        let val = self.data[i * self.cols + delta * j + k];
                        if val >> basis != 0 {
                            return Err(Error::invariant(
                                "squish: an entry does not fit the basis",
                            ));
                        }
                        let cell = &mut n.data[i * n.cols + j];
                        *cell = cell.wrapping_add(val << (k as u32 * basis));
                    }
                }
            }
        }
        *self = n;
        Ok(())
    }

    /// `Round(p)`: every entry rounded to `Z_p` (`p.Round`).
    pub(crate) fn round(&mut self, p: &Params) {
        for x in &mut self.data {
            *x = p.round(u64::from(*x)) as u32;
        }
    }
}

/// `transpose` of `pir.c`: `out[j * rows + i] = in[i * cols + j]`.
fn transpose(out: &mut [u32], input: &[u32], rows: usize, cols: usize) {
    for i in 0..rows {
        for j in 0..cols {
            out[j * rows + i] = input[i * cols + j];
        }
    }
}

/// `MatrixMul`: `a * b`; a one-column `b` takes the vector path (`MatrixMulVec`).
pub(crate) fn mat_mul(a: &Matrix, b: &Matrix) -> Result<Matrix> {
    if b.cols == 1 {
        return mat_mul_vec(a, b);
    }
    if a.cols != b.rows {
        return Err(shape_error("matrix product", a.cols, b.rows));
    }
    let mut out = Matrix::zeros(a.rows, b.cols)?;
    mat_mul_c(&mut out.data, &a.data, &b.data, a.rows, a.cols, b.cols);
    Ok(out)
}

/// `matMul` of `pir.c`: `out += a * b`, `a` is `a_rows x a_cols`, `b` is `a_cols x b_cols`.
fn mat_mul_c(out: &mut [u32], a: &[u32], b: &[u32], a_rows: usize, a_cols: usize, b_cols: usize) {
    for i in 0..a_rows {
        let out_row = &mut out[b_cols * i..b_cols * (i + 1)];
        for k in 0..a_cols {
            let aik = a[a_cols * i + k];
            let b_row = &b[b_cols * k..b_cols * (k + 1)];
            for (o, &bkj) in out_row.iter_mut().zip(b_row) {
                *o = o.wrapping_add(aik.wrapping_mul(bkj));
            }
        }
    }
}

/// `MatrixMulVec`: `a * b` for a column vector `b` (`a.cols == b.rows`).
pub(crate) fn mat_mul_vec(a: &Matrix, b: &Matrix) -> Result<Matrix> {
    if b.cols != 1 {
        return Err(Error::invalid("the second argument is not a vector"));
    }
    if a.cols != b.rows {
        return Err(shape_error("matrix-vector product", a.cols, b.rows));
    }
    let mut out = Matrix::zeros(a.rows, 1)?;
    // `matMulVec` of `pir.c`.
    for i in 0..a.rows {
        let mut tmp = 0u32;
        for (&x, &y) in a.data[a.cols * i..a.cols * (i + 1)].iter().zip(&b.data) {
            tmp = tmp.wrapping_add(x.wrapping_mul(y));
        }
        out.data[i] = tmp;
    }
    Ok(out)
}

fn check_packing(basis: u32, compression: usize) -> Result<()> {
    if basis == BASIS && compression == COMPRESSION {
        Ok(())
    } else {
        Err(Error::invalid(
            "the packed kernels hard-code basis 10 and compression 3",
        ))
    }
}

/// `MatrixMulVecPacked`: `a * b` where `a` is packed (`a.cols * 3 == b.rows`) and `b` is a column.
pub(crate) fn mat_mul_vec_packed(
    a: &Matrix,
    b: &Matrix,
    basis: u32,
    compression: usize,
) -> Result<Matrix> {
    check_packing(basis, compression)?;
    if a.cols * compression != b.rows {
        return Err(shape_error(
            "packed matrix-vector product",
            a.cols * compression,
            b.rows,
        ));
    }
    if b.cols != 1 {
        return Err(Error::invalid("the second argument is not a vector"));
    }
    let mut out = Matrix::zeros(a.rows, 1)?;
    mat_mul_vec_packed_c(&mut out.data, &a.data, &b.data, a.rows, a.cols);
    Ok(out)
}

/// `matMulVecPacked` of `pir.c`: `out += a * b`, eight rows of `a` per pass over `b`.
fn mat_mul_vec_packed_c(out: &mut [u32], a: &[u32], b: &[u32], a_rows: usize, a_cols: usize) {
    if a_cols == 0 {
        return;
    }
    for (block, out_block) in a
        .chunks(8 * a_cols)
        .zip(out.chunks_mut(8))
        .take(a_rows.div_ceil(8))
    {
        let mut tmp = [0u32; 8];
        for (j, bj) in b.chunks_exact(COMPRESSION).enumerate() {
            for (r, t) in tmp.iter_mut().enumerate().take(out_block.len()) {
                let db = block[r * a_cols + j];
                *t = t
                    .wrapping_add((db & MASK).wrapping_mul(bj[0]))
                    .wrapping_add(((db >> BASIS) & MASK).wrapping_mul(bj[1]))
                    .wrapping_add(((db >> (2 * BASIS)) & MASK).wrapping_mul(bj[2]));
            }
        }
        for (o, t) in out_block.iter_mut().zip(tmp) {
            *o = o.wrapping_add(t);
        }
    }
}

/// `MatrixMulTransposedPacked`: `a * bᵀ` where `a` is packed (`a.cols * 3 == b.cols`).
pub(crate) fn mat_mul_transposed_packed(
    a: &Matrix,
    b: &Matrix,
    basis: u32,
    compression: usize,
) -> Result<Matrix> {
    check_packing(basis, compression)?;
    if a.cols * compression != b.cols {
        return Err(shape_error(
            "packed transposed product",
            a.cols * compression,
            b.cols,
        ));
    }
    let mut out = Matrix::zeros(a.rows, b.rows)?;
    mat_mul_transposed_packed_c(
        &mut out.data,
        &a.data,
        &b.data,
        a.rows,
        a.cols,
        b.rows,
        b.cols,
    );
    Ok(out)
}

/// `matMulTransposedPacked` of `pir.c`: `out += a * bᵀ`, with the two loop orders of the C code
/// (long database rows, short database rows with eight outputs at a time).
fn mat_mul_transposed_packed_c(
    out: &mut [u32],
    a: &[u32],
    b: &[u32],
    a_rows: usize,
    a_cols: usize,
    b_rows: usize,
    b_cols: usize,
) {
    if a_rows > a_cols {
        // when the database rows are long
        for i in 0..a_rows {
            for k in 0..a_cols {
                let db = a[i * a_cols + k];
                let val = db & MASK;
                let val2 = (db >> BASIS) & MASK;
                let val3 = (db >> (2 * BASIS)) & MASK;
                for j in 0..b_rows {
                    let o = &mut out[b_rows * i + j];
                    let b_at = k * COMPRESSION + j * b_cols;
                    *o = o
                        .wrapping_add(val.wrapping_mul(b[b_at]))
                        .wrapping_add(val2.wrapping_mul(b[b_at + 1]))
                        .wrapping_add(val3.wrapping_mul(b[b_at + 2]));
                }
            }
        }
    } else {
        // when the database rows are short
        let mut j = 0;
        while j < b_rows {
            let width = 8.min(b_rows - j);
            for i in 0..a_rows {
                let mut tmp = [0u32; 8];
                let mut ind2 = 0;
                for k in 0..a_cols {
                    let db = a[i * a_cols + k];
                    for m in 0..COMPRESSION {
                        let val = (db >> (m as u32 * BASIS)) & MASK;
                        for (t, acc) in tmp.iter_mut().enumerate().take(width) {
                            *acc = acc.wrapping_add(val.wrapping_mul(b[ind2 + (j + t) * b_cols]));
                        }
                        ind2 += 1;
                    }
                }
                for (t, acc) in tmp.iter().enumerate().take(width) {
                    out[b_rows * i + j + t] = *acc;
                }
            }
            j += 8;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A deterministic filler (xorshift), so the tests need no RNG crate.
    fn fill(len: usize, seed: u64, below: u64) -> Vec<u32> {
        let mut s = seed | 1;
        (0..len)
            .map(|_| {
                s ^= s << 13;
                s ^= s >> 7;
                s ^= s << 17;
                (s % below) as u32
            })
            .collect()
    }

    fn naive(a: &Matrix, b: &Matrix) -> Matrix {
        let mut out = Matrix::zeros(a.rows, b.cols).unwrap();
        for i in 0..a.rows {
            for k in 0..a.cols {
                for j in 0..b.cols {
                    let o = &mut out.data[i * b.cols + j];
                    *o = o.wrapping_add(a.get(i, k).wrapping_mul(b.get(k, j)));
                }
            }
        }
        out
    }

    fn unsquish(m: &Matrix, cols: usize) -> Matrix {
        let mut out = Matrix::zeros(m.rows, cols).unwrap();
        for i in 0..m.rows {
            for j in 0..cols {
                out.data[i * cols + j] = (m.get(i, j / 3) >> (10 * (j % 3) as u32)) & MASK;
            }
        }
        out
    }

    #[test]
    fn squish_and_the_packed_products_match_the_dense_ones() {
        // Shapes on both sides of 8 rows and with columns not a multiple of 3.
        for (rows, cols) in [
            (1usize, 1usize),
            (3, 7),
            (8, 9),
            (9, 8),
            (17, 13),
            (33, 5),
            (5, 40),
        ] {
            let dense = Matrix::from_vec(rows, cols, fill(rows * cols, 7, 1024)).unwrap();
            let mut packed = dense.clone();
            packed.squish(BASIS, COMPRESSION).unwrap();
            assert_eq!(packed.cols, cols.div_ceil(3));
            assert_eq!(
                unsquish(&packed, cols),
                dense,
                "squish round trip {rows}x{cols}"
            );

            // Vector: the vector is zero padded to three per packed column.
            let padded = packed.cols * 3;
            let mut v = fill(cols, 11, 1 << 32);
            v.resize(padded, 0);
            let v = Matrix::from_vec(padded, 1, v).unwrap();
            let mut dense_padded = Matrix::zeros(rows, padded).unwrap();
            for i in 0..rows {
                for j in 0..cols {
                    dense_padded.data[i * padded + j] = dense.get(i, j);
                }
            }
            let want = naive(&dense_padded, &v);
            assert_eq!(
                mat_mul_vec_packed(&packed, &v, BASIS, COMPRESSION).unwrap(),
                want
            );
            assert_eq!(mat_mul(&dense_padded, &v).unwrap(), want);

            // Transposed product, with `b_rows` on both sides of 8 (a_rows > a_cols and the reverse
            // are covered by the shapes above).
            for b_rows in [1usize, 7, 8, 12] {
                let b =
                    Matrix::from_vec(b_rows, padded, fill(b_rows * padded, 5, 1 << 32)).unwrap();
                let mut bt = b.clone();
                bt.transpose();
                let want = naive(&dense_padded, &bt);
                assert_eq!(
                    mat_mul_transposed_packed(&packed, &b, BASIS, COMPRESSION).unwrap(),
                    want,
                    "{rows}x{cols} times {b_rows} rows"
                );
            }
        }
    }

    #[test]
    fn expand_contract_round_trip() {
        for modulus in [2u32, 3, 256, 512, 929] {
            let data = fill(6 * 4, 3, 1 << 32);
            let delta = (32.0 / f64::from(modulus).log2()).ceil() as usize;
            let mut m = Matrix::from_vec(6, 4, data.clone()).unwrap();
            m.expand(modulus, delta).unwrap();
            assert_eq!((m.rows, m.cols), (6 * delta, 4));
            // Digits are centered: in [-mod/2, mod/2) as wrapped u32. `Round` leaves them in [0, mod).
            for x in &mut m.data {
                let v = (*x as i32).rem_euclid(modulus as i32);
                assert!(v >= 0 && (v as u32) < modulus);
                assert!(
                    (*x as i32) >= -((modulus / 2) as i32)
                        && (*x as i32) < (modulus - modulus / 2) as i32
                );
                *x = v as u32;
            }
            m.contract(modulus, delta).unwrap();
            assert_eq!(m.data, data, "p = {modulus}");
        }
    }

    #[test]
    fn concat_cols_and_the_fused_transform_agree() {
        // The fused function equals transpose, expand (uncentered), concat_cols, squish.
        let (rows, delta, concat, modulus) = (12usize, 4usize, 3usize, 256u32);
        let a1 = Matrix::from_vec(rows, 1, fill(rows, 9, 1 << 32)).unwrap();
        let mut fused = a1.clone();
        fused
            .transpose_and_expand_and_concat_cols_and_squish(modulus, delta, concat, BASIS, 3)
            .unwrap();

        let mut staged = a1.clone();
        staged.transpose();
        staged.expand(modulus, delta).unwrap();
        staged.add(modulus / 2); // un-center
        staged.concat_cols(concat).unwrap();
        staged.squish(BASIS, 3).unwrap();
        assert_eq!(fused, staged);
        assert_eq!(
            (fused.rows, fused.cols),
            (delta * concat, (rows / concat).div_ceil(3))
        );
    }

    #[test]
    fn bad_dimensions_are_errors_not_panics() {
        let a = Matrix::zeros(2, 3).unwrap();
        let b = Matrix::zeros(4, 2).unwrap();
        assert!(mat_mul(&a, &b).is_err());
        assert!(mat_mul_vec(&a, &b).is_err());
        let v = Matrix::zeros(10, 1).unwrap();
        assert!(mat_mul_vec_packed(&a, &v, BASIS, COMPRESSION).is_err());
        let ok = Matrix::zeros(9, 1).unwrap();
        assert!(
            mat_mul_vec_packed(&a, &ok, 9, COMPRESSION).is_err(),
            "basis is hard-coded"
        );
        assert!(
            mat_mul_vec_packed(&a, &ok, BASIS, 2).is_err(),
            "compression is hard-coded"
        );
        assert!(mat_mul_transposed_packed(&a, &b, BASIS, COMPRESSION).is_err());
        let mut m = Matrix::zeros(2, 3).unwrap();
        assert!(m.concat_cols(2).is_err());
        assert!(m.concat_cols(0).is_err());
        assert!(m.contract(8, 4).is_err());
        assert!(m.expand(1, 4).is_err());
        let mut big = Matrix::from_vec(1, 1, vec![1024]).unwrap();
        assert!(big.squish(BASIS, 3).is_err(), "an entry above the basis");
        assert!(Matrix::from_vec(2, 2, vec![0; 3]).is_err());
        assert!(Matrix::zeros(usize::MAX, 2).is_err());
        let mut odd = Matrix::zeros(5, 1).unwrap();
        assert!(
            odd.transpose_and_expand_and_concat_cols_and_squish(256, 4, 2, BASIS, 3)
                .is_err()
        );
    }
}

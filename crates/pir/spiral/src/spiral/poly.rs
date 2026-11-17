// PORTED-FROM: interleaved-bff-pir crates/ibff-spiral/src/spiral/poly.rs @ 7e440a716e416635608548d506045081bfbf953b (MIT, Copyright (c) 2023, Blyss Inc.)
// Changed: rand 0.10 / rand_core 0.10: `Rng` is `keyword_pir_core::rand_core::Rng`; `random_rng` takes one
// `rng.next_u64()` per coefficient instead of `rng.sample_iter(StandardUniform)` (the same stream, no `rand`
// dependency). `random_rng` stays `T: Rng + ?Sized`: it only produces uniform public (mask) values. The
// `ibff_spiral` paths of the kept header below are `keyword_pir_spiral` here.
// PORTED-FROM: blyssprivacy/sdk lib/spiral-rs/src/poly.rs @ fdb7206 (MIT, Copyright (c) 2023, Blyss Inc.)
// Changed:
//  - `crate::` paths become `crate::spiral::` (the vendored modules live under
//    `ibff_spiral::spiral`); rustfmt line wrapping only.
//  - Safe, scalar, single-threaded: the AVX2 intrinsics (`multiply_add_poly_avx`, the AVX2
//    `multiply`) and their cfg gates are removed, only the scalar twin stays; `AlignedMemory64`
//    (hand-rolled `alloc` with `unsafe`) is replaced by `Vec<u64>` (the alignment only served the
//    AVX2 loads); a debug `println!` loop in a test is dropped.
//  - Ported to rand 0.9 (`rand::distr::StandardUniform`); the ambient-randomness
//    `PolyMatrix::random` (`thread_rng`) is removed, `random_rng` takes any (possibly unsized)
//    `Rng` and stays.
//  - No lifetime parameters: `PolyMatrixRaw`/`PolyMatrixNTT` own a `Params` handle instead of
//    borrowing `&'a Params` (an `Arc` clone per matrix), so keys, public parameters and queries
//    can be stored in lifetime-free `AdditivePir` associated types. Same arithmetic.

use keyword_pir_core::rand_core::Rng;
use rand_chacha::ChaCha20Rng;
use std::cell::RefCell;
use std::ops::{Add, Mul, Neg};

use crate::spiral::{arith::*, discrete_gaussian::*, ntt::*, params::*, util::*};

const SCRATCH_SPACE: usize = 8192;
thread_local!(static SCRATCH: RefCell<Vec<u64>> = RefCell::new(vec![0u64; SCRATCH_SPACE]));

pub trait PolyMatrix {
    fn is_ntt(&self) -> bool;
    fn get_rows(&self) -> usize;
    fn get_cols(&self) -> usize;
    fn get_params(&self) -> &Params;
    fn num_words(&self) -> usize;
    fn zero(params: &Params, rows: usize, cols: usize) -> Self;
    fn random_rng<T: Rng + ?Sized>(params: &Params, rows: usize, cols: usize, rng: &mut T) -> Self;
    fn as_slice(&self) -> &[u64];
    fn as_mut_slice(&mut self) -> &mut [u64];
    fn zero_out(&mut self) {
        for item in self.as_mut_slice() {
            *item = 0;
        }
    }
    fn get_poly(&self, row: usize, col: usize) -> &[u64] {
        let num_words = self.num_words();
        let start = (row * self.get_cols() + col) * num_words;
        &self.as_slice()[start..start + num_words]
    }
    fn get_poly_mut(&mut self, row: usize, col: usize) -> &mut [u64] {
        let num_words = self.num_words();
        let start = (row * self.get_cols() + col) * num_words;
        &mut self.as_mut_slice()[start..start + num_words]
    }
    fn copy_into(&mut self, p: &Self, target_row: usize, target_col: usize) {
        assert!(target_row < self.get_rows());
        assert!(target_col < self.get_cols());
        assert!(target_row + p.get_rows() <= self.get_rows());
        assert!(target_col + p.get_cols() <= self.get_cols());
        for r in 0..p.get_rows() {
            for c in 0..p.get_cols() {
                let pol_src = p.get_poly(r, c);
                let pol_dst = self.get_poly_mut(target_row + r, target_col + c);
                pol_dst.copy_from_slice(pol_src);
            }
        }
    }

    fn submatrix(&self, target_row: usize, target_col: usize, rows: usize, cols: usize) -> Self;
    fn pad_top(&self, pad_rows: usize) -> Self;
}

pub struct PolyMatrixRaw {
    pub params: Params,
    pub rows: usize,
    pub cols: usize,
    pub data: Vec<u64>,
}

pub struct PolyMatrixNTT {
    pub params: Params,
    pub rows: usize,
    pub cols: usize,
    pub data: Vec<u64>,
}

impl PolyMatrix for PolyMatrixRaw {
    fn is_ntt(&self) -> bool {
        false
    }
    fn get_rows(&self) -> usize {
        self.rows
    }
    fn get_cols(&self) -> usize {
        self.cols
    }
    fn get_params(&self) -> &Params {
        &self.params
    }
    fn as_slice(&self) -> &[u64] {
        self.data.as_slice()
    }
    fn as_mut_slice(&mut self) -> &mut [u64] {
        self.data.as_mut_slice()
    }
    fn num_words(&self) -> usize {
        self.params.poly_len
    }
    fn zero(params: &Params, rows: usize, cols: usize) -> PolyMatrixRaw {
        let num_coeffs = rows * cols * params.poly_len;
        let data = vec![0u64; num_coeffs];
        PolyMatrixRaw {
            params: params.clone(),
            rows,
            cols,
            data,
        }
    }
    fn random_rng<T: Rng + ?Sized>(params: &Params, rows: usize, cols: usize, rng: &mut T) -> Self {
        let mut out = PolyMatrixRaw::zero(params, rows, cols);
        for r in 0..rows {
            for c in 0..cols {
                for i in 0..params.poly_len {
                    let val: u64 = rng.next_u64();
                    out.get_poly_mut(r, c)[i] = val % params.modulus;
                }
            }
        }
        out
    }
    fn pad_top(&self, pad_rows: usize) -> Self {
        let mut padded = Self::zero(&self.params, self.rows + pad_rows, self.cols);
        padded.copy_into(&self, pad_rows, 0);
        padded
    }
    fn submatrix(&self, target_row: usize, target_col: usize, rows: usize, cols: usize) -> Self {
        let mut m = Self::zero(&self.params, rows, cols);
        assert!(target_row < self.rows);
        assert!(target_col < self.cols);
        assert!(target_row + rows <= self.rows);
        assert!(target_col + cols <= self.cols);
        for r in 0..rows {
            for c in 0..cols {
                let pol_src = self.get_poly(target_row + r, target_col + c);
                let pol_dst = m.get_poly_mut(r, c);
                pol_dst.copy_from_slice(pol_src);
            }
        }
        m
    }
}

impl Clone for PolyMatrixRaw {
    fn clone(&self) -> Self {
        PolyMatrixRaw {
            params: self.params.clone(),
            rows: self.rows,
            cols: self.cols,
            data: self.data.clone(),
        }
    }
}

impl PolyMatrixRaw {
    pub fn identity(params: &Params, rows: usize, cols: usize) -> PolyMatrixRaw {
        let num_coeffs = rows * cols * params.poly_len;
        let mut data = vec![0u64; num_coeffs];
        for r in 0..rows {
            let c = r;
            let idx = r * cols * params.poly_len + c * params.poly_len;
            data[idx] = 1;
        }
        PolyMatrixRaw {
            params: params.clone(),
            rows,
            cols,
            data,
        }
    }

    pub fn noise(
        params: &Params,
        rows: usize,
        cols: usize,
        dg: &DiscreteGaussian,
        rng: &mut ChaCha20Rng,
    ) -> Self {
        let mut out = PolyMatrixRaw::zero(params, rows, cols);
        dg.sample_matrix(&mut out, rng);
        out
    }

    pub fn ntt(&self) -> PolyMatrixNTT {
        to_ntt_alloc(&self)
    }

    pub fn reduce_mod(&mut self, modulus: u64) {
        for r in 0..self.rows {
            for c in 0..self.cols {
                for z in 0..self.params.poly_len {
                    self.get_poly_mut(r, c)[z] %= modulus;
                }
            }
        }
    }

    pub fn apply_func<F: Fn(u64) -> u64>(&mut self, func: F) {
        for r in 0..self.rows {
            for c in 0..self.cols {
                let pol_mut = self.get_poly_mut(r, c);
                for el in pol_mut {
                    *el = func(*el);
                }
            }
        }
    }

    pub fn to_vec(&self, modulus_bits: usize, num_coeffs: usize) -> Vec<u8> {
        let sz_bits = self.rows * self.cols * num_coeffs * modulus_bits;
        let sz_bytes = f64::ceil((sz_bits as f64) / 8f64) as usize + 32;
        let sz_bytes_roundup_16 = ((sz_bytes + 15) / 16) * 16;
        let mut data = vec![0u8; sz_bytes_roundup_16];
        let mut bit_offs = 0;
        for r in 0..self.rows {
            for c in 0..self.cols {
                for z in 0..num_coeffs {
                    write_arbitrary_bits(
                        data.as_mut_slice(),
                        self.get_poly(r, c)[z],
                        bit_offs,
                        modulus_bits,
                    );
                    bit_offs += modulus_bits;
                }
                // round bit_offs down to nearest byte boundary
                bit_offs = (bit_offs / 8) * 8
            }
        }
        data
    }

    pub fn single_value(params: &Params, value: u64) -> PolyMatrixRaw {
        let mut out = Self::zero(params, 1, 1);
        out.data[0] = value;
        out
    }
}

impl PolyMatrix for PolyMatrixNTT {
    fn is_ntt(&self) -> bool {
        true
    }
    fn get_rows(&self) -> usize {
        self.rows
    }
    fn get_cols(&self) -> usize {
        self.cols
    }
    fn get_params(&self) -> &Params {
        &self.params
    }
    fn as_slice(&self) -> &[u64] {
        self.data.as_slice()
    }
    fn as_mut_slice(&mut self) -> &mut [u64] {
        self.data.as_mut_slice()
    }
    fn num_words(&self) -> usize {
        self.params.poly_len * self.params.crt_count
    }
    fn zero(params: &Params, rows: usize, cols: usize) -> PolyMatrixNTT {
        let num_coeffs = rows * cols * params.poly_len * params.crt_count;
        let data = vec![0u64; num_coeffs];
        PolyMatrixNTT {
            params: params.clone(),
            rows,
            cols,
            data,
        }
    }
    fn random_rng<T: Rng + ?Sized>(params: &Params, rows: usize, cols: usize, rng: &mut T) -> Self {
        let mut out = PolyMatrixNTT::zero(params, rows, cols);
        for r in 0..rows {
            for c in 0..cols {
                for i in 0..params.crt_count {
                    for j in 0..params.poly_len {
                        let idx = calc_index(&[i, j], &[params.crt_count, params.poly_len]);
                        let val: u64 = rng.next_u64();
                        out.get_poly_mut(r, c)[idx] = val % params.moduli[i];
                    }
                }
            }
        }
        out
    }
    fn pad_top(&self, pad_rows: usize) -> Self {
        let mut padded = Self::zero(&self.params, self.rows + pad_rows, self.cols);
        padded.copy_into(&self, pad_rows, 0);
        padded
    }

    fn submatrix(&self, target_row: usize, target_col: usize, rows: usize, cols: usize) -> Self {
        let mut m = Self::zero(&self.params, rows, cols);
        assert!(target_row < self.rows);
        assert!(target_col < self.cols);
        assert!(target_row + rows <= self.rows);
        assert!(target_col + cols <= self.cols);
        for r in 0..rows {
            for c in 0..cols {
                let pol_src = self.get_poly(target_row + r, target_col + c);
                let pol_dst = m.get_poly_mut(r, c);
                pol_dst.copy_from_slice(pol_src);
            }
        }
        m
    }
}

impl Clone for PolyMatrixNTT {
    fn clone(&self) -> Self {
        PolyMatrixNTT {
            params: self.params.clone(),
            rows: self.rows,
            cols: self.cols,
            data: self.data.clone(),
        }
    }
}

impl PolyMatrixNTT {
    pub fn raw(&self) -> PolyMatrixRaw {
        from_ntt_alloc(&self)
    }
}

pub fn shift_rows_by_one(inp: &PolyMatrixNTT) -> PolyMatrixNTT {
    if inp.rows == 1 {
        return inp.clone();
    }

    let all_but_last_row = inp.submatrix(0, 0, inp.rows - 1, inp.cols);
    let last_row = inp.submatrix(inp.rows - 1, 0, 1, inp.cols);
    let out = stack_ntt(&last_row, &all_but_last_row);
    out
}

pub fn multiply_poly(params: &Params, res: &mut [u64], a: &[u64], b: &[u64]) {
    for c in 0..params.crt_count {
        for i in 0..params.poly_len {
            let idx = c * params.poly_len + i;
            res[idx] = multiply_modular(params, a[idx], b[idx], c);
        }
    }
}

pub fn multiply_add_poly(params: &Params, res: &mut [u64], a: &[u64], b: &[u64]) {
    for c in 0..params.crt_count {
        for i in 0..params.poly_len {
            let idx = c * params.poly_len + i;
            res[idx] = multiply_add_modular(params, a[idx], b[idx], res[idx], c);
        }
    }
}

pub fn add_poly(params: &Params, res: &mut [u64], a: &[u64], b: &[u64]) {
    for c in 0..params.crt_count {
        for i in 0..params.poly_len {
            let idx = c * params.poly_len + i;
            res[idx] = add_modular(params, a[idx], b[idx], c);
        }
    }
}

pub fn add_poly_into(params: &Params, res: &mut [u64], a: &[u64]) {
    for c in 0..params.crt_count {
        for i in 0..params.poly_len {
            let idx = c * params.poly_len + i;
            res[idx] = add_modular(params, res[idx], a[idx], c);
        }
    }
}

pub fn invert_poly(params: &Params, res: &mut [u64], a: &[u64]) {
    for i in 0..params.poly_len {
        res[i] = params.modulus - a[i];
    }
}

pub fn automorph_poly(params: &Params, res: &mut [u64], a: &[u64], t: usize) {
    let poly_len = params.poly_len;
    for i in 0..poly_len {
        let num = (i * t) / poly_len;
        let rem = (i * t) % poly_len;

        if num % 2 == 0 {
            res[rem] = a[i];
        } else {
            res[rem] = params.modulus - a[i];
        }
    }
}

pub fn modular_reduce(params: &Params, res: &mut [u64]) {
    for c in 0..params.crt_count {
        for i in 0..params.poly_len {
            let idx = c * params.poly_len + i;
            res[idx] = barrett_coeff_u64(params, res[idx], c);
        }
    }
}

pub fn multiply(res: &mut PolyMatrixNTT, a: &PolyMatrixNTT, b: &PolyMatrixNTT) {
    assert!(res.rows == a.rows);
    assert!(res.cols == b.cols);
    assert!(a.cols == b.rows);

    let params = &res.params.clone();
    for i in 0..a.rows {
        for j in 0..b.cols {
            for z in 0..params.poly_len * params.crt_count {
                res.get_poly_mut(i, j)[z] = 0;
            }
            for k in 0..a.cols {
                let params = &res.params.clone();
                let res_poly = res.get_poly_mut(i, j);
                let pol1 = a.get_poly(i, k);
                let pol2 = b.get_poly(k, j);
                multiply_add_poly(params, res_poly, pol1, pol2);
            }
        }
    }
}

pub fn add(res: &mut PolyMatrixNTT, a: &PolyMatrixNTT, b: &PolyMatrixNTT) {
    assert!(res.rows == a.rows);
    assert!(res.cols == a.cols);
    assert!(a.rows == b.rows);
    assert!(a.cols == b.cols);

    let params = &res.params.clone();
    for i in 0..a.rows {
        for j in 0..a.cols {
            let res_poly = res.get_poly_mut(i, j);
            let pol1 = a.get_poly(i, j);
            let pol2 = b.get_poly(i, j);
            add_poly(params, res_poly, pol1, pol2);
        }
    }
}

pub fn add_into(res: &mut PolyMatrixNTT, a: &PolyMatrixNTT) {
    assert!(res.rows == a.rows);
    assert!(res.cols == a.cols);

    let params = &res.params.clone();
    for i in 0..res.rows {
        for j in 0..res.cols {
            let res_poly = res.get_poly_mut(i, j);
            let pol2 = a.get_poly(i, j);
            add_poly_into(params, res_poly, pol2);
        }
    }
}

pub fn add_into_at(res: &mut PolyMatrixNTT, a: &PolyMatrixNTT, t_row: usize, t_col: usize) {
    let params = &res.params.clone();
    for i in 0..a.rows {
        for j in 0..a.cols {
            let res_poly = res.get_poly_mut(t_row + i, t_col + j);
            let pol2 = a.get_poly(i, j);
            add_poly_into(params, res_poly, pol2);
        }
    }
}

pub fn invert(res: &mut PolyMatrixRaw, a: &PolyMatrixRaw) {
    assert!(res.rows == a.rows);
    assert!(res.cols == a.cols);

    let params = &res.params.clone();
    for i in 0..a.rows {
        for j in 0..a.cols {
            let res_poly = res.get_poly_mut(i, j);
            let pol1 = a.get_poly(i, j);
            invert_poly(params, res_poly, pol1);
        }
    }
}

pub fn automorph(res: &mut PolyMatrixRaw, a: &PolyMatrixRaw, t: usize) {
    assert!(res.rows == a.rows);
    assert!(res.cols == a.cols);

    let params = &res.params.clone();
    for i in 0..a.rows {
        for j in 0..a.cols {
            let res_poly = res.get_poly_mut(i, j);
            let pol1 = a.get_poly(i, j);
            automorph_poly(params, res_poly, pol1, t);
        }
    }
}

pub fn automorph_alloc(a: &PolyMatrixRaw, t: usize) -> PolyMatrixRaw {
    let mut res = PolyMatrixRaw::zero(&a.params, a.rows, a.cols);
    automorph(&mut res, a, t);
    res
}

pub fn stack(a: &PolyMatrixRaw, b: &PolyMatrixRaw) -> PolyMatrixRaw {
    assert_eq!(a.cols, b.cols);
    let mut c = PolyMatrixRaw::zero(&a.params, a.rows + b.rows, a.cols);
    c.copy_into(a, 0, 0);
    c.copy_into(b, a.rows, 0);
    c
}

pub fn stack_ntt(a: &PolyMatrixNTT, b: &PolyMatrixNTT) -> PolyMatrixNTT {
    assert_eq!(a.cols, b.cols);
    let mut c = PolyMatrixNTT::zero(&a.params, a.rows + b.rows, a.cols);
    c.copy_into(a, 0, 0);
    c.copy_into(b, a.rows, 0);
    c
}

pub fn scalar_multiply(res: &mut PolyMatrixNTT, a: &PolyMatrixNTT, b: &PolyMatrixNTT) {
    assert_eq!(a.rows, 1);
    assert_eq!(a.cols, 1);

    let params = &res.params.clone();
    let pol2 = a.get_poly(0, 0);
    for i in 0..b.rows {
        for j in 0..b.cols {
            let res_poly = res.get_poly_mut(i, j);
            let pol1 = b.get_poly(i, j);
            multiply_poly(params, res_poly, pol1, pol2);
        }
    }
}

pub fn scalar_multiply_alloc(a: &PolyMatrixNTT, b: &PolyMatrixNTT) -> PolyMatrixNTT {
    let mut res = PolyMatrixNTT::zero(&b.params, b.rows, b.cols);
    scalar_multiply(&mut res, a, b);
    res
}

pub fn single_poly(params: &Params, val: u64) -> PolyMatrixRaw {
    let mut res = PolyMatrixRaw::zero(params, 1, 1);
    res.get_poly_mut(0, 0)[0] = val;
    res
}

fn reduce_copy(params: &Params, out: &mut [u64], inp: &[u64]) {
    for n in 0..params.crt_count {
        for z in 0..params.poly_len {
            out[n * params.poly_len + z] = barrett_coeff_u64(params, inp[z], n);
        }
    }
}

pub fn to_ntt(a: &mut PolyMatrixNTT, b: &PolyMatrixRaw) {
    let params = &a.params.clone();
    for r in 0..a.rows {
        for c in 0..a.cols {
            let pol_src = b.get_poly(r, c);
            let pol_dst = a.get_poly_mut(r, c);
            reduce_copy(params, pol_dst, pol_src);
            ntt_forward(params, pol_dst);
        }
    }
}

pub fn to_ntt_no_reduce(a: &mut PolyMatrixNTT, b: &PolyMatrixRaw) {
    let params = &a.params.clone();
    for r in 0..a.rows {
        for c in 0..a.cols {
            let pol_src = b.get_poly(r, c);
            let pol_dst = a.get_poly_mut(r, c);
            for n in 0..params.crt_count {
                let idx = n * params.poly_len;
                pol_dst[idx..idx + params.poly_len].copy_from_slice(pol_src);
            }
            ntt_forward(params, pol_dst);
        }
    }
}

pub fn to_ntt_alloc(b: &PolyMatrixRaw) -> PolyMatrixNTT {
    let mut a = PolyMatrixNTT::zero(&b.params, b.rows, b.cols);
    to_ntt(&mut a, b);
    a
}

pub fn from_ntt(a: &mut PolyMatrixRaw, b: &PolyMatrixNTT) {
    let params = &a.params.clone();
    SCRATCH.with(|scratch_cell| {
        let scratch_vec = &mut *scratch_cell.borrow_mut();
        let scratch = scratch_vec.as_mut_slice();
        for r in 0..a.rows {
            for c in 0..a.cols {
                let pol_src = b.get_poly(r, c);
                let pol_dst = a.get_poly_mut(r, c);
                scratch[0..pol_src.len()].copy_from_slice(pol_src);
                ntt_inverse(params, scratch);
                for z in 0..params.poly_len {
                    pol_dst[z] = params.crt_compose(scratch, z);
                }
            }
        }
    });
}

pub fn from_ntt_alloc(b: &PolyMatrixNTT) -> PolyMatrixRaw {
    let mut a = PolyMatrixRaw::zero(&b.params, b.rows, b.cols);
    from_ntt(&mut a, b);
    a
}

impl Neg for &PolyMatrixRaw {
    type Output = PolyMatrixRaw;

    fn neg(self) -> Self::Output {
        let mut out = PolyMatrixRaw::zero(&self.params, self.rows, self.cols);
        invert(&mut out, self);
        out
    }
}

impl Mul for &PolyMatrixNTT {
    type Output = PolyMatrixNTT;

    fn mul(self, rhs: Self) -> Self::Output {
        let mut out = PolyMatrixNTT::zero(&self.params, self.rows, rhs.cols);
        multiply(&mut out, self, rhs);
        out
    }
}

impl Add for &PolyMatrixNTT {
    type Output = PolyMatrixNTT;

    fn add(self, rhs: Self) -> Self::Output {
        let mut out = PolyMatrixNTT::zero(&self.params, self.rows, self.cols);
        add(&mut out, self, rhs);
        out
    }
}

#[cfg(test)]
mod test {
    use super::*;

    fn get_params() -> Params {
        get_test_params()
    }

    fn assert_all_zero(a: &[u64]) {
        for i in a {
            assert_eq!(*i, 0);
        }
    }

    #[test]
    fn sets_all_zeros() {
        let params = get_params();
        let m1 = PolyMatrixNTT::zero(&params, 2, 1);
        assert_all_zero(m1.as_slice());
    }

    #[test]
    fn multiply_correctness() {
        let params = get_params();
        let m1 = PolyMatrixNTT::zero(&params, 2, 1);
        let m2 = PolyMatrixNTT::zero(&params, 3, 2);
        let m3 = &m2 * &m1;
        assert_all_zero(m3.as_slice());
    }

    #[test]
    fn full_multiply_correctness() {
        let params = get_params();
        let mut m1 = PolyMatrixRaw::zero(&params, 1, 1);
        let mut m2 = PolyMatrixRaw::zero(&params, 1, 1);
        m1.get_poly_mut(0, 0)[1] = 100;
        m2.get_poly_mut(0, 0)[1] = 7;
        let m1_ntt = to_ntt_alloc(&m1);
        let m2_ntt = to_ntt_alloc(&m2);
        let m3_ntt = &m1_ntt * &m2_ntt;
        let m3 = from_ntt_alloc(&m3_ntt);
        assert_eq!(m3.get_poly(0, 0)[2], 700);
    }

    #[test]
    fn to_vec_correctness() {
        let params = get_params();
        let mut m1 = PolyMatrixRaw::zero(&params, 1, 1);
        for i in 0..params.poly_len {
            m1.data[i] = 1;
        }
        let modulus_bits = 9;
        let v = m1.to_vec(modulus_bits, params.poly_len);
        let mut bit_offs = 0;
        for i in 0..params.poly_len {
            let val = read_arbitrary_bits(v.as_slice(), bit_offs, modulus_bits);
            assert_eq!(m1.data[i], val);
            bit_offs += modulus_bits;
        }
    }
}

// PORTED-FROM: menonsamir/ypir src/util.rs @ a73e550 (MIT, Copyright (c) 2024, Samir Menon)
// Changed: `negacyclic_perm`, `negacyclic_matrix` (tests only), `reduce_copy`, `add_into_no_reduce`,
// `add_into_at_no_reduce` and `modular_reduce_poly` are the reference's; `scalar_multiply_avx` is
// `scalar_multiply_no_reduce`. The matrices are the lifetime-free `PolyMatrix*` of the vendored `spiral` module.
// Not ported: `concat_horizontal`, `get_negacylic`, `is_avx`, `test_params`, `multiply_matrices_raw_not_transposed`
// as library code (standard-YPIR and test helpers; the last one is in the tests below, without `get_unchecked`),
// the SIMD-feature gates. The five functions the reference takes from its `spiral-rs` fork and the vendored
// `spiral` module lacks follow the header below: `multiply_no_reduce`, `multiply_poly_avx` (here
// `multiply_poly_no_reduce`), `multiply_add_poly_avx` (`multiply_add_poly_no_reduce`), `from_ntt_scratch` and
// `automorph_poly_uncrtd`; the `_avx` variants lose their AVX2 intrinsics and are plain `u64` loops (the operands
// are NTT residues below `2^28`, so the 32-bit multiply of `_mm256_mul_epu32` is the same as a `u64` product, and
// `debug_assert` says so). `negacyclic_perm` asserts `shift < len` instead of reading out of bounds. The `spiral`
// module of this crate is not changed.
// PORTED-FROM: menonsamir/spiral-rs src/poly.rs @ 335aebf (MIT, Copyright (c) 2023, Samir Menon; the fork of
// blyssprivacy/sdk lib/spiral-rs, MIT, Copyright (c) 2023, Blyss Inc.). The commit the reference pins (6929441) is not
// in the local clone; the five functions are the ones of the clone, which the T2 diff found equal in the call surface.

use crate::spiral::arith::barrett_coeff_u64;
use crate::spiral::ntt::ntt_inverse;
use crate::spiral::params::Params;
use crate::spiral::poly::{PolyMatrix, PolyMatrixNTT, PolyMatrixRaw};

/// `a` negacyclically shifted by `shift`: `out[i] = a[shift - i]` for `i <= shift`, `out[i] = -a[n - (i - shift)]`
/// after. `shift = 0` gives `(a_0, -a_{n-1}, ..., -a_1)`.
pub fn negacyclic_perm(a: &[u64], shift: usize, modulus: u64) -> Vec<u64> {
    let n = a.len();
    assert!(shift < n);
    let mut out = vec![0u64; n];

    for i in 0..shift + 1 {
        out[i] = a[shift - i];
    }

    for i in shift + 1..n {
        out[i] = modulus - (a[n - (i - shift)] % modulus);
        if out[i] == modulus {
            out[i] = 0;
        }
    }

    out
}

/// Copy `inp` (`poly_len` coefficients below `2^64`) into each CRT limb of `out`, reduced by that limb's modulus.
pub fn reduce_copy(params: &Params, out: &mut [u64], inp: &[u64]) {
    for n in 0..params.crt_count {
        for z in 0..params.poly_len {
            out[n * params.poly_len + z] = barrett_coeff_u64(params, inp[z], n);
        }
    }
}

/// `res += a` word by word, no modular reduction (the caller bounds the growth).
pub fn add_into_no_reduce(res: &mut PolyMatrixNTT, a: &PolyMatrixNTT) {
    assert!(res.rows == a.rows);
    assert!(res.cols == a.cols);

    for i in 0..res.rows {
        for j in 0..res.cols {
            let res_poly = res.get_poly_mut(i, j);
            let pol2 = a.get_poly(i, j);
            for (res_poly, pol2) in res_poly.iter_mut().zip(pol2.iter()) {
                *res_poly += *pol2;
            }
        }
    }
}

/// `res[t_row.., t_col..] += a` word by word, no modular reduction.
pub fn add_into_at_no_reduce(
    res: &mut PolyMatrixNTT,
    a: &PolyMatrixNTT,
    t_row: usize,
    t_col: usize,
) {
    let params = res.params.clone();
    for i in 0..a.rows {
        for j in 0..a.cols {
            let res_poly = res.get_poly_mut(t_row + i, t_col + j);
            let pol2 = a.get_poly(i, j);
            for z in 0..params.crt_count * params.poly_len {
                res_poly[z] += pol2[z];
            }
        }
    }
}

/// Reduce every word of `a` modulo the modulus of its CRT limb.
pub fn modular_reduce_poly(a: &mut PolyMatrixNTT) {
    let params = a.params.clone();
    for i in 0..a.rows {
        for j in 0..a.cols {
            let pol = a.get_poly_mut(i, j);
            for z in 0..params.crt_count * params.poly_len {
                pol[z] = barrett_coeff_u64(&params, pol[z], z / params.poly_len);
            }
        }
    }
}

/// `res[i, j] = b[i, j] * a` word by word for a `1 x 1` scalar `a`, with no reduction (`scalar_multiply_avx`).
pub fn scalar_multiply_no_reduce(res: &mut PolyMatrixNTT, a: &PolyMatrixNTT, b: &PolyMatrixNTT) {
    assert_eq!(a.rows, 1);
    assert_eq!(a.cols, 1);

    let pol2 = a.get_poly(0, 0);
    for i in 0..b.rows {
        for j in 0..b.cols {
            let res_poly = res.get_poly_mut(i, j);
            let pol1 = b.get_poly(i, j);
            multiply_poly_no_reduce(res_poly, pol1, pol2);
        }
    }
}

/// Fork `poly.rs`, `multiply_poly_avx`: `res[i] = a[i] * b[i]` over all CRT limbs, no reduction. Both operands are
/// NTT residues (`< 2^32`), so the product fits a `u64`.
pub fn multiply_poly_no_reduce(res: &mut [u64], a: &[u64], b: &[u64]) {
    for ((r, x), y) in res.iter_mut().zip(a).zip(b) {
        debug_assert!(*x < (1 << 32) && *y < (1 << 32));
        *r = *x * *y;
    }
}

/// Fork `poly.rs`, `multiply_add_poly_avx`: `res[i] += a[i] * b[i]`, no reduction.
pub fn multiply_add_poly_no_reduce(res: &mut [u64], a: &[u64], b: &[u64]) {
    for ((r, x), y) in res.iter_mut().zip(a).zip(b) {
        debug_assert!(*x < (1 << 32) && *y < (1 << 32));
        *r += *x * *y;
    }
}

/// Fork `poly.rs`, `multiply_no_reduce`: `res = a * b` over the NTT matrices, summing from inner index
/// `start_inner_dim`, with no modular reduction (the previous contents of `res` are added to).
pub fn multiply_no_reduce(
    res: &mut PolyMatrixNTT,
    a: &PolyMatrixNTT,
    b: &PolyMatrixNTT,
    start_inner_dim: usize,
) {
    assert_eq!(res.rows, a.rows);
    assert_eq!(res.cols, b.cols);
    assert_eq!(a.cols, b.rows);

    for i in 0..a.rows {
        for j in 0..b.cols {
            let res_poly = res.get_poly_mut(i, j);
            for k in start_inner_dim..a.cols {
                let pol1 = a.get_poly(i, k);
                let pol2 = b.get_poly(k, j);
                multiply_add_poly_no_reduce(res_poly, pol1, pol2);
            }
        }
    }
}

/// Fork `poly.rs`, `from_ntt_scratch`: row 0 of the `2 x 1` NTT matrix `b` goes to `a` (`1 x 1`, raw, CRT
/// composed). `scratch` (`crt_count * poly_len` words) is left holding the inverse NTT of row 1 in its CRT limbs,
/// not composed; `automorph_poly_uncrtd` reads it from there.
pub fn from_ntt_scratch(a: &mut PolyMatrixRaw, scratch: &mut [u64], b: &PolyMatrixNTT) {
    assert_eq!(b.rows, 2);
    assert_eq!(b.cols, 1);

    let params = b.params.clone();
    for r in 0..b.rows {
        for c in 0..b.cols {
            let pol_src = b.get_poly(r, c);
            scratch[0..pol_src.len()].copy_from_slice(pol_src);
            ntt_inverse(&params, scratch);
            if r == 0 {
                let pol_dst = a.get_poly_mut(r, c);
                for z in 0..params.poly_len {
                    pol_dst[z] = params.crt_compose(scratch, z);
                }
            }
        }
    }
}

/// Fork `poly.rs`, `automorph_poly_uncrtd`: the automorphism `X -> X^t` of each CRT limb of `a` (not composed),
/// into `res`.
pub fn automorph_poly_uncrtd(params: &Params, res: &mut [u64], a: &[u64], t: usize) {
    let poly_len = params.poly_len;
    for m in 0..params.crt_count {
        let a_chunk = &a[m * poly_len..(m + 1) * poly_len];
        let res_chunk = &mut res[m * poly_len..(m + 1) * poly_len];
        for i in 0..poly_len {
            let num = (i * t) / poly_len;
            let rem = (i * t) % poly_len;

            if num % 2 == 0 {
                res_chunk[rem] = a_chunk[i];
            } else {
                res_chunk[rem] = params.moduli[m] - a_chunk[i];
            }
        }
    }
}

#[cfg(test)]
pub(crate) mod test {
    use super::*;
    use crate::spiral::poly::{PolyMatrix, PolyMatrixRaw, automorph_alloc};
    use crate::spiral::util::test_rng;
    use crate::ypir::params::{YpirShape, build_params};
    use keyword_pir_core::Limits;

    /// A ring parameter set at the reference lattice for the ring-level tests (`p = 256`, as the reference's
    /// `test_params`).
    pub(crate) fn test_params() -> Params {
        let shape = YpirShape::new(2048, 1, &Limits::DEFAULT).unwrap();
        build_params(&shape, 256, 2).unwrap()
    }

    /// The `n x n` negacyclic matrix of `a`, column `i` the `perm(a, i)`: textbook, for the oracles.
    pub(crate) fn negacyclic_matrix(a: &[u64], modulus: u64) -> Vec<u64> {
        let n = a.len();
        let mut out = vec![0u64; n * n];
        for i in 0..n {
            let perm = negacyclic_perm(a, i, modulus);
            for j in 0..n {
                out[j * n + i] = perm[j];
            }
        }
        out
    }

    /// `v (1 x rows)` times `m` (`rows x cols`, row-major) mod `q`: textbook `u128` arithmetic with a `%` after
    /// every product (no Barrett code, so it is an oracle for it).
    pub(crate) fn vec_mat_mul(params: &Params, v: &[u64], m: &[u64], cols: usize) -> Vec<u64> {
        assert_eq!(v.len() * cols, m.len());
        let q = u128::from(params.modulus);
        let mut acc = vec![0u128; cols];
        for (k, vk) in v.iter().enumerate() {
            for j in 0..cols {
                acc[j] = (acc[j] + u128::from(*vk) * u128::from(m[k * cols + j]) % q) % q;
            }
        }
        acc.into_iter().map(|x| x as u64).collect()
    }

    fn transpose(a: &[u64], rows: usize, cols: usize) -> Vec<u64> {
        let mut out = vec![0u64; a.len()];
        for i in 0..rows {
            for j in 0..cols {
                out[j * rows + i] = a[i * cols + j];
            }
        }
        out
    }

    fn random_poly(params: &Params, seed: u64) -> PolyMatrixRaw {
        PolyMatrixRaw::random_rng(params, 1, 1, &mut test_rng(seed))
    }

    #[test]
    fn test_negacyclic_mul_db_col() {
        let params = test_params();
        let pol_a = random_poly(&params, 1);
        let pol_b = random_poly(&params, 2);
        let a = pol_a.get_poly(0, 0);
        let b = pol_b.get_poly(0, 0);
        let negacylic_a = negacyclic_matrix(a, params.modulus);
        let negacyclic_a_t = transpose(&negacylic_a, params.poly_len, params.poly_len);

        // the twist is that b is a 'column of the db': b (as a row vector) * transpose(negacyclic(a))
        assert_eq!(negacylic_a[0], a[0]);
        assert_eq!(
            negacylic_a[params.poly_len],
            (params.modulus - a[params.poly_len - 1]) % params.modulus
        );
        let prod = vec_mat_mul(&params, b, &negacyclic_a_t, params.poly_len);

        // equal to poly_b * poly(negacyclic_perm(a, 0))
        let transformed_a = negacyclic_perm(a, 0, params.modulus);
        let mut pol_a_transformed = PolyMatrixRaw::zero(&params, 1, 1);
        pol_a_transformed
            .data
            .as_mut_slice()
            .copy_from_slice(&transformed_a);
        let pol_c = (&pol_a_transformed.ntt() * &pol_b.ntt()).raw();
        let c = pol_c.get_poly(0, 0);

        for i in 0..params.poly_len {
            assert_eq!(prod[i] % params.modulus, c[i] % params.modulus, "i = {}", i);
        }
    }

    #[test]
    fn test_negacyclic_perm() {
        let a = vec![1, 2, 3, 4, 5, 6, 7, 8];
        let modulus = 11;
        let shift = 3;

        let result = negacyclic_perm(&a, shift, modulus);
        assert_eq!(result, vec![4, 3, 2, 1, 11 - 8, 11 - 7, 11 - 6, 11 - 5]);
        // a zero coefficient stays canonical (not `modulus`)
        assert_eq!(negacyclic_perm(&[0, 0, 0, 0], 0, 11), vec![0, 0, 0, 0]);
    }

    #[test]
    #[should_panic]
    fn negacyclic_perm_rejects_shift_out_of_range() {
        negacyclic_perm(&[1, 2, 3], 3, 11);
    }

    #[test]
    fn test_crt() {
        let params = test_params();

        let a = (1u64 << 45) + 77;

        let a0 = a % params.moduli[0];
        let a1 = a % params.moduli[1];

        let a_goal = params.crt_compose_2(a0, a1) % params.modulus;
        assert_eq!(a_goal, a);

        let a0_mod = (a0 * 5123) % params.moduli[0];
        let a1_mod = (a1 * 5123) % params.moduli[1];

        let a_modified = params.crt_compose_2(a0_mod, a1_mod) % params.modulus;
        assert_eq!(a_modified, (a * 5123) % params.modulus);
    }

    #[test]
    fn test_negacyclic_mul() {
        let params = test_params();
        let pol_a = random_poly(&params, 3);
        let pol_b = random_poly(&params, 4);
        let a = pol_a.get_poly(0, 0);
        let b = pol_b.get_poly(0, 0);
        let negacylic_a = negacyclic_matrix(a, params.modulus);
        assert_eq!(negacylic_a[0], a[0]);
        assert_eq!(
            negacylic_a[params.poly_len],
            (params.modulus - a[params.poly_len - 1]) % params.modulus
        );
        let prod = vec_mat_mul(&params, b, &negacylic_a, params.poly_len);

        let pol_c = (&pol_a.ntt() * &pol_b.ntt()).raw();
        let c = pol_c.get_poly(0, 0);

        for i in 0..params.poly_len {
            assert_eq!(prod[i] % params.modulus, c[i] % params.modulus, "i = {}", i);
        }
    }

    #[test]
    fn from_ntt_scratch_matches_from_ntt() {
        let params = test_params();
        let ct = PolyMatrixRaw::random_rng(&params, 2, 1, &mut test_rng(5));
        let ct_ntt = ct.ntt();
        let mut row0 = PolyMatrixRaw::zero(&params, 1, 1);
        let mut scratch = vec![0u64; params.crt_count * params.poly_len];
        from_ntt_scratch(&mut row0, &mut scratch, &ct_ntt);
        assert_eq!(row0.get_poly(0, 0), ct.get_poly(0, 0));
        // scratch holds row 1 per CRT limb: composing it gives row 1
        for z in 0..params.poly_len {
            assert_eq!(params.crt_compose(&scratch, z), ct.get_poly(1, 0)[z]);
        }
    }

    #[test]
    fn automorph_uncrtd_matches_automorph() {
        let params = test_params();
        let pol = random_poly(&params, 6);
        let ntt = pol.ntt();
        // limbs of the raw poly
        let mut limbs = vec![0u64; 2 * params.poly_len];
        reduce_copy(&params, &mut limbs, pol.get_poly(0, 0));
        for t in [3usize, 9, 1025, 2049] {
            let mut out = vec![0u64; 2 * params.poly_len];
            automorph_poly_uncrtd(&params, &mut out, &limbs, t);
            let want = automorph_alloc(&pol, t);
            let mut want_limbs = vec![0u64; 2 * params.poly_len];
            reduce_copy(&params, &mut want_limbs, want.get_poly(0, 0));
            assert_eq!(out, want_limbs, "t = {t}");
        }
        let _ = ntt;
    }

    #[test]
    fn no_reduce_products_match_reduced_ones_mod_p() {
        let params = test_params();
        let a = PolyMatrixRaw::random_rng(&params, 1, 3, &mut test_rng(7)).ntt();
        let b = PolyMatrixRaw::random_rng(&params, 3, 1, &mut test_rng(8)).ntt();
        let reduced = &a * &b;
        let mut raw = PolyMatrixNTT::zero(&params, 1, 1);
        multiply_no_reduce(&mut raw, &a, &b, 0);
        modular_reduce_poly(&mut raw);
        assert_eq!(raw.as_slice(), reduced.as_slice());
        // start_inner_dim skips the first digit
        let mut skip = PolyMatrixNTT::zero(&params, 1, 1);
        multiply_no_reduce(&mut skip, &a, &b, 1);
        let mut first = PolyMatrixNTT::zero(&params, 1, 1);
        multiply_add_poly_no_reduce(first.get_poly_mut(0, 0), a.get_poly(0, 0), b.get_poly(0, 0));
        let mut sum = skip.clone();
        crate::ypir::ring::add_into_no_reduce(&mut sum, &first);
        modular_reduce_poly(&mut sum);
        assert_eq!(sum.as_slice(), reduced.as_slice());
    }
}

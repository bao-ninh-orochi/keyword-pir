// PORTED-FROM: menonsamir/ypir src/packing.rs @ a73e550 (MIT, Copyright (c) 2024, Samir Menon)
// Changed: the CDKS packing of the SimplePIR path, scalar and safe: `precompute_pack`, `pack_using_precomp_vals`,
// `pack_many_lwes`, `prep_pack_lwes`, `prep_pack_many_lwes`, `condense_matrix`, `uncondense_matrix`,
// `generate_automorph_tables` (`generate_automorph_tables_brute_force`) and `apply_automorph_ntt(_raw)`. The
// recursive and non-recursive oracles (`pack_lwes_inner`, `pack_lwes_inner_non_recursive`, `pack_lwes`,
// `homomorphic_automorph`, `pack_single_lwe`, `combine`) are in `packing_ref.rs`, test builds only.
// - AVX-512 and raw pointers: `fast_multiply_no_reduce` is a `u64` loop over the condensed words (sum below
//   `3 * 2^56`); `multiply_add_poly_avx`, `multiply_poly_avx` and `scalar_multiply_avx` are `ring.rs`; `fast_add_into`
//   and `fast_reduce` use the vendored `barrett_coeff_u64` (`fast_barrett_raw_u64` and the `unsafe` pointer
//   arithmetic are dropped); `fast_add_into_no_reduce` is a plain slice loop.
// - Overflow bookkeeping (`pack_using_precomp_vals`, the condition `i < num_out / 2 && (cur_ell - 1) % 5 != 0` that
//   decides between the no-reduce and the reducing add): every node is reduced after its additions. The values
//   stay below `2^28 + 2^56 + 2^28 + 3 * 2^56 < 2^58`, no overflow, and every operand of a product (`y * ct_odd`)
//   is a reduced residue (`debug_assert` in `ring.rs`). The results are the same residues mod each limb prime.
// - Condensed matrices: `condense_matrix` returns `Condensed`, which stores `d` words per polynomial (the two
//   28-bit limbs in one `u64`), not the reference's full-size `PolyMatrixNTT` with half of every polynomial zero; the
//   precomputed tables are 100,614,144 bytes per instance (2047 nodes, 3 digits, `d` words), not twice that.
// - Tables: the NTT-domain automorphism tables are computed from the evaluation points of the NTT (the table of `t`
//   maps index `j` to the index of the point `x_j^t`; `NTT(X)` lists the points), deterministic, `O(d log d)`, no
//   collisions; the reference draws a random polynomial and searches in `O(d^2)`, redoing on a collision, with the
//   thread RNG (`generate_automorph_tables_brute_force`). `test_automorph_tables` is carried unchanged in meaning.
// - `precompute_pack` takes the `d` prepared ciphertexts by value (the reference clones them), validates its
//   inputs and returns `Result`; `pack_many_lwes` drops the `prep_rlwe_cts` argument (the reference only checks its
//   length: the tables replace it, so it is not kept in memory); `pack_using_precomp_vals` validates the key shapes
//   and that every limb of the condensed key is a residue (`check_pub_params_row_1s`), because the keys come from the
//   client. `prep_pack_lwes` takes the hint as `d` columns of `d` words (column `i` is `lwe_cts[j * d + i]` of the
//   reference, which needed two transposes). Not ported: `prepare_packed_vals_pack_lwes`,
//   `prep_pack_many_lwes_packed_vals` (the older precomputation of `pack_lwes_inner_non_recursive`),
//   `pack_using_single_with_offset`, `rotation_poly`, `produce_table`, `automorph_ntt_tables`, all timers and
//   `println!`/`debug!` output.

use keyword_pir_core::{Error, Result};

use crate::spiral::arith::{barrett_coeff_u64, barrett_reduction_u128, exponentiate_uint_mod};
use crate::spiral::gadget::gadget_invert_rdim;
use crate::spiral::ntt::ntt_forward;
use crate::spiral::params::Params;
use crate::spiral::poly::{PolyMatrix, PolyMatrixNTT, PolyMatrixRaw, add_into, to_ntt};
use crate::ypir::ring::{
    add_into_at_no_reduce, automorph_poly_uncrtd, from_ntt_scratch, multiply_no_reduce,
    negacyclic_perm, scalar_multiply_no_reduce,
};

/// `(Y_l, -Y_l)` for `l = 1..=log2 d` (`server.rs:30`), NTT form: see `server::generate_y_constants`.
pub type YConstants = (Vec<PolyMatrixNTT>, Vec<PolyMatrixNTT>);

/// What `precompute_pack` leaves per instance: the public part of the packed ciphertext, the condensed gadget
/// digits of every tree node, the automorphism tables.
pub type PackPrecomp = (PolyMatrixNTT, Vec<Condensed>, Vec<Vec<usize>>);

/// The tables of all instances (`server.rs:144`, `Precomp`).
pub type Precomp = Vec<PackPrecomp>;

/// A matrix of NTT polynomials whose two CRT limbs share one word: word `z` of a polynomial is
/// `limb0[z] | limb1[z] << 32` (what `condense_matrix` of the reference produces, stored in `d` words per
/// polynomial). Row-major, `rows * cols * d` words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Condensed {
    pub rows: usize,
    pub cols: usize,
    pub poly_len: usize,
    pub data: Vec<u64>,
}

impl Condensed {
    pub fn get_poly(&self, row: usize, col: usize) -> &[u64] {
        let start = (row * self.cols + col) * self.poly_len;
        &self.data[start..start + self.poly_len]
    }
}

/// Condense a matrix of NTT polynomials (two limbs below `2^32` each).
pub fn condense_matrix(params: &Params, a: &PolyMatrixNTT) -> Condensed {
    let mut data = Vec::with_capacity(a.rows * a.cols * params.poly_len);
    for i in 0..a.rows {
        for j in 0..a.cols {
            let a_poly = a.get_poly(i, j);
            for z in 0..params.poly_len {
                data.push(a_poly[z] | (a_poly[z + params.poly_len] << 32));
            }
        }
    }
    Condensed {
        rows: a.rows,
        cols: a.cols,
        poly_len: params.poly_len,
        data,
    }
}

/// The inverse of [`condense_matrix`].
pub fn uncondense_matrix(params: &Params, a: &Condensed) -> PolyMatrixNTT {
    let mut res = PolyMatrixNTT::zero(params, a.rows, a.cols);
    for i in 0..a.rows {
        for j in 0..a.cols {
            let res_poly = res.get_poly_mut(i, j);
            let a_poly = a.get_poly(i, j);
            for z in 0..params.poly_len {
                res_poly[z] = a_poly[z] & ((1u64 << 32) - 1);
                res_poly[z + params.poly_len] = a_poly[z] >> 32;
            }
        }
    }
    res
}

/// The keys of a query as `pack_using_precomp_vals` reads them: `log2 d` condensed `1 x t_exp_left` matrices, every
/// limb a residue of its prime. The keys come from the client, so this is the validation of the wire values.
pub fn check_pub_params_row_1s(params: &Params, pub_params: &[Condensed]) -> Result<()> {
    if pub_params.len() != params.poly_len_log2 {
        return Err(Error::ShapeMismatch {
            what: "ypir packing keys",
            expected: params.poly_len_log2 as u64,
            got: pub_params.len() as u64,
        });
    }
    for w in pub_params {
        if w.rows != 1
            || w.cols != params.t_exp_left
            || w.poly_len != params.poly_len
            || w.data.len() != w.rows * w.cols * w.poly_len
        {
            return Err(Error::ShapeMismatch {
                what: "ypir packing key shape",
                expected: params.t_exp_left as u64,
                got: w.cols as u64,
            });
        }
        for word in &w.data {
            let (lo, hi) = (*word & u64::from(u32::MAX), *word >> 32);
            if lo >= params.moduli[0] {
                return Err(Error::ValueOutOfRange {
                    what: "ypir packing key limb",
                    value: lo,
                    modulus: params.moduli[0],
                });
            }
            if hi >= params.moduli[1] {
                return Err(Error::ValueOutOfRange {
                    what: "ypir packing key limb",
                    value: hi,
                    modulus: params.moduli[1],
                });
            }
        }
    }
    Ok(())
}

/// `res = (res + a) mod q` limb-wise (`fast_add_into`).
pub fn fast_add_into(res: &mut PolyMatrixNTT, a: &PolyMatrixNTT) {
    assert!(res.rows == a.rows);
    assert!(res.cols == a.cols);

    let params = res.params.clone();
    for i in 0..res.rows {
        for j in 0..res.cols {
            let res_poly = res.get_poly_mut(i, j);
            let a_poly = a.get_poly(i, j);
            for c in 0..params.crt_count {
                for z in 0..params.poly_len {
                    let idx = c * params.poly_len + z;
                    res_poly[idx] = barrett_coeff_u64(&params, res_poly[idx] + a_poly[idx], c);
                }
            }
        }
    }
}

/// `res += a`, no reduction (`fast_add_into_no_reduce`).
pub fn fast_add_into_no_reduce(res: &mut PolyMatrixNTT, a: &PolyMatrixNTT) {
    assert!(res.rows == a.rows);
    assert!(res.cols == a.cols);

    for (r, x) in res.as_mut_slice().iter_mut().zip(a.as_slice()) {
        *r += *x;
    }
}

/// Reduce every word of `res` modulo its limb prime (`fast_reduce`).
pub fn fast_reduce(res: &mut PolyMatrixNTT) {
    let params = res.params.clone();
    let res_slc = res.as_mut_slice();
    for m in 0..params.crt_count {
        for i in 0..params.poly_len {
            let idx = m * params.poly_len + i;
            res_slc[idx] = barrett_coeff_u64(&params, res_slc[idx], m);
        }
    }
}

/// `res = a * b` for the `1 x k` condensed key row `a` and the `k x 1` condensed digits `b`, both limbs, no
/// reduction: `res` limb `m` at index `z` is `sum_k a_m[k][z] * b_m[k][z]`, below `k * 2^56` (`fast_multiply_no_reduce`).
pub fn fast_multiply_no_reduce(
    params: &Params,
    res: &mut PolyMatrixNTT,
    a: &Condensed,
    b: &Condensed,
    _start_inner_dim: usize,
) {
    assert_eq!(res.rows, 1);
    assert_eq!(res.cols, 1);
    assert_eq!(a.rows, 1);
    assert_eq!(b.cols, 1);
    assert_eq!(a.cols, b.rows);
    assert_eq!(params.crt_count, 2);

    let pol_sz = params.poly_len;
    let mask = u64::from(u32::MAX);
    let res_slc = res.as_mut_slice();
    for idx in 0..pol_sz {
        let mut sum_lo = 0u64;
        let mut sum_hi = 0u64;
        for k in 0..a.cols {
            let x = a.data[k * pol_sz + idx];
            let y = b.data[k * pol_sz + idx];
            sum_lo += (x & mask) * (y & mask);
            sum_hi += (x >> 32) * (y >> 32);
        }
        res_slc[idx] = sum_lo;
        res_slc[pol_sz + idx] = sum_hi;
    }
}

/// The NTT-domain automorphism tables `tables[i]` for `t = 2^(log2 d - i) + 1`, `i < log2 d`: `NTT(sigma_t f)[j] =
/// NTT(f)[tables[i][j]]`. `NTT(X)[j]` is the evaluation point `x_j` of index `j` (a primitive `2d`-th root of
/// unity power); `sigma_t` maps the value at point `x` to the value at `x^t`, so the entry for `j` is the index
/// whose point is `x_j^t`. The points are the same for both CRT limbs (the index structure of the NTT), so limb 0
/// is used.
pub fn generate_automorph_tables(params: &Params) -> Vec<Vec<usize>> {
    let n = params.poly_len;
    let mut x = PolyMatrixRaw::zero(params, 1, 1);
    x.data[1] = 1;
    let x_ntt = x.ntt();
    let points = &x_ntt.get_poly(0, 0)[..n];
    let modulus = params.moduli[0];
    let index_of: std::collections::HashMap<u64, usize> =
        points.iter().enumerate().map(|(j, p)| (*p, j)).collect();

    let mut tables = Vec::new();
    for i in (1..=params.poly_len_log2).rev() {
        let t = (1u64 << i) + 1;
        let mut table = vec![0usize; n];
        for j in 0..n {
            let image = exponentiate_uint_mod(points[j], t, modulus);
            // `image` is a power of the root with odd exponent, so it is one of the points
            table[j] = index_of.get(&image).copied().unwrap_or(0);
        }
        tables.push(table);
    }
    tables
}

/// `out += tau_t(poly)` for one limb: `out[i] += poly[table[i]]` (`apply_automorph_ntt_raw`).
pub fn apply_automorph_ntt_raw(
    params: &Params,
    poly: &[u64],
    out: &mut [u64],
    t: usize,
    tables: &[Vec<usize>],
) {
    let poly_len = params.poly_len;
    // table_idx = log2(poly_len / (t - 1))
    debug_assert!(t > 1 && poly_len % (t - 1) == 0 && (poly_len / (t - 1)).is_power_of_two());
    let table_idx = (poly_len / (t - 1)).trailing_zeros() as usize;
    let table = &tables[table_idx];

    for i in 0..poly_len {
        out[i] += poly[table[i]];
    }
}

/// `res += tau_t(mat)` on every polynomial and limb, no reduction (`apply_automorph_ntt`).
pub fn apply_automorph_ntt(
    params: &Params,
    tables: &[Vec<usize>],
    mat: &PolyMatrixNTT,
    res: &mut PolyMatrixNTT,
    t: usize,
) {
    for i in 0..mat.rows {
        for j in 0..mat.cols {
            let poly = mat.get_poly(i, j);
            let res_poly = res.get_poly_mut(i, j);
            for (chunk, res_chunk) in poly
                .chunks_exact(params.poly_len)
                .zip(res_poly.chunks_exact_mut(params.poly_len))
            {
                apply_automorph_ntt_raw(params, chunk, res_chunk, t, tables);
            }
        }
    }
}

/// The offline half of the packing of one instance: runs the CDKS tree on the `d` prepared ciphertexts (row 0 the
/// `a`-part of the LWE sample, row 1 zero) with the *fake* keys (sk = 0, so their row 0 is the clients' public
/// `a`-row), and stores what does not depend on the client: the gadget digits of every node, condensed, the public
/// part (row 0) of the result, and the automorphism tables. Returns `(precomp_res, digits, tables)`; the row 1 of
/// `precomp_res` is not used online.
pub fn precompute_pack(
    params: &Params,
    ell: usize,
    mut working_set: Vec<PolyMatrixNTT>,
    fake_pub_params: &[PolyMatrixNTT],
    y_constants: &YConstants,
) -> Result<PackPrecomp> {
    if params.crt_count != 2 {
        return Err(Error::Invariant {
            what: "ypir packing needs two CRT moduli",
        });
    }
    if ell != params.poly_len_log2
        || fake_pub_params.len() != params.poly_len_log2
        || working_set.len() != 1 << ell
        || y_constants.0.len() < ell
        || y_constants.1.len() < ell
        || working_set.iter().any(|ct| ct.rows != 2 || ct.cols != 1)
        || fake_pub_params
            .iter()
            .any(|w| w.rows != 2 || w.cols != params.t_exp_left)
    {
        return Err(Error::ShapeMismatch {
            what: "ypir precompute_pack inputs",
            expected: 1 << ell,
            got: working_set.len() as u64,
        });
    }

    let mut y_times_ct_odd = PolyMatrixNTT::zero(params, 2, 1);
    let mut neg_y_times_ct_odd = PolyMatrixNTT::zero(params, 2, 1);
    let mut ct_sum_1 = PolyMatrixNTT::zero(params, 2, 1);

    let mut ct_raw = PolyMatrixRaw::zero(params, 1, 1);
    let mut ct_auto = PolyMatrixRaw::zero(params, 1, 1);
    let mut ginv_ct = PolyMatrixRaw::zero(params, params.t_exp_left, 1);
    let mut ginv_ct_ntt = PolyMatrixNTT::zero(params, params.t_exp_left, 1);
    let mut ct_auto_1_ntt = PolyMatrixNTT::zero(params, 1, 1);
    let mut w_times_ginv_ct = PolyMatrixNTT::zero(params, 2, 1);
    let mut scratch = vec![0u64; params.crt_count * params.poly_len];

    let mut res = Vec::new();

    for cur_ell in 1..=ell {
        let num_in = 1 << (ell - cur_ell + 1);
        let num_out = num_in >> 1;

        let (first_half, second_half) = working_set[..num_in].split_at_mut(num_out);

        for i in 0..num_out {
            let ct_even = &mut first_half[i];
            let ct_odd = &second_half[i];

            let (y, neg_y) = (&y_constants.0[cur_ell - 1], &y_constants.1[cur_ell - 1]);

            scalar_multiply_no_reduce(&mut y_times_ct_odd, y, ct_odd);
            scalar_multiply_no_reduce(&mut neg_y_times_ct_odd, neg_y, ct_odd);

            ct_sum_1.as_mut_slice().copy_from_slice(ct_even.as_slice());
            add_into(&mut ct_sum_1, &neg_y_times_ct_odd);
            fast_add_into_no_reduce(ct_even, &y_times_ct_odd);

            let t = (1 << cur_ell) + 1;

            // nb: scratch has 2nd row of ct in uncrtd form, ct_raw has only first row
            from_ntt_scratch(&mut ct_raw, &mut scratch, &ct_sum_1);
            crate::spiral::poly::automorph(&mut ct_auto, &ct_raw, t);

            gadget_invert_rdim(&mut ginv_ct, &ct_auto, 1);
            to_ntt(&mut ginv_ct_ntt, &ginv_ct);

            automorph_poly_uncrtd(params, ct_auto_1_ntt.as_mut_slice(), &scratch, t);
            ntt_forward(params, ct_auto_1_ntt.as_mut_slice());

            res.push(condense_matrix(params, &ginv_ct_ntt));

            let pub_param = &fake_pub_params[params.poly_len_log2 - 1 - (cur_ell - 1)];
            w_times_ginv_ct.as_mut_slice().fill(0);
            multiply_no_reduce(&mut w_times_ginv_ct, pub_param, &ginv_ct_ntt, 0);

            add_into_at_no_reduce(ct_even, &ct_auto_1_ntt, 1, 0);
            add_into(ct_even, &w_times_ginv_ct);
        }
    }

    let tables = generate_automorph_tables(params);

    Ok((working_set.swap_remove(0), res, tables))
}

/// The online half of the packing of one instance: the tree on row 1 only. `b_values` are the `d` first-pass
/// outputs of the instance, `pub_params` the client's condensed key rows (validated by the caller with
/// `check_pub_params_row_1s`), `precomp_*` what `precompute_pack` stored. Returns the `2 x 1` NTT ciphertext.
pub fn pack_using_precomp_vals(
    params: &Params,
    ell: usize,
    pub_params: &[Condensed],
    b_values: &[u64],
    precomp_res: &PolyMatrixNTT,
    precomp_vals: &[Condensed],
    precomp_tables: &[Vec<usize>],
    y_constants: &YConstants,
) -> Result<PolyMatrixNTT> {
    if ell != params.poly_len_log2
        || b_values.len() != params.poly_len
        || precomp_vals.len() != (1 << ell) - 1
        || precomp_tables.len() != params.poly_len_log2
        || pub_params.len() != params.poly_len_log2
        || precomp_res.rows != 2
        || precomp_res.cols != 1
        || y_constants.0.len() < ell
        || y_constants.1.len() < ell
    {
        return Err(Error::ShapeMismatch {
            what: "ypir pack_using_precomp_vals inputs",
            expected: params.poly_len as u64,
            got: b_values.len() as u64,
        });
    }

    let mut working_set = Vec::with_capacity(1 << (ell - 1));
    for _ in 0..(1 << (ell - 1)) {
        working_set.push(PolyMatrixNTT::zero(params, 1, 1));
    }

    let mut y_times_ct_odd = PolyMatrixNTT::zero(params, 1, 1);
    let mut neg_y_times_ct_odd = PolyMatrixNTT::zero(params, 1, 1);
    let mut ct_sum_1 = PolyMatrixNTT::zero(params, 1, 1);
    let mut w_times_ginv_ct = PolyMatrixNTT::zero(params, 1, 1);

    let mut idx_precomp = 0;
    for cur_ell in 1..=ell {
        let mut num_in = 1 << (ell - cur_ell + 1);
        let num_out = num_in >> 1;

        if num_in == params.poly_len {
            num_in = num_out;
        }

        let (first_half, second_half) = working_set[..num_in].split_at_mut(num_out);

        for i in 0..num_out {
            let ct_even = &mut first_half[i];

            let (y, neg_y) = (&y_constants.0[cur_ell - 1], &y_constants.1[cur_ell - 1]);

            if cur_ell > 1 {
                let ct_odd = &second_half[i];
                scalar_multiply_no_reduce(&mut y_times_ct_odd, y, ct_odd);
                scalar_multiply_no_reduce(&mut neg_y_times_ct_odd, neg_y, ct_odd);

                ct_sum_1.as_mut_slice().copy_from_slice(ct_even.as_slice());
                fast_add_into_no_reduce(&mut ct_sum_1, &neg_y_times_ct_odd);
                fast_add_into_no_reduce(ct_even, &y_times_ct_odd);
            }

            let t = (1 << cur_ell) + 1;

            let cur_ginv_ct_ntt = &precomp_vals[idx_precomp];
            idx_precomp += 1;

            let w = &pub_params[params.poly_len_log2 - 1 - (cur_ell - 1)];
            fast_multiply_no_reduce(params, &mut w_times_ginv_ct, w, cur_ginv_ct_ntt, 0);

            if cur_ell > 1 {
                apply_automorph_ntt(params, precomp_tables, &ct_sum_1, ct_even, t);
            }
            fast_add_into(ct_even, &w_times_ginv_ct);
        }
    }

    if idx_precomp != precomp_vals.len() {
        return Err(Error::Invariant {
            what: "ypir packing: tree walk did not use every precomputed node",
        });
    }

    let mut resulting_row_1 = working_set.swap_remove(0);
    fast_reduce(&mut resulting_row_1);

    let mut res = precomp_res.clone();
    res.get_poly_mut(1, 0)
        .copy_from_slice(resulting_row_1.as_slice());

    let mut out_raw = res.raw();
    for z in 0..params.poly_len {
        let val = barrett_reduction_u128(params, u128::from(b_values[z]) * params.poly_len as u128);
        let idx = params.poly_len + z;
        out_raw.data[idx] += val;
        if out_raw.data[idx] >= params.modulus {
            out_raw.data[idx] -= params.modulus;
        }
    }
    Ok(out_raw.ntt())
}

/// `pack_using_precomp_vals` for every instance: `b_values` is `num_rlwe_outputs * d` first-pass words, instance
/// `i` at `[i d, (i + 1) d)`; the keys are shared.
pub fn pack_many_lwes(
    params: &Params,
    precomp: &Precomp,
    b_values: &[u64],
    num_rlwe_outputs: usize,
    pack_pub_params_row_1s: &[Condensed],
    y_constants: &YConstants,
) -> Result<Vec<PolyMatrixNTT>> {
    if precomp.len() != num_rlwe_outputs || b_values.len() != num_rlwe_outputs * params.poly_len {
        return Err(Error::ShapeMismatch {
            what: "ypir pack_many_lwes inputs",
            expected: (num_rlwe_outputs * params.poly_len) as u64,
            got: b_values.len() as u64,
        });
    }
    check_pub_params_row_1s(params, pack_pub_params_row_1s)?;

    let mut res = Vec::new();
    for i in 0..num_rlwe_outputs {
        let (precomp_res, precomp_vals, precomp_tables) = &precomp[i];

        let packed = pack_using_precomp_vals(
            params,
            params.poly_len_log2,
            pack_pub_params_row_1s,
            &b_values[i * params.poly_len..(i + 1) * params.poly_len],
            precomp_res,
            precomp_vals,
            precomp_tables,
            y_constants,
        )?;

        res.push(packed);
    }

    Ok(res)
}

/// The `d` prepared ciphertexts of one instance from its hint: `hint_cols` holds `cols_to_do = d` columns of `d`
/// words (column `c` is the polynomial `h_c`); ciphertext `c` has `a`-part `negacyclic_perm(h_c, 0)`, `b = 0`.
pub fn prep_pack_lwes(
    params: &Params,
    hint_cols: &[u64],
    cols_to_do: usize,
) -> Result<Vec<PolyMatrixNTT>> {
    if cols_to_do != params.poly_len || hint_cols.len() != cols_to_do * params.poly_len {
        return Err(Error::ShapeMismatch {
            what: "ypir prep_pack_lwes hint",
            expected: (params.poly_len * params.poly_len) as u64,
            got: hint_cols.len() as u64,
        });
    }

    let mut rlwe_cts = Vec::with_capacity(cols_to_do);
    for i in 0..cols_to_do {
        let mut rlwe_ct = PolyMatrixRaw::zero(params, 2, 1);

        // 'a' vector, in negacyclic order
        let poly = &hint_cols[i * params.poly_len..(i + 1) * params.poly_len];
        let nega = negacyclic_perm(poly, 0, params.modulus);
        rlwe_ct.get_poly_mut(0, 0).copy_from_slice(&nega);
        // 'b' scalar (skip)

        rlwe_cts.push(rlwe_ct.ntt());
    }

    Ok(rlwe_cts)
}

/// [`prep_pack_lwes`] for every instance of a hint of `num_rlwe_outputs * d` columns.
pub fn prep_pack_many_lwes(
    params: &Params,
    hint_cols: &[u64],
    num_rlwe_outputs: usize,
) -> Result<Vec<Vec<PolyMatrixNTT>>> {
    let per = params.poly_len * params.poly_len;
    if hint_cols.len() != num_rlwe_outputs * per {
        return Err(Error::ShapeMismatch {
            what: "ypir prep_pack_many_lwes hint",
            expected: (num_rlwe_outputs * per) as u64,
            got: hint_cols.len() as u64,
        });
    }
    (0..num_rlwe_outputs)
        .map(|i| prep_pack_lwes(params, &hint_cols[i * per..(i + 1) * per], params.poly_len))
        .collect()
}

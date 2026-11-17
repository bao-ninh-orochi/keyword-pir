// PORTED-FROM: interleaved-bff-pir crates/ibff-spiral/src/spiral/server.rs @ 7e440a716e416635608548d506045081bfbf953b (MIT, Copyright (c) 2023, Blyss Inc.)
// Changed: rand_core 0.10: `Rng` is `keyword_pir_core::rand_core::Rng`, `rng.next_u64()` for `rng.random::<u64>()` in the
// tests (the same stream). Errors are `keyword_pir_core::Error` instead of `SpiralError`: `LengthMismatch` ->
// `ShapeMismatch`, `InvalidParams` -> `InvalidParams` (`Error::invalid`), `ParamsMismatch` -> `Mismatch`. The
// `ibff_spiral` paths of the kept header below are `keyword_pir_spiral` here.
// PORTED-FROM: blyssprivacy/sdk lib/spiral-rs/src/server.rs @ fdb7206 (MIT, Copyright (c) 2023, Blyss Inc.)
// Changed:
//  - `crate::` paths become `crate::spiral::` (the vendored modules live under
//    `ibff_spiral::spiral`); rustfmt line wrapping only.
//  - No threads: every rayon `par_iter*` becomes the sequential `iter*` (same results, same
//    order of the independent items); the `rayon::prelude` import goes.
//  - No unsafe, no global state: the `static mut CLIENT_TEST` hook and its `unsafe` reads in
//    `process_query`, the debugging helpers `dec_to_raw` and `variance` (they `println!`) and the
//    test's `Box::leak` + `unsafe` setup are removed.
//  - The file/seek loaders (`load_item_from_seek`, `load_db_from_seek`, `load_file`,
//    `load_file_unsafe` with `align_to_mut`, `load_preprocessed_db_from_file`) are removed:
//    databases are built in memory from a `RecordMatrix`; the DB buffer is a `Vec<u64>`. The
//    JSON-based test parameters use `params_from_spec`.
//  - Randomness is the caller's: `generate_random_db_and_get_item` takes an `rng` (was `SmallRng`
//    from `thread_rng`); tests use fixed seeds and rand 0.9 names.
//  - No lifetime parameters (see `poly.rs`); the `regev_to_gsw` test builds its parameters with
//    `params_from_spec` instead of mutating a `Params` field.
//  - Split at the merge point: `process_query` becomes `answer_partial` (expand +
//    first dimension + fold, ends with the `n^2` Regev ciphertexts modulo q: the `PartialAnswer`),
//    `add_partial_into` (coefficientwise sum modulo q) and `pack_and_encode` (`pack` + `encode`,
//    the one modulus switch); `process_query` is their composition. New `PublicParameters::check`
//    validates key shapes; the new functions return `keyword_pir_core::Error` for a wrong database length or a
//    query/key/partial that does not match the parameters instead of panicking.
//  - Free first dimension: `expand_query`, the DB layout and the first-dimension product use
//    the real `params.dim0` rows instead of `2^nu_1`; the expansion depth is `params.g()`.
//    `store_item` / `db_words` factor the DB layout (identical packing and indexing) out of the
//    random-DB helper so a database can be built from records. The direct-upload (`expand_queries
//    = false`) branch and the `version` packing variants are removed (unused, and their
//    free-first-dimension semantics are undefined). New tests: `g` vs upstream's formula, FD ==
//    zero-padded P2 with identical keys and queries, and summed partial answers decode to the sum
//    of the items.
//  - The ignored upstream test `larger_full_protocol_is_correct` gets an ignore reason (workspace
//    convention).

use crate::spiral::arith::*;
use crate::spiral::client::PublicParameters;
use crate::spiral::client::Query;
use crate::spiral::gadget::*;
use crate::spiral::params::*;
use crate::spiral::poly::*;
use crate::spiral::util::*;
use keyword_pir_core::num::u64_of;
use keyword_pir_core::rand_core::Rng;
use keyword_pir_core::{Error, Result};

pub fn coefficient_expansion(
    v: &mut Vec<PolyMatrixNTT>,
    g: usize,
    stop_round: usize,
    params: &Params,
    v_w_left: &Vec<PolyMatrixNTT>,
    v_w_right: &Vec<PolyMatrixNTT>,
    v_neg1: &Vec<PolyMatrixNTT>,
    max_bits_to_gen_right: usize,
) {
    let poly_len = params.poly_len;

    for r in 0..g {
        let num_in = 1 << r;
        let num_out = 2 * num_in;

        let t = (poly_len / (1 << r)) + 1;

        let neg1 = &v_neg1[r];

        let action_expand = |(i, v_i): (usize, &mut PolyMatrixNTT)| {
            if (stop_round > 0 && r > stop_round && (i % 2) == 1)
                || (stop_round > 0
                    && r == stop_round
                    && (i % 2) == 1
                    && (i / 2) >= max_bits_to_gen_right)
            {
                return;
            }

            let mut ct = PolyMatrixRaw::zero(params, 2, 1);
            let mut ct_auto = PolyMatrixRaw::zero(params, 2, 1);
            let mut ct_auto_1 = PolyMatrixRaw::zero(params, 1, 1);
            let mut ct_auto_1_ntt = PolyMatrixNTT::zero(params, 1, 1);
            let mut w_times_ginv_ct = PolyMatrixNTT::zero(params, 2, 1);

            let mut ginv_ct_left = PolyMatrixRaw::zero(params, params.t_exp_left, 1);
            let mut ginv_ct_left_ntt = PolyMatrixNTT::zero(params, params.t_exp_left, 1);
            let mut ginv_ct_right = PolyMatrixRaw::zero(params, params.t_exp_right, 1);
            let mut ginv_ct_right_ntt = PolyMatrixNTT::zero(params, params.t_exp_right, 1);

            let (w, _gadget_dim, gi_ct, gi_ct_ntt) = match (r != 0) && (i % 2 == 0) {
                true => (
                    &v_w_left[r],
                    params.t_exp_left,
                    &mut ginv_ct_left,
                    &mut ginv_ct_left_ntt,
                ),
                false => (
                    &v_w_right[r],
                    params.t_exp_right,
                    &mut ginv_ct_right,
                    &mut ginv_ct_right_ntt,
                ),
            };

            // if i < num_in {
            //     let (src, dest) = v.split_at_mut(num_in);
            //     scalar_multiply(&mut dest[i], neg1, &src[i]);
            // }

            from_ntt(&mut ct, &v_i);
            automorph(&mut ct_auto, &ct, t);
            gadget_invert_rdim(gi_ct, &ct_auto, 1);
            to_ntt_no_reduce(gi_ct_ntt, &gi_ct);
            ct_auto_1
                .data
                .as_mut_slice()
                .copy_from_slice(ct_auto.get_poly(1, 0));
            to_ntt(&mut ct_auto_1_ntt, &ct_auto_1);
            multiply(&mut w_times_ginv_ct, w, &gi_ct_ntt);

            let mut idx = 0;
            for j in 0..2 {
                for n in 0..params.crt_count {
                    for z in 0..poly_len {
                        let sum = (*v_i).data[idx]
                            + w_times_ginv_ct.data[idx]
                            + j * ct_auto_1_ntt.data[n * poly_len + z];
                        (*v_i).data[idx] = barrett_coeff_u64(params, sum, n);
                        idx += 1;
                    }
                }
            }
        };

        let (src, dest) = v.split_at_mut(num_in);
        src.iter_mut().zip(dest.iter_mut()).for_each(|(s, d)| {
            scalar_multiply(d, neg1, s);
        });

        v[0..num_in].iter_mut().enumerate().for_each(action_expand);
        v[num_in..num_out]
            .iter_mut()
            .enumerate()
            .for_each(action_expand);
    }
}

pub fn regev_to_gsw(
    v_gsw: &mut Vec<PolyMatrixNTT>,
    v_inp: &Vec<PolyMatrixNTT>,
    v: &PolyMatrixNTT,
    params: &Params,
    idx_factor: usize,
    idx_offset: usize,
) {
    assert!(v.rows == 2);
    assert!(v.cols == 2 * params.t_conv);

    v_gsw.iter_mut().enumerate().for_each(|(i, ct)| {
        let mut ginv_c_inp = PolyMatrixRaw::zero(params, 2 * params.t_conv, 1);
        let mut ginv_c_inp_ntt = PolyMatrixNTT::zero(params, 2 * params.t_conv, 1);
        let mut tmp_ct_raw = PolyMatrixRaw::zero(params, 2, 1);
        let mut tmp_ct = PolyMatrixNTT::zero(params, 2, 1);

        for j in 0..params.t_gsw {
            let idx_ct = i * params.t_gsw + j;
            let idx_inp = idx_factor * (idx_ct) + idx_offset;
            ct.copy_into(&v_inp[idx_inp], 0, 2 * j + 1);
            from_ntt(&mut tmp_ct_raw, &v_inp[idx_inp]);
            gadget_invert(&mut ginv_c_inp, &tmp_ct_raw);
            to_ntt(&mut ginv_c_inp_ntt, &ginv_c_inp);
            multiply(&mut tmp_ct, v, &ginv_c_inp_ntt);
            ct.copy_into(&tmp_ct, 0, 2 * j);
        }
    });
}

pub const PACKED_OFFSET_2: i32 = 32;

pub fn multiply_reg_by_database(
    out: &mut Vec<PolyMatrixNTT>,
    db: &[u64],
    v_firstdim: &[u64],
    params: &Params,
    dim0: usize,
    num_per: usize,
) {
    let ct_rows = 2;
    let ct_cols = 1;
    let pt_rows = 1;
    let pt_cols = 1;

    for z in 0..params.poly_len {
        let idx_a_base = z * (ct_cols * dim0 * ct_rows);
        let mut idx_b_base = z * (num_per * pt_cols * dim0 * pt_rows);

        for i in 0..num_per {
            for c in 0..pt_cols {
                let mut sums_out_n0_0 = 0u128;
                let mut sums_out_n0_1 = 0u128;
                let mut sums_out_n1_0 = 0u128;
                let mut sums_out_n1_1 = 0u128;

                for jm in 0..(dim0 * pt_rows) {
                    let b = db[idx_b_base];
                    idx_b_base += 1;

                    let v_a0 = v_firstdim[idx_a_base + jm * ct_rows];
                    let v_a1 = v_firstdim[idx_a_base + jm * ct_rows + 1];

                    let b_lo = b as u32;
                    let b_hi = (b >> 32) as u32;

                    let v_a0_lo = v_a0 as u32;
                    let v_a0_hi = (v_a0 >> 32) as u32;

                    let v_a1_lo = v_a1 as u32;
                    let v_a1_hi = (v_a1 >> 32) as u32;

                    // do n0
                    sums_out_n0_0 += ((v_a0_lo as u64) * (b_lo as u64)) as u128;
                    sums_out_n0_1 += ((v_a1_lo as u64) * (b_lo as u64)) as u128;

                    // do n1
                    sums_out_n1_0 += ((v_a0_hi as u64) * (b_hi as u64)) as u128;
                    sums_out_n1_1 += ((v_a1_hi as u64) * (b_hi as u64)) as u128;
                }

                // output n0
                let (crt_count, poly_len) = (params.crt_count, params.poly_len);
                let mut n = 0;
                let mut idx_c = c * (crt_count * poly_len) + n * (poly_len) + z;
                out[i].data[idx_c] = (sums_out_n0_0 % (params.moduli[0] as u128)) as u64;
                idx_c += pt_cols * crt_count * poly_len;
                out[i].data[idx_c] = (sums_out_n0_1 % (params.moduli[0] as u128)) as u64;

                // output n1
                n = 1;
                idx_c = c * (crt_count * poly_len) + n * (poly_len) + z;
                out[i].data[idx_c] = (sums_out_n1_0 % (params.moduli[1] as u128)) as u64;
                idx_c += pt_cols * crt_count * poly_len;
                out[i].data[idx_c] = (sums_out_n1_1 % (params.moduli[1] as u128)) as u64;
            }
        }
    }
}

/// Number of `u64` words of a database buffer:
/// `instances * n^2 * dim0 * 2^nu_2 * poly_len`.
pub fn db_words(params: &Params) -> usize {
    params.instances * params.n * params.n * params.num_items() * params.poly_len
}

/// Write one item polynomial into a database buffer (of `db_words(params)`
/// zeroed words): `coeffs` are the `poly_len` coefficients, in `[0, p)`, of
/// the polynomial of sub-database `trial` of `instance` for item `item_idx`.
///
/// The buffer is laid out `[instance][trial][z][ii][j]` with `item_idx = j *
/// 2^nu_2 + ii`, `j < dim0` the first-dimension row and `ii` the fold index:
/// the coefficients are recentered modulo `q`, NTT'd, and the two CRT
/// residues of NTT slot `z` are packed into one word. A free first dimension
/// only has `j < dim0`; items that are never stored stay zero and contribute
/// nothing to the first-dimension product.
pub fn store_item(
    params: &Params,
    db: &mut [u64],
    instance: usize,
    trial: usize,
    item_idx: usize,
    coeffs: &[u64],
) {
    let instances = params.instances;
    let trials = params.n * params.n;
    let dim0 = params.dim0;
    let num_per = 1 << params.db_dim_2;
    let ii = item_idx % num_per;
    let j = item_idx / num_per;

    let mut db_item = PolyMatrixRaw::zero(params, 1, 1);
    for z in 0..params.poly_len {
        db_item.data[z] = recenter_mod(coeffs[z], params.pt_modulus, params.modulus);
    }

    let db_item_ntt = db_item.ntt();
    for z in 0..params.poly_len {
        let idx_dst = calc_index(
            &[instance, trial, z, ii, j],
            &[instances, trials, params.poly_len, num_per, dim0],
        );

        db[idx_dst] =
            db_item_ntt.data[z] | (db_item_ntt.data[params.poly_len + z] << PACKED_OFFSET_2);
    }
}

pub fn generate_random_db_and_get_item<R: Rng + ?Sized>(
    params: &Params,
    item_idx: usize,
    rng: &mut R,
) -> (PolyMatrixRaw, Vec<u64>) {
    let instances = params.instances;
    let trials = params.n * params.n;
    let num_items = params.num_items();
    let mut v = vec![0u64; db_words(params)];

    let mut item = PolyMatrixRaw::zero(params, params.instances * params.n, params.n);

    for instance in 0..instances {
        for trial in 0..trials {
            for i in 0..num_items {
                let mut db_item = PolyMatrixRaw::random_rng(params, 1, 1, rng);
                db_item.reduce_mod(params.pt_modulus);

                if i == item_idx {
                    item.copy_into(
                        &db_item,
                        instance * params.n + trial / params.n,
                        trial % params.n,
                    );
                }

                store_item(params, &mut v, instance, trial, i, &db_item.data);
            }
        }
    }
    (item, v)
}

pub fn fold_ciphertexts(
    params: &Params,
    v_cts: &mut Vec<PolyMatrixRaw>,
    v_folding: &Vec<PolyMatrixNTT>,
    v_folding_neg: &Vec<PolyMatrixNTT>,
) {
    if v_cts.len() == 1 {
        return;
    }

    let further_dims = log2(v_cts.len() as u64) as usize;
    let ell = v_folding[0].cols / 2;
    let mut ginv_c = PolyMatrixRaw::zero(&params, 2 * ell, 1);
    let mut ginv_c_ntt = PolyMatrixNTT::zero(&params, 2 * ell, 1);
    let mut prod = PolyMatrixNTT::zero(&params, 2, 1);
    let mut sum = PolyMatrixNTT::zero(&params, 2, 1);

    let mut num_per = v_cts.len();
    for cur_dim in 0..further_dims {
        num_per = num_per / 2;
        for i in 0..num_per {
            gadget_invert(&mut ginv_c, &v_cts[i]);
            to_ntt(&mut ginv_c_ntt, &ginv_c);
            multiply(
                &mut prod,
                &v_folding_neg[further_dims - 1 - cur_dim],
                &ginv_c_ntt,
            );
            gadget_invert(&mut ginv_c, &v_cts[num_per + i]);
            to_ntt(&mut ginv_c_ntt, &ginv_c);
            multiply(
                &mut sum,
                &v_folding[further_dims - 1 - cur_dim],
                &ginv_c_ntt,
            );
            add_into(&mut sum, &prod);
            from_ntt(&mut v_cts[i], &sum);
        }
    }
}

pub fn pack(params: &Params, v_ct: &Vec<PolyMatrixRaw>, v_w: &Vec<PolyMatrixNTT>) -> PolyMatrixNTT {
    assert!(v_ct.len() >= params.n * params.n);
    assert!(v_w.len() == params.n);
    assert!(v_ct[0].rows == 2);
    assert!(v_ct[0].cols == 1);
    assert!(v_w[0].rows == (params.n + 1));
    assert!(v_w[0].cols == params.t_conv);

    let mut result = PolyMatrixNTT::zero(params, params.n + 1, params.n);

    let mut ginv = PolyMatrixRaw::zero(params, params.t_conv, 1);
    let mut ginv_nttd = PolyMatrixNTT::zero(params, params.t_conv, 1);
    let mut prod = PolyMatrixNTT::zero(params, params.n + 1, 1);
    let mut ct_1 = PolyMatrixRaw::zero(params, 1, 1);
    let mut ct_2 = PolyMatrixRaw::zero(params, 1, 1);
    let mut ct_2_ntt = PolyMatrixNTT::zero(params, 1, 1);

    for c in 0..params.n {
        let mut v_int = PolyMatrixNTT::zero(&params, params.n + 1, 1);
        for r in 0..params.n {
            let w = &v_w[r];
            let ct = &v_ct[r * params.n + c];
            ct_1.get_poly_mut(0, 0).copy_from_slice(ct.get_poly(0, 0));
            ct_2.get_poly_mut(0, 0).copy_from_slice(ct.get_poly(1, 0));
            to_ntt(&mut ct_2_ntt, &ct_2);
            gadget_invert(&mut ginv, &ct_1);
            to_ntt(&mut ginv_nttd, &ginv);
            multiply(&mut prod, &w, &ginv_nttd);
            add_into_at(&mut v_int, &ct_2_ntt, 1 + r, 0);
            add_into(&mut v_int, &prod);
        }
        result.copy_into(&v_int, 0, c);
    }

    result
}

pub fn encode(params: &Params, v_packed_ct: &Vec<PolyMatrixRaw>) -> Vec<u8> {
    let q1 = 4 * params.pt_modulus;
    let q1_bits = log2_ceil(q1) as usize;
    let q2 = Q2_VALUES[params.q2_bits as usize];
    let q2_bits = params.q2_bits as usize;

    let num_bits = params.instances
        * ((q2_bits * params.n * params.poly_len)
            + (q1_bits * params.n * params.n * params.poly_len));
    let round_to = 64;
    let num_bytes_rounded_up = ((num_bits + round_to - 1) / round_to) * round_to / 8;

    let mut result = vec![0u8; num_bytes_rounded_up];
    let mut bit_offs = 0;
    for instance in 0..params.instances {
        let packed_ct = &v_packed_ct[instance];

        let mut first_row = packed_ct.submatrix(0, 0, 1, packed_ct.cols);
        let mut rest_rows = packed_ct.submatrix(1, 0, packed_ct.rows - 1, packed_ct.cols);
        first_row.apply_func(|x| rescale(x, params.modulus, q2));
        rest_rows.apply_func(|x| rescale(x, params.modulus, q1));

        let data = result.as_mut_slice();
        for i in 0..params.n * params.poly_len {
            write_arbitrary_bits(data, first_row.data[i], bit_offs, q2_bits);
            bit_offs += q2_bits;
        }
        for i in 0..params.n * params.n * params.poly_len {
            write_arbitrary_bits(data, rest_rows.data[i], bit_offs, q1_bits);
            bit_offs += q1_bits;
        }
    }
    result
}

pub fn get_v_folding_neg(params: &Params, v_folding: &Vec<PolyMatrixNTT>) -> Vec<PolyMatrixNTT> {
    let gadget_ntt = build_gadget(params, 2, 2 * params.t_gsw).ntt(); // TODO: make this better

    let v_folding_neg = (0..params.db_dim_2)
        .map(|i| {
            let mut ct_gsw_inv = PolyMatrixRaw::zero(params, 2, 2 * params.t_gsw);
            invert(&mut ct_gsw_inv, &v_folding[i].raw());
            let mut ct_gsw_neg = PolyMatrixNTT::zero(params, 2, 2 * params.t_gsw);
            add(&mut ct_gsw_neg, &gadget_ntt, &ct_gsw_inv.ntt());
            ct_gsw_neg
        })
        .collect();

    v_folding_neg
}

pub fn expand_query(
    params: &Params,
    public_params: &PublicParameters,
    query: &Query,
) -> (Vec<u64>, Vec<PolyMatrixNTT>) {
    // The real first-dimension rows (free first dimension): only these are
    // read out of the expansion and multiplied into the database.
    let dim0 = params.dim0;
    let further_dims = params.db_dim_2;

    let mut v_reg_reoriented;
    let mut v_folding;

    let g = params.g();
    let right_expanded = params.t_gsw * further_dims;
    let stop_round = params.stop_round();

    let mut v = Vec::new();
    for _ in 0..(1 << g) {
        v.push(PolyMatrixNTT::zero(params, 2, 1));
    }
    v[0].copy_into(&query.ct.ntt(), 0, 0);

    let v_conversion = &public_params.v_conversion[0];
    let v_w_left = &public_params.v_expansion_left;
    let v_w_right = &public_params.v_expansion_right;
    let v_neg1 = params.get_v_neg1();

    let mut v_reg_inp = Vec::with_capacity(dim0);
    let mut v_gsw_inp = Vec::with_capacity(right_expanded);
    if further_dims > 0 {
        coefficient_expansion(
            &mut v,
            g,
            stop_round,
            params,
            &v_w_left,
            &v_w_right,
            &v_neg1,
            params.t_gsw * params.db_dim_2,
        );

        for i in 0..dim0 {
            v_reg_inp.push(v[2 * i].clone());
        }
        for i in 0..right_expanded {
            v_gsw_inp.push(v[2 * i + 1].clone());
        }
    } else {
        coefficient_expansion(&mut v, g, 0, params, &v_w_left, &v_w_left, &v_neg1, 0);
        for i in 0..dim0 {
            v_reg_inp.push(v[i].clone());
        }
    }

    let v_reg_sz = dim0 * 2 * params.poly_len;
    v_reg_reoriented = vec![0u64; v_reg_sz];
    reorient_reg_ciphertexts(params, v_reg_reoriented.as_mut_slice(), &v_reg_inp);

    v_folding = Vec::new();
    for _ in 0..params.db_dim_2 {
        v_folding.push(PolyMatrixNTT::zero(params, 2, 2 * params.t_gsw));
    }

    regev_to_gsw(&mut v_folding, &v_gsw_inp, &v_conversion, params, 1, 0);

    (v_reg_reoriented, v_folding)
}

/// What the server holds for one query between the fold and the final
/// modulus switch: for each instance, the `n^2` Regev ciphertexts (`2 x 1`
/// polynomials modulo `q`, about `2^56`) of the folded result, one per
/// sub-database ("trial"). They are the sum point of the merge: coefficientwise
/// sums of such partial answers stay valid ciphertexts, and the one `pack` +
/// `encode` that follows is the only modulus switch.
pub type PartialAnswer = Vec<Vec<PolyMatrixRaw>>;

fn invalid_shape(what: &'static str) -> Error {
    Error::Mismatch { what }
}

impl PublicParameters {
    /// Check that the key families have the shapes `params` implies, so the
    /// server never indexes out of bounds on caller-supplied parameters.
    ///
    /// # Errors
    ///
    /// [`Error::Mismatch`] on a wrong count, a wrong matrix shape
    /// or foreign `params`.
    pub fn check(&self, params: &Params) -> Result<()> {
        let shaped = |v: &[PolyMatrixNTT], count: usize, rows: usize, cols: usize| {
            v.len() == count
                && v.iter().all(|m| {
                    m.rows == rows && m.cols == cols && m.data.len() == rows * cols * m.num_words()
                })
        };
        let ok = shaped(&self.v_packing, params.n, params.n + 1, params.t_conv)
            && shaped(&self.v_expansion_left, params.g(), 2, params.t_exp_left)
            && shaped(
                &self.v_expansion_right,
                params.stop_round() + 1,
                2,
                params.t_exp_right,
            )
            && shaped(&self.v_conversion, 1, 2, 2 * params.t_conv)
            && self
                .v_packing
                .iter()
                .chain(&self.v_expansion_left)
                .chain(&self.v_expansion_right)
                .chain(&self.v_conversion)
                .all(|m| m.params == *params);
        if ok {
            Ok(())
        } else {
            Err(invalid_shape(
                "public parameters do not match the parameters",
            ))
        }
    }
}

/// The server's work for one query on one database, up to and including the
/// fold: query expansion, the first-dimension product over the `dim0` real
/// rows, and folding along the `nu_2` fold dimension. The result is the
/// [`PartialAnswer`]; nothing is packed or switched yet.
///
/// `db` is the preprocessed database buffer (see `ibff_spiral::SpiralDb`):
/// `instances * n^2` slices of `dim0 * 2^nu_2 * poly_len` words.
///
/// # Errors
///
/// [`Error::ShapeMismatch`] if `db` does not have the length the
/// parameters imply; [`Error::Mismatch`] if the query or the
/// public parameters do not match `params`.
pub fn answer_partial(
    params: &Params,
    public_params: &PublicParameters,
    query: &Query,
    db: &[u64],
) -> Result<PartialAnswer> {
    let dim0 = params.dim0;
    let num_per = 1 << params.db_dim_2;
    let db_slice_sz = dim0 * num_per * params.poly_len;

    let expected = params.instances * params.n * params.n * db_slice_sz;
    if db.len() != expected {
        return Err(Error::ShapeMismatch {
            what: "database buffer",
            expected: u64_of(expected),
            got: u64_of(db.len()),
        });
    }
    if query.ct.params != *params
        || query.ct.rows != 2
        || query.ct.cols != 1
        || query.ct.data.len() != 2 * params.poly_len
    {
        return Err(invalid_shape("query does not match the parameters"));
    }
    public_params.check(params)?;
    if params.g() > params.poly_len_log2 {
        return Err(Error::invalid(
            "the packed query does not fit in one ring element",
        ));
    }

    let (v_reg_reoriented, v_folding) = expand_query(params, public_params, query);
    let v_folding_neg = get_v_folding_neg(params, &v_folding);

    let partial: PartialAnswer = (0..params.instances)
        .map(|instance| {
            let mut intermediate = Vec::with_capacity(num_per);
            let mut intermediate_raw = Vec::with_capacity(num_per);
            for _ in 0..num_per {
                intermediate.push(PolyMatrixNTT::zero(params, 2, 1));
                intermediate_raw.push(PolyMatrixRaw::zero(params, 2, 1));
            }

            let mut v_ct = Vec::new();

            for trial in 0..(params.n * params.n) {
                let idx = (instance * (params.n * params.n) + trial) * db_slice_sz;
                let cur_db = &db[idx..(idx + db_slice_sz)];

                multiply_reg_by_database(
                    &mut intermediate,
                    cur_db,
                    v_reg_reoriented.as_slice(),
                    params,
                    dim0,
                    num_per,
                );

                for i in 0..intermediate.len() {
                    from_ntt(&mut intermediate_raw[i], &intermediate[i]);
                }

                fold_ciphertexts(params, &mut intermediate_raw, &v_folding, &v_folding_neg);

                v_ct.push(intermediate_raw[0].clone());
            }

            v_ct
        })
        .collect();
    Ok(partial)
}

/// `acc += other`, coefficientwise modulo `q`: the homomorphic sum of two
/// partial answers (decryptions add, noises add). Both must come from the
/// same parameters and the same secret key.
///
/// # Errors
///
/// [`Error::Mismatch`] if the two partial answers do not have the
/// same structure.
pub fn add_partial_into(acc: &mut PartialAnswer, other: &PartialAnswer) -> Result<()> {
    let same_shape = acc.len() == other.len()
        && acc.iter().zip(other).all(|(a, b)| {
            a.len() == b.len()
                && a.iter()
                    .zip(b)
                    .all(|(x, y)| x.params == y.params && x.rows == y.rows && x.cols == y.cols)
        });
    if !same_shape {
        return Err(invalid_shape("partial answers have different shapes"));
    }
    for (a, b) in acc.iter_mut().zip(other) {
        for (x, y) in a.iter_mut().zip(b) {
            let q = x.params.modulus;
            for (u, &v) in x.data.iter_mut().zip(&y.data) {
                *u = (*u + v) % q;
            }
        }
    }
    Ok(())
}

/// The final modulus switch: `pack` the `n^2` Regev ciphertexts of each
/// instance into one `(n+1) x n` ciphertext and `encode` it (rescale to `q2`
/// / `4p`, bit-pack). This is the **only** switch of a merged answer; call it
/// once on the sum of the partial answers, never on each partial answer.
///
/// # Errors
///
/// [`Error::Mismatch`] if `partial` or `public_params` do not
/// match `params`.
pub fn pack_and_encode(
    params: &Params,
    public_params: &PublicParameters,
    partial: &PartialAnswer,
) -> Result<Vec<u8>> {
    public_params.check(params)?;
    let shaped = partial.len() == params.instances
        && partial.iter().all(|v_ct| {
            v_ct.len() == params.n * params.n
                && v_ct.iter().all(|c| {
                    c.params == *params
                        && c.rows == 2
                        && c.cols == 1
                        && c.data.len() == 2 * params.poly_len
                })
        });
    if !shaped {
        return Err(invalid_shape(
            "partial answer does not match the parameters",
        ));
    }
    let v_packed_ct: Vec<PolyMatrixRaw> = partial
        .iter()
        .map(|v_ct| pack(params, v_ct, &public_params.v_packing).raw())
        .collect();
    Ok(encode(params, &v_packed_ct))
}

/// Upstream's monolithic server: [`answer_partial`] followed by
/// [`pack_and_encode`].
///
/// # Errors
///
/// As the two steps.
pub fn process_query(
    params: &Params,
    public_params: &PublicParameters,
    query: &Query,
    db: &[u64],
) -> Result<Vec<u8>> {
    let partial = answer_partial(params, public_params, query, db)?;
    pack_and_encode(params, public_params, &partial)
}

#[cfg(test)]
mod test {
    use super::*;
    use crate::spiral::client::*;

    fn get_params() -> Params {
        get_fast_expansion_testing_params()
    }

    fn dec_reg(params: &Params, ct: &PolyMatrixNTT, client: &mut Client, scale_k: u64) -> u64 {
        let dec = client.decrypt_matrix_reg(ct).raw();
        let mut val = dec.data[0] as i64;
        if val >= (params.modulus / 2) as i64 {
            val -= params.modulus as i64;
        }
        let val_rounded = f64::round(val as f64 / scale_k as f64) as i64;
        if val_rounded == 0 { 0 } else { 1 }
    }

    fn dec_gsw(params: &Params, ct: &PolyMatrixNTT, client: &mut Client) -> u64 {
        let dec = client.decrypt_matrix_reg(ct).raw();
        let idx = 2 * (params.t_gsw - 1) * params.poly_len + params.poly_len; // this offset should encode a large value
        let mut val = dec.data[idx] as i64;
        if val >= (params.modulus / 2) as i64 {
            val -= params.modulus as i64;
        }
        if i64::abs(val) < (1i64 << 10) { 0 } else { 1 }
    }

    #[test]
    fn coefficient_expansion_is_correct() {
        let params = get_params();
        let v_neg1 = params.get_v_neg1();
        let mut rng = test_rng(11);
        let mut rng_pub = test_rng(12);
        let mut client = Client::init(&params);
        let public_params = client.generate_keys(&mut test_rng(14));

        let mut v = Vec::new();
        for _ in 0..(1 << (params.db_dim_1 + 1)) {
            v.push(PolyMatrixNTT::zero(&params, 2, 1));
        }

        let target = 7;
        let scale_k = params.modulus / params.pt_modulus;
        let mut sigma = PolyMatrixRaw::zero(&params, 1, 1);
        sigma.data[target] = scale_k;
        v[0] = client.encrypt_matrix_reg(&sigma.ntt(), &mut rng, &mut rng_pub);
        let test_ct = client.encrypt_matrix_reg(&sigma.ntt(), &mut rng, &mut rng_pub);

        let v_w_left = public_params.v_expansion_left;
        let v_w_right = public_params.v_expansion_right;
        coefficient_expansion(
            &mut v,
            params.g(),
            params.stop_round(),
            &params,
            &v_w_left,
            &v_w_right,
            &v_neg1,
            params.t_gsw * params.db_dim_2,
        );

        assert_eq!(dec_reg(&params, &test_ct, &mut client, scale_k), 0);

        for i in 0..v.len() {
            if i == target {
                assert_eq!(dec_reg(&params, &v[i], &mut client, scale_k), 1);
            } else {
                assert_eq!(dec_reg(&params, &v[i], &mut client, scale_k), 0);
            }
        }
    }

    #[test]
    fn regev_to_gsw_is_correct() {
        let params = params_from_spec(&ParamSpec {
            nu_2: 1,
            ..FAST_SPEC
        });
        let mut rng = test_rng(11);
        let mut rng_pub = test_rng(12);
        let mut client = Client::init(&params);
        let public_params = client.generate_keys(&mut test_rng(14));

        let mut enc_constant = |val| {
            let mut sigma = PolyMatrixRaw::zero(&params, 1, 1);
            sigma.data[0] = val;
            client.encrypt_matrix_reg(&sigma.ntt(), &mut rng, &mut rng_pub)
        };

        let v = &public_params.v_conversion[0];

        let bits_per = get_bits_per(&params, params.t_gsw);
        let mut v_inp_1 = Vec::new();
        let mut v_inp_0 = Vec::new();
        for i in 0..params.t_gsw {
            let val = 1u64 << (bits_per * i);
            v_inp_1.push(enc_constant(val));
            v_inp_0.push(enc_constant(0));
        }

        let mut v_gsw = Vec::new();
        v_gsw.push(PolyMatrixNTT::zero(&params, 2, 2 * params.t_gsw));

        regev_to_gsw(&mut v_gsw, &v_inp_1, v, &params, 1, 0);

        assert_eq!(dec_gsw(&params, &v_gsw[0], &mut client), 1);

        regev_to_gsw(&mut v_gsw, &v_inp_0, v, &params, 1, 0);

        assert_eq!(dec_gsw(&params, &v_gsw[0], &mut client), 0);
    }

    #[test]
    fn multiply_reg_by_database_is_correct() {
        let params = get_params();
        let mut seeded_rng = test_rng(13);
        let mut rng = test_rng(11);
        let mut rng_pub = test_rng(12);

        let dim0 = params.dim0;
        let num_per = 1 << params.db_dim_2;
        let scale_k = params.modulus / params.pt_modulus;

        let target_idx = (seeded_rng.next_u64() as usize) % (dim0 * num_per);
        let target_idx_dim0 = target_idx / num_per;
        let target_idx_num_per = target_idx % num_per;

        let mut client = Client::init(&params);
        _ = client.generate_keys(&mut test_rng(14));

        let (corr_item, db) =
            generate_random_db_and_get_item(&params, target_idx, &mut test_rng(16));

        let mut v_reg = Vec::new();
        for i in 0..dim0 {
            let val = if i == target_idx_dim0 { scale_k } else { 0 };
            let sigma = PolyMatrixRaw::single_value(&params, val).ntt();
            v_reg.push(client.encrypt_matrix_reg(&sigma, &mut rng, &mut rng_pub));
        }

        let v_reg_sz = dim0 * 2 * params.poly_len;
        let mut v_reg_reoriented = vec![0u64; v_reg_sz];
        reorient_reg_ciphertexts(&params, v_reg_reoriented.as_mut_slice(), &v_reg);

        let mut out = Vec::with_capacity(num_per);
        for _ in 0..dim0 {
            out.push(PolyMatrixNTT::zero(&params, 2, 1));
        }
        multiply_reg_by_database(
            &mut out,
            db.as_slice(),
            v_reg_reoriented.as_slice(),
            &params,
            dim0,
            num_per,
        );

        // decrypt
        let dec = client.decrypt_matrix_reg(&out[target_idx_num_per]).raw();
        let mut dec_rescaled = PolyMatrixRaw::zero(&params, 1, 1);
        for z in 0..params.poly_len {
            dec_rescaled.data[z] = rescale(dec.data[z], params.modulus, params.pt_modulus);
        }

        for z in 0..params.poly_len {
            assert_eq!(dec_rescaled.data[z], corr_item.data[z]);
        }
    }

    #[test]
    fn fold_ciphertexts_is_correct() {
        let params = get_params();
        let mut seeded_rng = test_rng(13);
        let mut rng = test_rng(11);
        let mut rng_pub = test_rng(12);

        let dim0 = params.dim0;
        let num_per = 1 << params.db_dim_2;
        let scale_k = params.modulus / params.pt_modulus;

        let target_idx = (seeded_rng.next_u64() as usize) % (dim0 * num_per);
        let target_idx_num_per = target_idx % num_per;

        let mut client = Client::init(&params);
        _ = client.generate_keys(&mut test_rng(14));

        let mut v_reg = Vec::new();
        for i in 0..num_per {
            let val = if i == target_idx_num_per { scale_k } else { 0 };
            let sigma = PolyMatrixRaw::single_value(&params, val).ntt();
            v_reg.push(client.encrypt_matrix_reg(&sigma, &mut rng, &mut rng_pub));
        }

        let mut v_reg_raw = Vec::new();
        for i in 0..num_per {
            v_reg_raw.push(v_reg[i].raw());
        }

        let bits_per = get_bits_per(&params, params.t_gsw);
        let mut v_folding = Vec::new();
        for i in 0..params.db_dim_2 {
            let bit = ((target_idx_num_per as u64) & (1 << (i as u64))) >> (i as u64);
            let mut ct_gsw = PolyMatrixNTT::zero(&params, 2, 2 * params.t_gsw);

            for j in 0..params.t_gsw {
                let value = (1u64 << (bits_per * j)) * bit;
                let sigma = PolyMatrixRaw::single_value(&params, value);
                let sigma_ntt = to_ntt_alloc(&sigma);
                let ct = client.encrypt_matrix_reg(&sigma_ntt, &mut rng, &mut rng_pub);
                ct_gsw.copy_into(&ct, 0, 2 * j + 1);
                let prod = &to_ntt_alloc(client.get_sk_reg()) * &sigma_ntt;
                let ct = &client.encrypt_matrix_reg(&prod, &mut rng, &mut rng_pub);
                ct_gsw.copy_into(&ct, 0, 2 * j);
            }

            v_folding.push(ct_gsw);
        }

        let gadget_ntt = build_gadget(&params, 2, 2 * params.t_gsw).ntt();
        let mut v_folding_neg = Vec::new();
        let mut ct_gsw_inv = PolyMatrixRaw::zero(&params, 2, 2 * params.t_gsw);
        for i in 0..params.db_dim_2 {
            invert(&mut ct_gsw_inv, &v_folding[i].raw());
            let mut ct_gsw_neg = PolyMatrixNTT::zero(&params, 2, 2 * params.t_gsw);
            add(&mut ct_gsw_neg, &gadget_ntt, &ct_gsw_inv.ntt());
            v_folding_neg.push(ct_gsw_neg);
        }

        fold_ciphertexts(&params, &mut v_reg_raw, &v_folding, &v_folding_neg);

        // decrypt
        assert_eq!(
            dec_reg(&params, &v_reg_raw[0].ntt(), &mut client, scale_k),
            1
        );
    }

    /// The item at `idx` of a database filled with `items[i]` (item `i`), as the
    /// `instances * n x n` polynomial matrix a decode returns.
    fn expected_item(
        params: &Params,
        items: &[Vec<u64>],
        trials: usize,
        idx: usize,
    ) -> PolyMatrixRaw {
        let mut item = PolyMatrixRaw::zero(params, params.n, params.n);
        for trial in 0..trials {
            item.get_poly_mut(trial / params.n, trial % params.n)
                .copy_from_slice(&items[idx * trials + trial]);
        }
        item
    }

    fn random_items(params: &Params, count: usize, seed: u64) -> Vec<Vec<u64>> {
        let mut rng = test_rng(seed);
        let trials = params.n * params.n;
        (0..count * trials)
            .map(|_| {
                let mut m = PolyMatrixRaw::random_rng(params, 1, 1, &mut rng);
                m.reduce_mod(params.pt_modulus);
                m.data
            })
            .collect()
    }

    fn build_db(params: &Params, items: &[Vec<u64>]) -> Vec<u64> {
        let trials = params.n * params.n;
        let mut db = vec![0u64; db_words(params)];
        for i in 0..items.len() / trials {
            for trial in 0..trials {
                store_item(params, &mut db, 0, trial, i, &items[i * trials + trial]);
            }
        }
        db
    }

    #[test]
    fn g_matches_upstream_formula_for_power_of_two_first_dim() {
        for (nu1, nu2, t_gsw) in [
            (6, 2, 8),
            (9, 6, 8),
            (10, 6, 10),
            (7, 1, 7),
            (5, 3, 4),
            (3, 4, 4),
        ] {
            let params = params_from_spec(&ParamSpec {
                nu_1: nu1,
                nu_2: nu2,
                t_gsw,
                ..FAST_SPEC
            });
            let upstream = log2_ceil_usize(t_gsw * nu2 + (1 << nu1));
            assert_eq!(params.g(), upstream, "nu1 {nu1} nu2 {nu2} t_gsw {t_gsw}");
        }
        // No fold dimension: no odd slots.
        let params = params_from_spec(&ParamSpec {
            nu_1: 6,
            nu_2: 0,
            ..FAST_SPEC
        });
        assert_eq!(params.g(), 6);
        // A free first dimension covers the even slots up to 2 (dim0 - 1) and
        // needs the same depth as the next power of two.
        let p2 = get_params();
        let fd = p2.with_dim0(40).unwrap();
        assert_eq!((fd.g(), fd.num_items()), (p2.g(), 40 * 4));
        assert!(
            p2.with_dim0(32).is_none() && p2.with_dim0(65).is_none() && p2.with_dim0(0).is_none()
        );
    }

    /// A free first dimension of `dim0 < 2^nu_1` real rows
    /// gives the same decoded answer as the same database zero-padded to
    /// `2^nu_1` rows (P2), with the very same keys and queries.
    #[test]
    fn free_first_dim_decodes_like_zero_padded_p2() {
        let p2 = get_params();
        let fd = p2.with_dim0(40).unwrap();
        let items = random_items(&fd, fd.num_items(), 31);
        let db_fd = build_db(&fd, &items);
        let db_p2 = build_db(&p2, &items);
        assert!(db_fd.len() < db_p2.len());

        // Same seed: identical secret key, public parameters and queries.
        let mut client_fd = Client::init(&fd);
        let mut client_p2 = Client::init(&p2);
        let pp_fd = client_fd.generate_keys(&mut test_rng(32));
        let pp_p2 = client_p2.generate_keys(&mut test_rng(32));
        assert_eq!(
            pp_fd.serialize(),
            pp_p2.serialize(),
            "public parameters unchanged"
        );

        for idx in [0usize, 3, 77, 159] {
            let q_fd = client_fd
                .generate_query(idx, &mut test_rng(33 + idx as u64))
                .unwrap();
            let q_p2 = client_p2
                .generate_query(idx, &mut test_rng(33 + idx as u64))
                .unwrap();
            assert_eq!(q_fd.ct.data, q_p2.ct.data, "queries unchanged");

            let r_fd = process_query(&fd, &pp_fd, &q_fd, &db_fd).unwrap();
            let r_p2 = process_query(&p2, &pp_p2, &q_p2, &db_p2).unwrap();
            let got_fd = client_fd.decode_response_raw(&r_fd).unwrap();
            let got_p2 = client_p2.decode_response_raw(&r_p2).unwrap();
            let want = expected_item(&fd, &items, fd.n * fd.n, idx);
            assert_eq!(got_fd.data, want.data, "FD decode, item {idx}");
            assert_eq!(got_p2.data, want.data, "P2 decode, item {idx}");
        }
    }

    /// The sum of two partial answers (same key, different databases, one
    /// public-parameter set), packed and switched once, decodes to the sum
    /// of the two items modulo `p`.
    #[test]
    fn summed_partial_answers_decode_to_the_sum_of_the_items() {
        let params = get_params();
        let trials = params.n * params.n;
        let items_a = random_items(&params, params.num_items(), 41);
        let items_b = random_items(&params, params.num_items(), 42);
        let (db_a, db_b) = (build_db(&params, &items_a), build_db(&params, &items_b));

        let mut client = Client::init(&params);
        let pp = client.generate_keys(&mut test_rng(43));
        let (ia, ib) = (17usize, 200usize);
        let qa = client.generate_query(ia, &mut test_rng(44)).unwrap();
        let qb = client.generate_query(ib, &mut test_rng(45)).unwrap();

        let mut acc = answer_partial(&params, &pp, &qa, &db_a).unwrap();
        let pb = answer_partial(&params, &pp, &qb, &db_b).unwrap();
        add_partial_into(&mut acc, &pb).unwrap();
        let response = pack_and_encode(&params, &pp, &acc).unwrap();
        assert_eq!(response.len(), params.response_bytes());
        let got = client.decode_response_raw(&response).unwrap();

        let (a, b) = (
            expected_item(&params, &items_a, trials, ia),
            expected_item(&params, &items_b, trials, ib),
        );
        for z in 0..got.data.len() {
            assert_eq!(
                got.data[z],
                (a.data[z] + b.data[z]) % params.pt_modulus,
                "at {z}"
            );
        }
        // Malformed inputs are errors, not panics.
        assert!(answer_partial(&params, &pp, &qa, &db_a[1..]).is_err());
        let mut short = acc.clone();
        short.pop();
        assert!(add_partial_into(&mut short, &pb).is_err());
        assert!(client.decode_response_raw(&response[1..]).is_err());
    }

    fn full_protocol_is_correct_for_params(params: &Params) {
        let mut seeded_rng = test_rng(13);

        let target_idx =
            (seeded_rng.next_u64() as usize) % (1 << (params.db_dim_1 + params.db_dim_2));

        let mut client = Client::init(&params);

        let public_params = client.generate_keys(&mut test_rng(14));
        let pp_serialized = public_params.serialize();
        let pp = PublicParameters::deserialize(params, &pp_serialized).unwrap();
        let query = client
            .generate_query(target_idx, &mut test_rng(15))
            .unwrap();

        let (corr_item, db) =
            generate_random_db_and_get_item(params, target_idx, &mut test_rng(16));

        let response = process_query(params, &pp, &query, db.as_slice()).unwrap();

        let result = client.decode_response(response.as_slice()).unwrap();
        // Decoding is repeatable with the cached tables.
        assert_eq!(
            result,
            client.decode_response(response.as_slice()).unwrap(),
            "second decode differs"
        );

        let p_bits = log2_ceil(params.pt_modulus) as usize;
        let corr_result = corr_item.to_vec(p_bits, params.modp_words_per_chunk());

        assert_eq!(result.len(), corr_result.len());

        for z in 0..corr_result.len() {
            assert_eq!(result[z], corr_result[z], "at {:?}", z);
        }
    }

    #[test]
    fn full_protocol_is_correct() {
        full_protocol_is_correct_for_params(&get_params());
    }

    #[test]
    #[ignore = "larger parameters (4 instances, 2^14 items per instance); slow"]
    fn larger_full_protocol_is_correct() {
        let params = params_from_spec(&ParamSpec {
            n: 2,
            nu_1: 9,
            nu_2: 5,
            p: 256,
            q2_bits: 22,
            t_gsw: 7,
            t_conv: 3,
            t_exp_left: 5,
            t_exp_right: 5,
            instances: 4,
            db_item_size: 32768,
        });

        full_protocol_is_correct_for_params(&params);
    }
}

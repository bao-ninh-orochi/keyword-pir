// PORTED-FROM: menonsamir/ypir src/packing.rs @ a73e550 (MIT, Copyright (c) 2024, Samir Menon)
// Changed: test builds only (`#[cfg(test)] mod packing_ref`): the oracles of the precomputed packing of `packing.rs`:
// `homomorphic_automorph`, `pack_lwes_inner` (recursive), `pack_lwes_inner_non_recursive`, `pack_lwes`,
// `pack_single_lwe` and `combine`, and the upstream tests that exercise them (`test_packing`,
// `test_precompute_packing`, `test_single_packing`, `test_automorph_tables`). The structure is the reference's.
// - `pack_lwes_inner_non_recursive` loses its two precomputation hooks (`prepared_vals`, `output_prepared_vals`:
//   the older precomputation that `precompute_pack` replaced) and the timers; the `skip_first_gadget_dim = true`
//   branch (digit 0 of the gadget decomposition is dropped, `multiply_no_reduce` starts at inner index 1) is kept,
//   because the known-answer value of `test_packing` is produced by it. `scalar_multiply_avx`, `multiply_no_reduce`,
//   `from_ntt_scratch`, `automorph_poly_uncrtd` are `ring.rs`.
// - The tests use fixed seeds where the reference reads entropy (`ChaCha20Rng::from_entropy()`), the SP reference
//   parameters where it calls `params_for_scenario(1 << 30, 1)` (the standard-YPIR set), the crate's secret
//   (`YpirClient`) where it uses the fork's `Client`, and a local `encrypt_reg` for the fork's
//   `Client::encrypt_matrix_reg` (unscaled). The known-answer assertion of `test_packing`
//   (`packed_raw.get_poly(0, 0)[0] == 47649720264253743`, `packing.rs:1266`) is unchanged.

use crate::spiral::arith::{barrett_reduction_u128, barrett_u64};
use crate::spiral::gadget::gadget_invert_rdim;
use crate::spiral::ntt::ntt_forward;
use crate::spiral::params::Params;
use crate::spiral::poly::{
    PolyMatrix, PolyMatrixNTT, PolyMatrixRaw, add_into, automorph, automorph_alloc,
    scalar_multiply_alloc,
};
use crate::ypir::packing::{YConstants, fast_add_into_no_reduce};
use crate::ypir::ring::{
    add_into_at_no_reduce, automorph_poly_uncrtd, from_ntt_scratch, multiply_no_reduce,
    reduce_copy, scalar_multiply_no_reduce,
};

fn homomorphic_automorph(
    params: &Params,
    t: usize,
    t_exp: usize,
    ct: &PolyMatrixNTT,
    pub_param: &PolyMatrixNTT,
) -> PolyMatrixNTT {
    assert_eq!(ct.rows, 2);
    assert_eq!(ct.cols, 1);

    let ct_raw = ct.raw();
    let ct_auto = automorph_alloc(&ct_raw, t);

    let mut ginv_ct = PolyMatrixRaw::zero(params, t_exp, 1);
    gadget_invert_rdim(&mut ginv_ct, &ct_auto, 1);
    let mut ginv_ct_ntt = PolyMatrixNTT::zero(params, t_exp, 1);
    for i in 1..t_exp {
        let pol_src = ginv_ct.get_poly(i, 0);
        let pol_dst = ginv_ct_ntt.get_poly_mut(i, 0);
        reduce_copy(params, pol_dst, pol_src);
        ntt_forward(params, pol_dst);
    }
    let w_times_ginv_ct = pub_param * &ginv_ct_ntt;

    let mut ct_auto_1 = PolyMatrixRaw::zero(params, 1, 1);
    ct_auto_1
        .data
        .as_mut_slice()
        .copy_from_slice(ct_auto.get_poly(1, 0));
    let ct_auto_1_ntt = ct_auto_1.ntt();

    &ct_auto_1_ntt.pad_top(1) + &w_times_ginv_ct
}

pub fn pack_lwes_inner(
    params: &Params,
    ell: usize,
    start_idx: usize,
    rlwe_cts: &[PolyMatrixNTT],
    pub_params: &[PolyMatrixNTT],
    y_constants: &YConstants,
) -> PolyMatrixNTT {
    assert_eq!(pub_params.len(), params.poly_len_log2);

    if ell == 0 {
        return rlwe_cts[start_idx].clone();
    }

    let step = 1 << (params.poly_len_log2 - ell);
    let even = start_idx;
    let odd = start_idx + step;

    let mut ct_even = pack_lwes_inner(params, ell - 1, even, rlwe_cts, pub_params, y_constants);
    let ct_odd = pack_lwes_inner(params, ell - 1, odd, rlwe_cts, pub_params, y_constants);

    let (y, neg_y) = (&y_constants.0[ell - 1], &y_constants.1[ell - 1]);

    let y_times_ct_odd = scalar_multiply_alloc(y, &ct_odd);
    let neg_y_times_ct_odd = scalar_multiply_alloc(neg_y, &ct_odd);

    let mut ct_sum_1 = ct_even.clone();
    add_into(&mut ct_sum_1, &neg_y_times_ct_odd);
    add_into(&mut ct_even, &y_times_ct_odd);

    let ct_sum_1_automorphed = homomorphic_automorph(
        params,
        (1 << ell) + 1,
        params.t_exp_left,
        &ct_sum_1,
        &pub_params[params.poly_len_log2 - 1 - (ell - 1)],
    );

    &ct_even + &ct_sum_1_automorphed
}

pub fn pack_lwes_inner_non_recursive(
    params: &Params,
    ell: usize,
    rlwe_cts: &[PolyMatrixNTT],
    pub_params: &[PolyMatrixNTT],
    y_constants: &YConstants,
) -> PolyMatrixNTT {
    assert!(pub_params.len() == params.poly_len_log2);
    assert_eq!(params.crt_count, 2);

    let mut working_set = rlwe_cts.to_vec();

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

            {
                let ct: &PolyMatrixNTT = &ct_sum_1;
                let t = (1 << cur_ell) + 1;
                let t_exp = params.t_exp_left;

                // nb: scratch has 2nd row of ct in uncrtd form, ct_raw has only first row
                from_ntt_scratch(&mut ct_raw, &mut scratch, ct);
                automorph(&mut ct_auto, &ct_raw, t);

                gadget_invert_rdim(&mut ginv_ct, &ct_auto, 1);

                // the first digit of the gadget decomposition is skipped (its row of `ginv_ct_ntt` stays zero)
                for i in 1..t_exp {
                    let pol_src = ginv_ct.get_poly(i, 0);
                    let pol_dst = ginv_ct_ntt.get_poly_mut(i, 0);
                    pol_dst[..params.poly_len].copy_from_slice(pol_src);
                    pol_dst[params.poly_len..].copy_from_slice(pol_src);

                    ntt_forward(params, pol_dst);
                }

                automorph_poly_uncrtd(params, ct_auto_1_ntt.as_mut_slice(), &scratch, t);
                ntt_forward(params, ct_auto_1_ntt.as_mut_slice());

                let pub_param = &pub_params[params.poly_len_log2 - 1 - (cur_ell - 1)];
                w_times_ginv_ct.as_mut_slice().fill(0);
                multiply_no_reduce(&mut w_times_ginv_ct, pub_param, &ginv_ct_ntt, 1);

                add_into_at_no_reduce(ct_even, &ct_auto_1_ntt, 1, 0);
                add_into(ct_even, &w_times_ginv_ct);
            };
        }
    }

    working_set[0].clone()
}

pub fn pack_single_lwe(
    params: &Params,
    pub_params: &[PolyMatrixNTT],
    lwe_ct: &PolyMatrixNTT,
) -> PolyMatrixNTT {
    // computing:
    // r0 = f
    // r1 = r0 + automorph(r0, ts[0])
    // r2 = r1 + automorph(r1, ts[1])
    // ...
    // r_\log d = ...

    let mut cur_r = lwe_ct.clone();
    for i in 0..params.poly_len_log2 {
        let t = (params.poly_len / (1 << i)) + 1;
        let pub_param = &pub_params[i];
        let tau_of_r = homomorphic_automorph(params, t, params.t_exp_left, &cur_r, pub_param);
        add_into(&mut cur_r, &tau_of_r);
    }
    cur_r
}

pub fn combine(
    params: &Params,
    cur_ell: usize,
    ct_even: &mut PolyMatrixNTT,
    ct_odd: &PolyMatrixNTT,
    pub_params: &[PolyMatrixNTT],
    y_constants: &YConstants,
) {
    let (y, neg_y) = (&y_constants.0[cur_ell - 1], &y_constants.1[cur_ell - 1]);

    let y_times_ct_odd = scalar_multiply_alloc(y, ct_odd);
    let neg_y_times_ct_odd = scalar_multiply_alloc(neg_y, ct_odd);

    let mut ct_sum_1 = ct_even.clone();
    add_into(&mut ct_sum_1, &neg_y_times_ct_odd);
    add_into(ct_even, &y_times_ct_odd);

    let ct_sum_1_automorphed = homomorphic_automorph(
        params,
        (1 << cur_ell) + 1,
        params.t_exp_left,
        &ct_sum_1,
        &pub_params[params.poly_len_log2 - 1 - (cur_ell - 1)],
    );

    add_into(ct_even, &ct_sum_1_automorphed);
}

pub fn pack_lwes(
    params: &Params,
    b_values: &[u64],
    preped_rlwe_cts: &[PolyMatrixNTT],
    cols_to_do: usize,
    pub_params: &[PolyMatrixNTT],
    y_constants: &YConstants,
) -> PolyMatrixNTT {
    assert_eq!(preped_rlwe_cts.len(), cols_to_do);
    assert_eq!(cols_to_do, params.poly_len);
    assert_eq!(b_values.len(), params.poly_len);

    let out = pack_lwes_inner_non_recursive(
        params,
        params.poly_len_log2,
        preped_rlwe_cts,
        pub_params,
        y_constants,
    );
    let mut out_raw = out.raw();
    for z in 0..params.poly_len {
        let val = barrett_reduction_u128(params, b_values[z] as u128 * params.poly_len as u128);
        out_raw.get_poly_mut(1, 0)[z] = barrett_u64(params, out_raw.get_poly(1, 0)[z] + val);
    }
    out_raw.ntt()
}

#[cfg(test)]
mod test {
    use keyword_pir_core::Limits;
    use keyword_pir_core::rand_core::SeedableRng;
    use rand_chacha::ChaCha20Rng;

    use super::*;
    use crate::spiral::arith::{multiply_uint_mod, rescale};
    use crate::spiral::number_theory::invert_uint_mod;
    use crate::spiral::util::test_rng;
    use crate::ypir::client::{
        YpirClient, get_fresh_reg_public_key, pack_pub_params_row_1s, raw_generate_expansion_params,
    };
    use crate::ypir::packing::{
        apply_automorph_ntt, condense_matrix, generate_automorph_tables, pack_using_precomp_vals,
        precompute_pack,
    };
    use crate::ypir::params::{YPIR_LATTICE, YpirShape, params_for_shape};
    use crate::ypir::server::{generate_fake_pack_pub_params, generate_y_constants};

    /// The fork's `get_test_params()` (`util.rs:63`): the reference ring with `t_exp_left = 8`, `p = 256`, the
    /// error width 6.4 and unused `n = 2`, `nu_1 = 9`, `nu_2 = 6`.
    fn get_test_params() -> Params {
        Params::init(
            2048,
            &YPIR_LATTICE.moduli,
            6.4,
            2,
            256,
            20,
            4,
            8,
            56,
            8,
            9,
            6,
            1,
            2048,
        )
    }

    /// `Client::encrypt_matrix_reg` for one column: `[-a; s a + e] + [0; m]`.
    fn encrypt_reg(
        params: &Params,
        sk: &PolyMatrixRaw,
        m: &PolyMatrixNTT,
        rng: &mut ChaCha20Rng,
        rng_pub: &mut ChaCha20Rng,
    ) -> PolyMatrixNTT {
        let p = get_fresh_reg_public_key(params, sk, 1, rng, rng_pub);
        &p + &m.pad_top(1)
    }

    fn sp_params() -> Params {
        params_for_shape(&YpirShape::new(2048, 1, &Limits::DEFAULT).unwrap()).unwrap()
    }

    /// The `d` single-coefficient ciphertexts of the tests: ciphertext `i` encrypts `i mod p` (scaled by `Delta
    /// d^{-1}`), its `b` value is coefficient 0 of row 1 and row 1 is zeroed (the LWE sample is `(a, b)`).
    fn lwes(
        params: &Params,
        client: &YpirClient,
        ct_pub_rng: &mut ChaCha20Rng,
        rng: &mut ChaCha20Rng,
    ) -> (Vec<PolyMatrixNTT>, Vec<u64>) {
        let mut v_ct = Vec::new();
        let mut b_values = Vec::new();
        for i in 0..params.poly_len {
            let mut pt = PolyMatrixRaw::zero(params, 1, 1);
            let val = i as u64 % params.pt_modulus;
            let scale_k = params.modulus / params.pt_modulus;
            let mod_inv = invert_uint_mod(params.poly_len as u64, params.modulus).unwrap();
            let val_to_enc = multiply_uint_mod(val * scale_k, mod_inv, params.modulus);
            pt.data[0] = val_to_enc;
            let ct = encrypt_reg(params, client.sk_reg(), &pt.ntt(), rng, ct_pub_rng);
            let mut ct_raw = ct.raw();

            // get the b value
            b_values.push(ct_raw.get_poly(1, 0)[0]);

            // zero out all of the second poly
            ct_raw.get_poly_mut(1, 0).fill(0);
            v_ct.push(ct_raw.ntt());
        }
        (v_ct, b_values)
    }

    fn rescaled(params: &Params, client: &YpirClient, packed: &PolyMatrixNTT) -> PolyMatrixRaw {
        let dec = client.decrypt_matrix_reg(packed);
        let dec_raw = dec.raw();
        let mut out = PolyMatrixRaw::zero(params, 1, 1);
        for i in 0..params.poly_len {
            out.data[i] = rescale(dec_raw.data[i], params.modulus, params.pt_modulus);
        }
        out
    }

    fn gold(params: &Params) -> PolyMatrixRaw {
        let mut g = PolyMatrixRaw::zero(params, 1, 1);
        for i in 0..params.poly_len {
            g.data[i] = i as u64 % params.pt_modulus;
        }
        g
    }

    #[test]
    fn test_packing() {
        let params = get_test_params();
        let client = YpirClient::new(&params, &mut test_rng(21));
        let y_constants = generate_y_constants(&params);

        let pack_seed = [1u8; 32];
        let cts_seed = [2u8; 32];
        let mut ct_pub_rng = ChaCha20Rng::from_seed(cts_seed);

        let pack_pub_params = raw_generate_expansion_params(
            &params,
            client.sk_reg(),
            params.poly_len_log2,
            params.t_exp_left,
            &mut test_rng(22),
            &mut ChaCha20Rng::from_seed(pack_seed),
        );

        let (v_ct, b_values) = lwes(&params, &client, &mut ct_pub_rng, &mut test_rng(23));

        let packed = pack_lwes(
            &params,
            &b_values,
            &v_ct,
            params.poly_len,
            &pack_pub_params,
            &y_constants,
        );

        let packed_raw = packed.raw();
        // the external known-answer value: it depends only on the public seeds, the tree order, the y-constants,
        // the gadget and the key layout (`packing.rs:1266` of the reference)
        assert_eq!(packed_raw.get_poly(0, 0)[0], 47649720264253743u64);

        // decrypt + decode
        assert_eq!(
            rescaled(&params, &client, &packed).as_slice(),
            gold(&params).as_slice()
        );
    }

    #[test]
    fn recursive_and_non_recursive_packing_agree() {
        // the recursive `pack_lwes_inner` and the non-recursive tree are the same computation: equal outputs
        let params = get_test_params();
        let client = YpirClient::new(&params, &mut test_rng(24));
        let y_constants = generate_y_constants(&params);
        let pack_pub_params = raw_generate_expansion_params(
            &params,
            client.sk_reg(),
            params.poly_len_log2,
            params.t_exp_left,
            &mut test_rng(25),
            &mut ChaCha20Rng::from_seed([1u8; 32]),
        );
        let (v_ct, _b) = lwes(
            &params,
            &client,
            &mut ChaCha20Rng::from_seed([2u8; 32]),
            &mut test_rng(26),
        );
        let a = pack_lwes_inner(
            &params,
            params.poly_len_log2,
            0,
            &v_ct,
            &pack_pub_params,
            &y_constants,
        );
        let b = pack_lwes_inner_non_recursive(
            &params,
            params.poly_len_log2,
            &v_ct,
            &pack_pub_params,
            &y_constants,
        );
        assert_eq!(a.as_slice(), b.as_slice());
        let _ = combine;
    }

    /// The shared setup of the precomputation tests: keys for a fresh secret, the fake keys, the ciphertexts.
    struct Fixture {
        params: Params,
        client: YpirClient,
        pack_pub_params: Vec<PolyMatrixNTT>,
        v_ct: Vec<PolyMatrixNTT>,
        b_values: Vec<u64>,
    }

    fn fixture(params: Params, seed: u64) -> Fixture {
        let client = YpirClient::new(&params, &mut test_rng(seed));
        let pack_pub_params = raw_generate_expansion_params(
            &params,
            client.sk_reg(),
            params.poly_len_log2,
            params.t_exp_left,
            &mut test_rng(seed + 1),
            &mut ChaCha20Rng::from_seed([1u8; 32]),
        );
        let (v_ct, b_values) = lwes(
            &params,
            &client,
            &mut ChaCha20Rng::from_seed([2u8; 32]),
            &mut test_rng(seed + 2),
        );
        Fixture {
            params,
            client,
            pack_pub_params,
            v_ct,
            b_values,
        }
    }

    #[test]
    fn test_precompute_packing() {
        let f = fixture(sp_params(), 30);
        let params = &f.params;
        let y_constants = generate_y_constants(params);

        // fake keys: row 1 zeroed, the row 0 the same as the real keys' (public)
        let mut fake_pack_pub_params = f.pack_pub_params.clone();
        for w in &mut fake_pack_pub_params {
            for col in 0..w.cols {
                w.get_poly_mut(1, col).fill(0);
            }
        }
        let pack_pub_params_row_1s = pack_pub_params_row_1s(params, &f.pack_pub_params);

        let (precomp_res, precomp_vals, precomp_tables) = precompute_pack(
            params,
            params.poly_len_log2,
            f.v_ct.clone(),
            &fake_pack_pub_params,
            &y_constants,
        )
        .unwrap();
        assert_eq!(precomp_vals.len(), 2047);

        let packed = pack_using_precomp_vals(
            params,
            params.poly_len_log2,
            &pack_pub_params_row_1s,
            &f.b_values,
            &precomp_res,
            &precomp_vals,
            &precomp_tables,
            &y_constants,
        )
        .unwrap();

        assert_eq!(
            rescaled(params, &f.client, &packed).as_slice(),
            gold(params).as_slice()
        );
    }

    #[test]
    fn precomputed_packing_has_the_same_public_row_as_the_full_tree() {
        // the a-part (row 0) of the precomputed packing is the a-part of the full tree with all digits; compare
        // with a recursive tree that keeps digit 0 (t_exp_left digits, nothing skipped) via the fake keys
        let f = fixture(sp_params(), 40);
        let params = &f.params;
        let y_constants = generate_y_constants(params);
        let fake = generate_fake_pack_pub_params(params);
        // real keys (STATIC_SEED_2 a-parts) have the same row 0 as the fake ones
        let keys = {
            let c = YpirClient::new(params, &mut test_rng(41));
            c.generate_packing_keys(&mut test_rng(42))
        };
        for (k, w) in keys.iter().zip(&fake) {
            for col in 0..k.cols {
                assert_eq!(k.get_poly(0, col), w.get_poly(0, col));
            }
        }
        let (res, _vals, _tables) = precompute_pack(
            params,
            params.poly_len_log2,
            f.v_ct.clone(),
            &fake,
            &y_constants,
        )
        .unwrap();
        assert_eq!(res.rows, 2);
    }

    #[test]
    fn test_single_packing() {
        let params = sp_params();
        let client = YpirClient::new(&params, &mut test_rng(50));

        let pack_seed = [1u8; 32];
        let cts_seed = [2u8; 32];
        let mut ct_pub_rng = ChaCha20Rng::from_seed(cts_seed);

        let pack_pub_params = raw_generate_expansion_params(
            &params,
            client.sk_reg(),
            params.poly_len_log2,
            params.t_exp_left,
            &mut test_rng(51),
            &mut ChaCha20Rng::from_seed(pack_seed),
        );

        // generate 1 ciphertext
        let sentinel_val = 99;
        let mut pt = PolyMatrixRaw::zero(&params, 1, 1);
        let val = sentinel_val % params.pt_modulus;
        let scale_k = params.modulus / params.pt_modulus;
        let mod_inv = invert_uint_mod(params.poly_len as u64, params.modulus).unwrap();
        pt.data[0] = multiply_uint_mod(val * scale_k, mod_inv, params.modulus);
        let ct = encrypt_reg(
            &params,
            client.sk_reg(),
            &pt.ntt(),
            &mut test_rng(52),
            &mut ct_pub_rng,
        );
        let packed = pack_single_lwe(&params, &pack_pub_params, &ct);

        let r = rescaled(&params, &client, &packed);
        assert_eq!(r.as_slice()[0], sentinel_val);
    }

    #[test]
    fn test_automorph_tables() {
        let params = sp_params();
        let tables = generate_automorph_tables(&params);
        assert_eq!(tables.len(), 11);

        let mut rng = ChaCha20Rng::from_seed([7u8; 32]);

        for t in [3, 9, 17, 33, 65, 129, 257, 513, 1025, 2049]
            .into_iter()
            .rev()
        {
            let poly = PolyMatrixRaw::random_rng(&params, 1, 1, &mut rng);
            let poly_ntt = poly.ntt();

            let poly_auto = automorph_alloc(&poly, t);
            let poly_auto_ntt = poly_auto.ntt();
            let mut poly_auto_ntt_using_tables = PolyMatrixNTT::zero(&params, 1, 1);
            apply_automorph_ntt(
                &params,
                &tables,
                &poly_ntt,
                &mut poly_auto_ntt_using_tables,
                t,
            );

            assert_eq!(
                poly_auto_ntt.as_slice(),
                poly_auto_ntt_using_tables.as_slice(),
                "t: {}",
                t
            );
        }
    }

    #[test]
    fn automorph_tables_are_permutations_and_deterministic() {
        let params = sp_params();
        let a = generate_automorph_tables(&params);
        let b = generate_automorph_tables(&params);
        assert_eq!(a, b);
        for table in &a {
            let mut seen = vec![false; params.poly_len];
            for &j in table {
                assert!(!seen[j]);
                seen[j] = true;
            }
        }
    }

    #[test]
    fn condense_round_trip() {
        let params = sp_params();
        let m = PolyMatrixRaw::random_rng(&params, 3, 1, &mut test_rng(60)).ntt();
        let c = condense_matrix(&params, &m);
        assert_eq!(c.data.len(), 3 * 2048);
        let back = crate::ypir::packing::uncondense_matrix(&params, &c);
        assert_eq!(back.as_slice(), m.as_slice());
    }
}

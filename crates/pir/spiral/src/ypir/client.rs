// PORTED-FROM: menonsamir/ypir src/client.rs @ a73e550 (MIT, Copyright (c) 2024, Samir Menon)
// Changed: the SimplePIR path only. Ported: `rlwe_to_lwe_last_row`, `pack_query`, `get_reg_sample`,
// `get_fresh_reg_public_key`, `raw_generate_expansion_params` and `YClient::generate_query_impl` (as
// `YpirClient::generate_query_impl`), `YClient::generate_query` (`packing = true` branch) and the decryption of
// `scheme.rs` (`decrypt_ct_reg_measured`, here `decrypt_ct_reg`; the measurement is `noise.rs`). Not ported: the
// LWE client and the `packing = false` branch (standard YPIR), `rlwe_to_lwe`, `generate_matrix_ring`,
// `decode_response`, `YClient::lwe_client`. The matrices are lifetime-free; `AlignedMemory64` is `Vec<u64>`
// (`pack_query` returns a `Vec`). Randomness: secrets and noise come only from the caller's `CryptoRng` (a ChaCha20
// stream seeded with 32 bytes of it, as `spiral/client.rs` does); the public streams are seeded as upstream seeds
// them (`get_seed(SEED_0)`, `STATIC_SEED_2`), so the known-answer test can reproduce them. The reference's client
// is the fork's `spiral-rs::Client`; its two methods this file needs are written here, `YpirClient` owning its own
// secret: `generate_secret_keys`, replaced by `gen_gaussian_secret`: **the paper's discrete Gaussian secret** of the error's
// width (Sec. 4.3; P16, 131.50 bits by the full estimator), where the reference code samples a sparse ternary secret (256 `+1`,
// 256 `-1`, shuffled, 121.35 bits), the one deliberate deviation from the reference code, `params::YpirLattice::secret_width` and `encrypt_matrix_scaled_reg` with its
// private helpers `get_scaled_regev_sample` and `get_fresh_scaled_reg_public_key` (for one message column, which is
// all `generate_query_impl` uses), as the free function `encrypt_scaled`; the noise is the constant-time
// `PolyMatrixRaw::noise` instead of the fork's `fast_noise`. The query size is checked (`index < rows`), not
// asserted. The secret is wiped on drop (`zeroize`). Phase 2: the public seeds are arguments (`*_with` variants; the
// methods without `_with` use the reference's fixed seeds), and `secret_coefficients` / `from_secret_coefficients` let the wrapper keep the secret in
// its query state.

use keyword_pir_core::rand_core::{CryptoRng, SeedableRng};
use keyword_pir_core::{Error, Result};
use rand_chacha::ChaCha20Rng;
use zeroize::Zeroize;

use crate::spiral::arith::rescale;
use crate::spiral::client::matrix_with_identity;
use crate::spiral::discrete_gaussian::DiscreteGaussian;
use crate::spiral::gadget::build_gadget;
use crate::spiral::number_theory::invert_uint_mod;
use crate::spiral::params::Params;
use crate::spiral::poly::{
    PolyMatrix, PolyMatrixNTT, PolyMatrixRaw, automorph_alloc, scalar_multiply_alloc,
};
use crate::ypir::modswitch;
use crate::ypir::packing::{Condensed, condense_matrix};
use crate::ypir::params::{STATIC_SEED_2, YPIR_LATTICE, YpirSeeds, get_seed, q_prime_1, q_prime_2};

/// The `b` scalar of each query ciphertext: the last row (`rlwe_to_lwe_last_row`).
pub fn rlwe_to_lwe_last_row(_params: &Params, ct: &PolyMatrixRaw) -> Vec<u64> {
    ct.get_poly(1, 0).to_vec()
}

/// CRT-pack the query words for the first pass: `x -> (x mod q0) | (x mod q1) << 32`.
pub fn pack_query(params: &Params, query: &[u64]) -> Vec<u64> {
    query
        .iter()
        .map(|x| {
            let crt0 = *x % params.moduli[0];
            let crt1 = *x % params.moduli[1];
            crt0 | (crt1 << 32)
        })
        .collect()
}

/// A ChaCha20 stream seeded with 32 bytes from `rng` (works for `?Sized` rngs).
fn chacha_from<R: CryptoRng + ?Sized>(rng: &mut R) -> ChaCha20Rng {
    let mut seed = [0u8; 32];
    rng.fill_bytes(&mut seed);
    let out = ChaCha20Rng::from_seed(seed);
    seed.zeroize();
    out
}

/// The secret polynomial: `d` coefficients of the discrete Gaussian of width `YPIR_LATTICE.secret_width` (the error's
/// width), by the crate's constant-time sampler, from `rng`. **The paper's secret** (Sec. 3 and 4), not the reference
/// code's sparse ternary one (P16).
fn gen_gaussian_secret(params: &Params, rng: &mut ChaCha20Rng) -> PolyMatrixRaw {
    PolyMatrixRaw::noise(
        params,
        1,
        1,
        &DiscreteGaussian::init(YPIR_LATTICE.secret_width),
        rng,
    )
}

/// One Regev sample `[-a; s a + e]` with `a` from `rng_pub` and `e` from `rng` (`get_reg_sample`).
pub fn get_reg_sample(
    params: &Params,
    sk_reg: &PolyMatrixRaw,
    rng: &mut ChaCha20Rng,
    rng_pub: &mut ChaCha20Rng,
) -> PolyMatrixNTT {
    let a = PolyMatrixRaw::random_rng(params, 1, 1, rng_pub);
    let e = PolyMatrixRaw::noise(
        params,
        1,
        1,
        &DiscreteGaussian::init(params.noise_width),
        rng,
    );
    let b_p = &sk_reg.ntt() * &a.ntt();
    let b = &e.ntt() + &b_p;
    let mut p = PolyMatrixNTT::zero(params, 2, 1);
    p.copy_into(&(-&a).ntt(), 0, 0);
    p.copy_into(&b, 1, 0);
    p
}

/// `m` Regev samples side by side, a `2 x m` matrix (`get_fresh_reg_public_key`).
pub fn get_fresh_reg_public_key(
    params: &Params,
    sk_reg: &PolyMatrixRaw,
    m: usize,
    rng: &mut ChaCha20Rng,
    rng_pub: &mut ChaCha20Rng,
) -> PolyMatrixNTT {
    let mut p = PolyMatrixNTT::zero(params, 2, m);

    for i in 0..m {
        p.copy_into(&get_reg_sample(params, sk_reg, rng, rng_pub), 0, i);
    }
    p
}

/// The packing (key-switching) keys `W_i = [-a; s a + e + tau_{t_i}(s) g]`, `t_i = d / 2^i + 1`, `i < num_exp`,
/// each `2 x m_exp` (`raw_generate_expansion_params`). Row 0 is public (`rng_pub`).
pub fn raw_generate_expansion_params(
    params: &Params,
    sk_reg: &PolyMatrixRaw,
    num_exp: usize,
    m_exp: usize,
    rng: &mut ChaCha20Rng,
    rng_pub: &mut ChaCha20Rng,
) -> Vec<PolyMatrixNTT> {
    let g_exp = build_gadget(params, 1, m_exp);
    let g_exp_ntt = g_exp.ntt();
    let mut res = Vec::new();

    for i in 0..num_exp {
        let t = (params.poly_len / (1 << i)) + 1;
        let tau_sk_reg = automorph_alloc(sk_reg, t);
        let prod = &tau_sk_reg.ntt() * &g_exp_ntt;

        let sample = get_fresh_reg_public_key(params, sk_reg, m_exp, rng, rng_pub);
        let w_exp_i = &sample + &prod.pad_top(1);
        res.push(w_exp_i);
    }

    res
}

/// `encrypt_matrix_scaled_reg` for one message column `a` (`1 x 1`, NTT): a Regev sample whose *error* is
/// multiplied by `scale`, plus `a` in row 1. The caller multiplies the message by `scale` too.
pub fn encrypt_scaled(
    params: &Params,
    sk_reg: &PolyMatrixRaw,
    dg: &DiscreteGaussian,
    a: &PolyMatrixNTT,
    rng: &mut ChaCha20Rng,
    rng_pub: &mut ChaCha20Rng,
    scale: u64,
) -> PolyMatrixNTT {
    let mask = PolyMatrixRaw::random_rng(params, 1, 1, rng_pub);
    let mut e = PolyMatrixRaw::noise(params, 1, 1, dg, rng);
    for coeff in &mut e.data {
        *coeff = crate::spiral::arith::multiply_uint_mod(*coeff, scale, params.modulus);
    }
    let b_p = &sk_reg.ntt() * &mask.ntt();
    let b = &e.ntt() + &b_p;
    let mut p = PolyMatrixNTT::zero(params, 2, 1);
    p.copy_into(&(-&mask).ntt(), 0, 0);
    p.copy_into(&b, 1, 0);
    &p + &a.pad_top(1)
}

/// The packing keys of a query in the form the server consumes: row 1 of each key, condensed
/// (`pack_pub_params_row_1s`).
pub fn pack_pub_params_row_1s(params: &Params, keys: &[PolyMatrixNTT]) -> Vec<Condensed> {
    keys.iter()
        .map(|w| condense_matrix(params, &w.submatrix(1, 0, 1, w.cols)))
        .collect()
}

/// The client of one query: a fresh secret `s`. Per P9 and `scheme.rs:146` a new `YpirClient` is made for every
/// query (the query `a`-polynomials are the fixed public matrix, so a reused secret would leak).
pub struct YpirClient {
    params: Params,
    sk_reg: PolyMatrixRaw,
    sk_full_ntt: PolyMatrixNTT,
    dg: DiscreteGaussian,
}

impl Drop for YpirClient {
    fn drop(&mut self) {
        self.sk_reg.data.zeroize();
        self.sk_full_ntt.data.zeroize();
    }
}

/// What a client sends: the `b` polynomials of the selection ciphertexts (`rows` coefficients below `q`) and the
/// condensed rows 1 of the packing keys.
pub struct YpirQuery {
    pub b: Vec<u64>,
    pub pack_pub_params_row_1s: Vec<Condensed>,
}

impl YpirClient {
    /// A client with a fresh secret drawn from `rng`.
    pub fn new<R: CryptoRng + ?Sized>(params: &Params, rng: &mut R) -> Self {
        let mut stream = chacha_from(rng);
        let sk = gen_gaussian_secret(params, &mut stream);
        Self::from_secret(params, sk)
    }

    /// A client with the given secret (`1 x 1`, raw), for tests.
    pub fn from_secret(params: &Params, sk_reg: PolyMatrixRaw) -> Self {
        let mut sk_full = matrix_with_identity(&sk_reg);
        let sk_full_ntt = sk_full.ntt();
        sk_full.data.zeroize();
        Self {
            params: params.clone(),
            sk_reg,
            sk_full_ntt,
            dg: DiscreteGaussian::init(params.noise_width),
        }
    }

    pub fn params(&self) -> &Params {
        &self.params
    }

    /// The secret polynomial `s`.
    pub fn sk_reg(&self) -> &PolyMatrixRaw {
        &self.sk_reg
    }

    /// The `d` coefficients of `s` (each `0`, `1` or `q - 1`). The wrapper keeps them between a query and its recovery.
    pub fn secret_coefficients(&self) -> &[u64] {
        &self.sk_reg.data
    }

    /// A client from the coefficients of its secret (`secret_coefficients`): `d` values below `q`.
    pub fn from_secret_coefficients(params: &Params, coeffs: &[u64]) -> Result<Self> {
        if coeffs.len() != params.poly_len {
            return Err(Error::ShapeMismatch {
                what: "ypir secret",
                expected: params.poly_len as u64,
                got: coeffs.len() as u64,
            });
        }
        if let Some(bad) = coeffs.iter().find(|c| **c >= params.modulus) {
            return Err(Error::ValueOutOfRange {
                what: "ypir secret coefficient",
                value: *bad,
                modulus: params.modulus,
            });
        }
        let mut sk = PolyMatrixRaw::zero(params, 1, 1);
        sk.data.copy_from_slice(coeffs);
        Ok(Self::from_secret(params, sk))
    }

    /// `(s | 1) * ct` for a `2 x 1` NTT ciphertext: the message plus noise (`Client::decrypt_matrix_reg`).
    pub fn decrypt_matrix_reg(&self, ct: &PolyMatrixNTT) -> PolyMatrixNTT {
        &self.sk_full_ntt * ct
    }

    /// The packing keys, 11 of them (one per level `log2 d`), with the public `a`-parts of `STATIC_SEED_2`.
    pub fn generate_packing_keys<R: CryptoRng + ?Sized>(&self, rng: &mut R) -> Vec<PolyMatrixNTT> {
        self.generate_packing_keys_with(STATIC_SEED_2, rng)
    }

    /// The packing keys with the public seed `seed_k` for the `a`-parts.
    pub fn generate_packing_keys_with<R: CryptoRng + ?Sized>(
        &self,
        seed_k: [u8; 32],
        rng: &mut R,
    ) -> Vec<PolyMatrixNTT> {
        raw_generate_expansion_params(
            &self.params,
            &self.sk_reg,
            self.params.poly_len_log2,
            self.params.t_exp_left,
            &mut chacha_from(rng),
            &mut ChaCha20Rng::from_seed(seed_k),
        )
    }

    /// One selection ciphertext per row block: block `i` encrypts `Delta * d^{-1}` at coefficient `index mod d` if
    /// `i = index / d` and 0 otherwise, with noise scaled by `d^{-1}` as well (the CDKS trace multiplies by `d`);
    /// the `a`-polynomials come from the public stream of `get_seed(public_seed_idx)` (`generate_query_impl`).
    pub fn generate_query_impl<R: CryptoRng + ?Sized>(
        &self,
        public_seed_idx: u8,
        index: usize,
        rng: &mut R,
    ) -> Result<Vec<PolyMatrixRaw>> {
        self.generate_query_impl_with(get_seed(public_seed_idx), index, rng)
    }

    /// [`YpirClient::generate_query_impl`] with the public seed `seed_a` itself.
    pub fn generate_query_impl_with<R: CryptoRng + ?Sized>(
        &self,
        seed_a: [u8; 32],
        index: usize,
        rng: &mut R,
    ) -> Result<Vec<PolyMatrixRaw>> {
        let params = &self.params;
        let blocks = params.dim0;
        if index >= blocks * params.poly_len {
            return Err(Error::IndexOutOfRange {
                what: "ypir row",
                index: index as u64,
                bound: (blocks * params.poly_len) as u64,
            });
        }
        let mut rng = chacha_from(rng);
        let mut rng_pub = ChaCha20Rng::from_seed(seed_a);

        let mut out = Vec::with_capacity(blocks);
        let scale_k = params.modulus / params.pt_modulus;
        let factor =
            invert_uint_mod(params.poly_len as u64, params.modulus).ok_or(Error::Invariant {
                what: "ypir: the ring degree is not invertible modulo q",
            })?;

        for i in 0..blocks {
            let mut scalar = PolyMatrixRaw::zero(params, 1, 1);
            if i == index / params.poly_len {
                scalar.data[index % params.poly_len] = scale_k;
            }
            scalar = scalar_multiply_alloc(
                &PolyMatrixRaw::single_value(params, factor).ntt(),
                &scalar.ntt(),
            )
            .raw();

            let ct = encrypt_scaled(
                params,
                &self.sk_reg,
                &self.dg,
                &scalar.ntt(),
                &mut rng,
                &mut rng_pub,
                factor,
            );
            out.push(ct.raw());
        }
        Ok(out)
    }

    /// The `b` polynomials of the selection ciphertexts concatenated, `blocks * d` words (`generate_query`).
    pub fn generate_query<R: CryptoRng + ?Sized>(
        &self,
        public_seed_idx: u8,
        index: usize,
        rng: &mut R,
    ) -> Result<Vec<u64>> {
        self.generate_query_with(get_seed(public_seed_idx), index, rng)
    }

    /// [`YpirClient::generate_query`] with the public seed `seed_a` itself.
    pub fn generate_query_with<R: CryptoRng + ?Sized>(
        &self,
        seed_a: [u8; 32],
        index: usize,
        rng: &mut R,
    ) -> Result<Vec<u64>> {
        let cts = self.generate_query_impl_with(seed_a, index, rng)?;
        Ok(cts
            .iter()
            .flat_map(|ct| rlwe_to_lwe_last_row(&self.params, ct))
            .collect())
    }

    /// The whole upload of one query for row `index`: the `b` vector and the packing keys (the reference's seeds).
    pub fn query<R: CryptoRng + ?Sized>(&self, index: usize, rng: &mut R) -> Result<YpirQuery> {
        self.query_with(&YpirSeeds::reference(), index, rng)
    }

    /// [`YpirClient::query`] with the public seeds `seeds`.
    pub fn query_with<R: CryptoRng + ?Sized>(
        &self,
        seeds: &YpirSeeds,
        index: usize,
        rng: &mut R,
    ) -> Result<YpirQuery> {
        let keys = self.generate_packing_keys_with(seeds.k, rng);
        let b = self.generate_query_with(seeds.a, index, rng)?;
        Ok(YpirQuery {
            b,
            pack_pub_params_row_1s: pack_pub_params_row_1s(&self.params, &keys),
        })
    }

    /// Decrypt a `2 x 1` ciphertext and rescale each coefficient from `q` to `p` (`decrypt_ct_reg_measured`
    /// without the measurement).
    pub fn decrypt_ct_reg(&self, ct: &PolyMatrixNTT) -> PolyMatrixRaw {
        let dec_result = self.decrypt_matrix_reg(ct).raw();
        let mut dec_rescaled = PolyMatrixRaw::zero(&self.params, dec_result.rows, dec_result.cols);
        for z in 0..dec_rescaled.data.len() {
            dec_rescaled.data[z] = rescale(
                dec_result.data[z],
                self.params.modulus,
                self.params.pt_modulus,
            );
        }
        dec_rescaled
    }

    /// Decode the server's response (`instances` modulus-switched ciphertexts) into the `instances * d` digits of
    /// the row: recover, decrypt, rescale (`scheme.rs:212-246`).
    pub fn decode_response(&self, response: &[Vec<u8>]) -> Result<Vec<u64>> {
        if response.len() != self.params.instances {
            return Err(Error::ShapeMismatch {
                what: "ypir response ciphertexts",
                expected: self.params.instances as u64,
                got: response.len() as u64,
            });
        }
        let mut out = Vec::with_capacity(self.params.instances * self.params.poly_len);
        for ct_bytes in response {
            let ct =
                modswitch::recover(&self.params, q_prime_1(), q_prime_2(&self.params), ct_bytes)?;
            out.extend_from_slice(self.decrypt_ct_reg(&ct.ntt()).as_slice());
        }
        Ok(out)
    }
}

#[cfg(test)]
mod test {
    use super::*;
    use crate::spiral::util::test_rng;
    use crate::ypir::params::{SEED_0, YpirShape, params_for_shape};
    use keyword_pir_core::Limits;

    fn params(rows: usize) -> Params {
        params_for_shape(&YpirShape::new(rows, 1, &Limits::DEFAULT).unwrap()).unwrap()
    }

    #[test]
    fn secret_is_a_discrete_gaussian_of_the_errors_width() {
        // the paper's secret (P16): centred, standard deviation 6.4 = 16.042421 / sqrt(2 pi), cut at 4 widths
        let p = params(2048);
        let c = YpirClient::new(&p, &mut test_rng(1));
        let centred: Vec<f64> = c
            .secret_coefficients()
            .iter()
            .map(|x| {
                if *x > p.modulus / 2 {
                    -((p.modulus - *x) as f64)
                } else {
                    *x as f64
                }
            })
            .collect();
        let n = centred.len() as f64;
        let mean = centred.iter().sum::<f64>() / n;
        let var = centred.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / n;
        let std = 16.042_421 / (2.0 * std::f64::consts::PI).sqrt();
        assert!(mean.abs() < 5.0 * std / n.sqrt(), "mean {mean}");
        assert!((var.sqrt() - std).abs() < 0.1 * std, "std {}", var.sqrt());
        assert!(centred.iter().all(|x| x.abs() <= 65.0));
        // more than the 512 nonzero coefficients of the code's sparse ternary secret
        assert!(centred.iter().filter(|x| **x != 0.0).count() > 1500);
        // a different stream gives a different secret
        let c2 = YpirClient::new(&p, &mut test_rng(2));
        assert_ne!(c.sk_reg().data, c2.sk_reg().data);
    }

    #[test]
    fn the_secret_comes_from_the_rng_alone() {
        let p = params(2048);
        let a = YpirClient::new(&p, &mut test_rng(3));
        let b = YpirClient::new(&p, &mut test_rng(3));
        assert_eq!(a.secret_coefficients(), b.secret_coefficients());
        // the coefficients are canonical residues and survive the round trip through the state
        let c = YpirClient::from_secret_coefficients(&p, a.secret_coefficients()).unwrap();
        assert_eq!(c.secret_coefficients(), a.secret_coefficients());
    }

    #[test]
    fn selection_ciphertexts_encrypt_the_scaled_one_hot() {
        // decrypting a block gives Delta d^{-1} onehot + d^{-1} e; times d it is Delta onehot + e, e small
        let p = params(2 * 2048);
        let c = YpirClient::new(&p, &mut test_rng(3));
        let idx = 2048 + 77;
        let cts = c
            .generate_query_impl(SEED_0, idx, &mut test_rng(4))
            .unwrap();
        assert_eq!(cts.len(), 2);
        let delta = i128::from(p.modulus / p.pt_modulus);
        let q = i128::from(p.modulus);
        for (blk, ct) in cts.iter().enumerate() {
            let dec = c.decrypt_matrix_reg(&ct.ntt()).raw();
            for (z, v) in dec.data.iter().enumerate() {
                let msg = if blk * 2048 + z == idx { delta } else { 0 };
                let diff = (i128::from(*v) * 2048 - msg).rem_euclid(q);
                let diff = diff.min(q - diff);
                // noise: 10 sigma of the width-16.04 Gaussian (sigma 6.4) is far below 100
                assert!(diff < 100, "block {blk} coeff {z}: {diff}");
            }
        }
    }

    #[test]
    fn query_rejects_out_of_range_index() {
        let p = params(2048);
        let c = YpirClient::new(&p, &mut test_rng(5));
        assert!(c.generate_query(SEED_0, 2048, &mut test_rng(6)).is_err());
        assert!(
            c.generate_query(SEED_0, usize::MAX, &mut test_rng(6))
                .is_err()
        );
        assert!(c.generate_query(SEED_0, 2047, &mut test_rng(6)).is_ok());
    }

    #[test]
    fn query_a_parts_are_public_and_secret_independent() {
        let p = params(2048);
        let c1 = YpirClient::new(&p, &mut test_rng(7));
        let c2 = YpirClient::new(&p, &mut test_rng(8));
        let q1 = c1.generate_query_impl(SEED_0, 5, &mut test_rng(9)).unwrap();
        let q2 = c2
            .generate_query_impl(SEED_0, 900, &mut test_rng(10))
            .unwrap();
        assert_eq!(q1[0].get_poly(0, 0), q2[0].get_poly(0, 0));
        assert_ne!(q1[0].get_poly(1, 0), q2[0].get_poly(1, 0));
    }

    #[test]
    fn decode_rejects_wrong_ciphertext_count() {
        let p = params(2048);
        let c = YpirClient::new(&p, &mut test_rng(11));
        assert!(c.decode_response(&[]).is_err());
        assert!(
            c.decode_response(&[vec![0u8; 12288], vec![0u8; 12288]])
                .is_err()
        );
        assert!(c.decode_response(&[vec![0u8; 5]]).is_err());
    }
}

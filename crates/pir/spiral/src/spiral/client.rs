// PORTED-FROM: interleaved-bff-pir crates/ibff-spiral/src/spiral/client.rs @ 7e440a716e416635608548d506045081bfbf953b (MIT, Copyright (c) 2023, Blyss Inc.)
// Changed: rand 0.10 / keyword-pir: `generate_keys`, `generate_secret_keys` and `generate_query` take
// `R: CryptoRng + ?Sized` (client secrets come only from the caller's rng; `Rng`/`SeedableRng` are
// `keyword_pir_core::rand_core`); `rng.random::<u64>()` is `next_u64()`; the seeds are drawn by `random_seed`,
// one `next_u32` per byte, which is the stream of rand 0.9's `random::<[u8; 32]>()`; the ternary secret is
// shuffled by `crate::spiral::shuffle::shuffle` (the rand shuffle, same stream) instead of `SliceRandom`.
// Phase 2: `Client` wipes its secret matrices on drop (`zeroize`; `Client::wipe`) and reports the bytes it holds
// (`Client::resident_bytes`).
// Errors are `keyword_pir_core::Error` instead of `SpiralError`: `LengthMismatch` -> `ShapeMismatch`,
// `InvalidParams` -> `InvalidParams` (`Error::invalid`), `IndexOutOfRange` -> `IndexOutOfRange`. The
// `ibff_spiral` paths of the kept header below are `keyword_pir_spiral` here.
// PORTED-FROM: blyssprivacy/sdk lib/spiral-rs/src/client.rs @ fdb7206 (MIT, Copyright (c) 2023, Blyss Inc.)
// Changed:
//  - `crate::` paths become `crate::spiral::` (the vendored modules live under
//    `ibff_spiral::spiral`); rustfmt line wrapping only.
//  - No global state: the `static mut CLIENT_TEST`, the JSON `DEFAULT_PARAMS` and the
//    service-specific `generate_full_query` (UUID framing) are removed; test printing is dropped;
//    the JSON test parameters use `params_from_spec`.
//  - Randomness is the caller's: `generate_keys` and `generate_secret_keys` take an `rng`,
//    `generate_query` takes an `rng`; the ChaCha20 noise/public streams are seeded from it
//    (`chacha_from`) instead of `from_entropy`. `generate_keys_impl` draws the public-parameter
//    seed and the key noise from the same seeded stream as the secret keys (upstream used a second
//    fresh entropy stream), so `generate_keys_from_seed` is now fully deterministic. rand 0.9
//    names; tests use fixed seeds.
//  - No lifetime parameters (see `poly.rs`): `Client`, `PublicParameters` and `Query` own their
//    `Params` handle.
//  - Free first dimension: the query packs the one-hot first-dimension vector into the
//    `dim0` real even slots (loops over `0..dim0` instead of `2^nu_1`); `generate_query` returns
//    `Result` (item index out of range, packed query that does not fit the ring).
//  - `PublicParameters` and `Query` lose their `Option` fields and the direct-upload
//    representation (`v_buf`, `v_ct`, `interleave_rng_data`, `extract_excl_rng_data`) together
//    with the `expand_queries` / `version` branches (see `server.rs`); `serialize`/`deserialize`
//    keep the seed-compressed encoding (`setup_bytes` / `query_bytes` long) and `deserialize`
//    returns `Result` for a wrong length. `decode_response` returns `Result` (checks the response
//    length) and a new `decode_response_raw` returns the `Z_p` coefficients instead of bit-packed
//    bytes.
//  - New `Client::params()` accessor (the backend checks that a key matches the parameter set).
//  - Decode tables cached: the parameters over the single modulus `q2` (NTT tables) and the
//    secret key recentered to `q2` and NTT'd are built once per key (`decode_cache`, in `init` and
//    when the secret keys are generated) instead of in every `decode_response`, as upstream's own
//    comment suggests.

use crate::spiral::{
    arith::*, discrete_gaussian::*, gadget::*, number_theory::*, params::*, poly::*,
    shuffle::shuffle, util::*,
};
use keyword_pir_core::num::u64_of;
use keyword_pir_core::rand_core::{CryptoRng, Rng, SeedableRng};
use keyword_pir_core::{Error, Result};
use rand_chacha::ChaCha20Rng;
use std::{iter::once, mem::size_of};
use subtle::ConditionallySelectable;
use subtle::ConstantTimeEq;
use zeroize::Zeroize;

pub type Seed = <ChaCha20Rng as SeedableRng>::Seed;
pub const SEED_LENGTH: usize = 32;
pub const HAMMING_WEIGHT: usize = 256;

fn new_vec_raw(params: &Params, num: usize, rows: usize, cols: usize) -> Vec<PolyMatrixRaw> {
    let mut v = Vec::with_capacity(num);
    for _ in 0..num {
        v.push(PolyMatrixRaw::zero(params, rows, cols));
    }
    v
}

/// A uniform 32-byte seed from `rng`: one `next_u32` per byte, the stream of rand 0.9's
/// `rng.random::<[u8; 32]>()`, which upstream used here.
fn random_seed(rng: &mut ChaCha20Rng) -> Seed {
    let mut seed = Seed::default();
    for b in seed.iter_mut() {
        *b = rng.next_u32() as u8;
    }
    seed
}

/// A ChaCha20 stream seeded with 32 bytes from `rng` (works for `?Sized` rngs).
fn chacha_from<R: CryptoRng + ?Sized>(rng: &mut R) -> ChaCha20Rng {
    let mut seed = Seed::default();
    rng.fill_bytes(&mut seed);
    ChaCha20Rng::from_seed(seed)
}

fn get_inv_from_rng(params: &Params, rng: &mut ChaCha20Rng) -> u64 {
    params.modulus - (rng.next_u64() % params.modulus)
}

fn mat_sz_bytes_excl_first_row(a: &PolyMatrixRaw) -> usize {
    (a.rows - 1) * a.cols * a.params.poly_len * size_of::<u64>()
}

fn serialize_polymatrix_for_rng(vec: &mut Vec<u8>, a: &PolyMatrixRaw) {
    let offs = a.cols * a.params.poly_len; // skip the first row
    for i in 0..(a.rows - 1) * a.cols * a.params.poly_len {
        vec.extend_from_slice(&u64::to_ne_bytes(a.data[offs + i]));
    }
}

fn serialize_vec_polymatrix_for_rng(vec: &mut Vec<u8>, a: &Vec<PolyMatrixRaw>) {
    for i in 0..a.len() {
        serialize_polymatrix_for_rng(vec, &a[i]);
    }
}

fn deserialize_polymatrix_rng(a: &mut PolyMatrixRaw, data: &[u8], rng: &mut ChaCha20Rng) -> usize {
    let (first_row, rest) = a
        .data
        .as_mut_slice()
        .split_at_mut(a.cols * a.params.poly_len);
    for i in 0..first_row.len() {
        first_row[i] = get_inv_from_rng(&a.params, rng);
    }
    for (i, chunk) in data.chunks(size_of::<u64>()).enumerate() {
        rest[i] = u64::from_ne_bytes(chunk.try_into().unwrap());
    }
    mat_sz_bytes_excl_first_row(a)
}

fn deserialize_vec_polymatrix_rng(
    a: &mut Vec<PolyMatrixRaw>,
    data: &[u8],
    rng: &mut ChaCha20Rng,
) -> usize {
    if a.is_empty() {
        return 0;
    }
    let mut chunks = data.chunks(mat_sz_bytes_excl_first_row(&a[0]));
    let mut bytes_read = 0;
    for i in 0..a.len() {
        // The callers check the total length first, so every chunk is present.
        bytes_read += deserialize_polymatrix_rng(&mut a[i], chunks.next().unwrap_or(&[]), rng);
    }
    bytes_read
}

fn gen_ternary_mat(mat: &mut PolyMatrixRaw, hamming: usize, rng: &mut ChaCha20Rng) {
    let modulus = mat.params.modulus;
    for r in 0..mat.rows {
        for c in 0..mat.cols {
            let pol = mat.get_poly_mut(r, c);
            for i in 0..hamming {
                pol[i] = 1;
            }
            for i in hamming..2 * hamming {
                pol[i] = modulus - 1;
            }
            shuffle(pol, rng);
        }
    }
}

pub struct PublicParameters {
    pub v_packing: Vec<PolyMatrixNTT>, // Ws
    pub v_expansion_left: Vec<PolyMatrixNTT>,
    pub v_expansion_right: Vec<PolyMatrixNTT>,
    pub v_conversion: Vec<PolyMatrixNTT>, // V (one matrix)
    pub seed: Seed,
}

impl PublicParameters {
    fn from_ntt_alloc_vec(v: &Vec<PolyMatrixNTT>) -> Vec<PolyMatrixRaw> {
        v.iter().map(from_ntt_alloc).collect()
    }

    fn to_ntt_alloc_vec(v: &Vec<PolyMatrixRaw>) -> Vec<PolyMatrixNTT> {
        v.iter().map(to_ntt_alloc).collect()
    }

    /// The four key families as raw matrices, in serialization order.
    pub fn to_raw(&self) -> Vec<Vec<PolyMatrixRaw>> {
        vec![
            Self::from_ntt_alloc_vec(&self.v_packing),
            Self::from_ntt_alloc_vec(&self.v_expansion_left),
            Self::from_ntt_alloc_vec(&self.v_expansion_right),
            Self::from_ntt_alloc_vec(&self.v_conversion),
        ]
    }

    /// The seed-compressed encoding of the public parameters;
    /// `Params::setup_bytes` long.
    pub fn serialize(&self) -> Vec<u8> {
        let mut data = Vec::new();
        data.extend(self.seed);
        for v in self.to_raw().iter() {
            serialize_vec_polymatrix_for_rng(&mut data, v);
        }
        data
    }

    /// Inverse of [`PublicParameters::serialize`].
    ///
    /// # Errors
    ///
    /// [`Error::ShapeMismatch`] unless `data` is exactly
    /// `params.setup_bytes()` long.
    pub fn deserialize(params: &Params, data: &[u8]) -> Result<Self> {
        if data.len() != params.setup_bytes() {
            return Err(Error::ShapeMismatch {
                what: "serialized public parameters",
                expected: u64_of(params.setup_bytes()),
                got: u64_of(data.len()),
            });
        }

        let mut idx = 0;

        let seed: Seed = data[0..SEED_LENGTH]
            .try_into()
            .map_err(|_| Error::invalid("seed length"))?;
        let mut rng = ChaCha20Rng::from_seed(seed);
        idx += SEED_LENGTH;

        let mut v_packing = new_vec_raw(params, params.n, params.n + 1, params.t_conv);
        idx += deserialize_vec_polymatrix_rng(&mut v_packing, &data[idx..], &mut rng);

        let mut v_expansion_left = new_vec_raw(params, params.g(), 2, params.t_exp_left);
        idx += deserialize_vec_polymatrix_rng(&mut v_expansion_left, &data[idx..], &mut rng);

        let mut v_expansion_right =
            new_vec_raw(params, params.stop_round() + 1, 2, params.t_exp_right);
        idx += deserialize_vec_polymatrix_rng(&mut v_expansion_right, &data[idx..], &mut rng);

        let mut v_conversion = new_vec_raw(params, 1, 2, 2 * params.t_conv);
        _ = deserialize_vec_polymatrix_rng(&mut v_conversion, &data[idx..], &mut rng);

        Ok(Self {
            v_packing: Self::to_ntt_alloc_vec(&v_packing),
            v_expansion_left: Self::to_ntt_alloc_vec(&v_expansion_left),
            v_expansion_right: Self::to_ntt_alloc_vec(&v_expansion_right),
            v_conversion: Self::to_ntt_alloc_vec(&v_conversion),
            seed,
        })
    }
}

pub struct Query {
    /// The packed query ciphertext (2 x 1 polynomials mod q).
    pub ct: PolyMatrixRaw,
    /// Seed of the public (mask) part of `ct`.
    pub seed: Seed,
}

impl Query {
    /// The seed-compressed encoding of the query; `Params::query_bytes`
    /// long.
    pub fn serialize(&self) -> Vec<u8> {
        let mut data = Vec::new();
        data.extend(self.seed);
        serialize_polymatrix_for_rng(&mut data, &self.ct);
        data
    }

    /// Inverse of [`Query::serialize`].
    ///
    /// # Errors
    ///
    /// [`Error::ShapeMismatch`] unless `data` is exactly
    /// `params.query_bytes()` long.
    pub fn deserialize(params: &Params, data: &[u8]) -> Result<Self> {
        if data.len() != params.query_bytes() {
            return Err(Error::ShapeMismatch {
                what: "serialized query",
                expected: u64_of(params.query_bytes()),
                got: u64_of(data.len()),
            });
        }

        let seed: Seed = data[0..SEED_LENGTH]
            .try_into()
            .map_err(|_| Error::invalid("seed length"))?;
        let mut rng = ChaCha20Rng::from_seed(seed);
        let mut ct = PolyMatrixRaw::zero(params, 2, 1);
        deserialize_polymatrix_rng(&mut ct, &data[SEED_LENGTH..], &mut rng);
        Ok(Self { ct, seed })
    }
}

pub fn matrix_with_identity(p: &PolyMatrixRaw) -> PolyMatrixRaw {
    assert_eq!(p.cols, 1);
    let mut r = PolyMatrixRaw::zero(&p.params, p.rows, p.rows + 1);
    r.copy_into(p, 0, 0);
    r.copy_into(&PolyMatrixRaw::identity(&p.params, p.rows, p.rows), 0, 1);
    r
}

fn params_with_moduli(params: &Params, moduli: &Vec<u64>) -> Params {
    Params::init(
        params.poly_len,
        moduli,
        params.noise_width,
        params.n,
        params.pt_modulus,
        params.q2_bits,
        params.t_conv,
        params.t_exp_left,
        params.t_exp_right,
        params.t_gsw,
        params.db_dim_1,
        params.db_dim_2,
        params.instances,
        params.db_item_size,
    )
}

pub struct Client {
    params: Params,
    sk_gsw: PolyMatrixRaw,
    sk_reg: PolyMatrixRaw,
    sk_gsw_full: PolyMatrixRaw,
    sk_reg_full: PolyMatrixRaw,
    dg: DiscreteGaussian,
    /// Decode tables, built once per key (see `decode_cache`): the parameters
    /// over the single modulus `q2` (NTT tables included) and the secret key
    /// recentered to `q2` and NTT'd.
    decode_params: Params,
    sk_gsw_q2_ntt: PolyMatrixNTT,
}

/// The one-time decode tables of a key: parameters over `q2` and `sk_gsw`
/// recentered modulo `q2`, in NTT form. Upstream rebuilt these in every
/// `decode_response` ("this only needs to be done during keygen").
fn decode_cache(params: &Params, sk_gsw: &PolyMatrixRaw) -> (Params, PolyMatrixNTT) {
    let q2 = Q2_VALUES[params.q2_bits as usize];
    let q2_params = params_with_moduli(params, &vec![q2]);
    let mut sk_gsw_q2 = PolyMatrixRaw::zero(&q2_params, params.n, 1);
    for i in 0..params.poly_len * params.n {
        sk_gsw_q2.data[i] = recenter(sk_gsw.data[i], params.modulus, q2);
    }
    let mut sk_gsw_q2_ntt = PolyMatrixNTT::zero(&q2_params, params.n, 1);
    to_ntt(&mut sk_gsw_q2_ntt, &sk_gsw_q2);
    (q2_params, sk_gsw_q2_ntt)
}

impl Drop for Client {
    fn drop(&mut self) {
        self.wipe();
    }
}

impl Client {
    /// Overwrite every matrix that holds or derives from the secret keys with zeros (called on drop).
    pub(crate) fn wipe(&mut self) {
        self.sk_gsw.data.zeroize();
        self.sk_reg.data.zeroize();
        self.sk_gsw_full.data.zeroize();
        self.sk_reg_full.data.zeroize();
        self.sk_gsw_q2_ntt.data.zeroize();
    }

    /// Bytes of the secret-key matrices this client holds (the `u64` words of the five matrices).
    pub fn resident_bytes(&self) -> u64 {
        let words = self.sk_gsw.data.len()
            + self.sk_reg.data.len()
            + self.sk_gsw_full.data.len()
            + self.sk_reg_full.data.len()
            + self.sk_gsw_q2_ntt.data.len();
        u64_of(words) * 8
    }

    pub fn init(params: &Params) -> Self {
        let sk_gsw_dims = params.get_sk_gsw();
        let sk_reg_dims = params.get_sk_reg();
        let sk_gsw = PolyMatrixRaw::zero(params, sk_gsw_dims.0, sk_gsw_dims.1);
        let sk_reg = PolyMatrixRaw::zero(params, sk_reg_dims.0, sk_reg_dims.1);
        let sk_gsw_full = matrix_with_identity(&sk_gsw);
        let sk_reg_full = matrix_with_identity(&sk_reg);

        let dg = DiscreteGaussian::init(params.noise_width);
        let (decode_params, sk_gsw_q2_ntt) = decode_cache(params, &sk_gsw);

        Self {
            params: params.clone(),
            sk_gsw,
            sk_reg,
            sk_gsw_full,
            sk_reg_full,
            dg,
            decode_params,
            sk_gsw_q2_ntt,
        }
    }

    /// The parameter set this key was created for.
    pub fn params(&self) -> &Params {
        &self.params
    }

    #[allow(dead_code)]
    pub(crate) fn get_sk_reg(&self) -> &PolyMatrixRaw {
        &self.sk_reg
    }

    #[allow(dead_code)]
    pub(crate) fn get_sk_gsw(&self) -> &PolyMatrixRaw {
        &self.sk_gsw
    }

    fn get_fresh_gsw_public_key(
        &self,
        m: usize,
        rng: &mut ChaCha20Rng,
        rng_pub: &mut ChaCha20Rng,
    ) -> PolyMatrixRaw {
        let params = &self.params.clone();
        let n = params.n;

        let a = PolyMatrixRaw::random_rng(params, 1, m, rng_pub);
        let e = PolyMatrixRaw::noise(params, n, m, &self.dg, rng);
        let a_inv = -&a;
        let b_p = &self.sk_gsw.ntt() * &a.ntt();
        let b = &e.ntt() + &b_p;
        let p = stack(&a_inv, &b.raw());
        p
    }

    fn get_regev_sample(&self, rng: &mut ChaCha20Rng, rng_pub: &mut ChaCha20Rng) -> PolyMatrixNTT {
        let params = &self.params.clone();
        let a = PolyMatrixRaw::random_rng(params, 1, 1, rng_pub);
        let e = PolyMatrixRaw::noise(params, 1, 1, &self.dg, rng);
        let b_p = &self.sk_reg.ntt() * &a.ntt();
        let b = &e.ntt() + &b_p;
        let mut p = PolyMatrixNTT::zero(params, 2, 1);
        p.copy_into(&(-&a).ntt(), 0, 0);
        p.copy_into(&b, 1, 0);
        p
    }

    fn get_fresh_reg_public_key(
        &self,
        m: usize,
        rng: &mut ChaCha20Rng,
        rng_pub: &mut ChaCha20Rng,
    ) -> PolyMatrixNTT {
        let params = &self.params.clone();

        let mut p = PolyMatrixNTT::zero(params, 2, m);

        for i in 0..m {
            p.copy_into(&self.get_regev_sample(rng, rng_pub), 0, i);
        }
        p
    }

    fn encrypt_matrix_gsw(
        &self,
        ag: &PolyMatrixNTT,
        rng: &mut ChaCha20Rng,
        rng_pub: &mut ChaCha20Rng,
    ) -> PolyMatrixNTT {
        let mx = ag.cols;
        let p = self.get_fresh_gsw_public_key(mx, rng, rng_pub);
        let res = &(p.ntt()) + &(ag.pad_top(1));
        res
    }

    pub fn encrypt_matrix_reg(
        &self,
        a: &PolyMatrixNTT,
        rng: &mut ChaCha20Rng,
        rng_pub: &mut ChaCha20Rng,
    ) -> PolyMatrixNTT {
        let m = a.cols;
        let p = self.get_fresh_reg_public_key(m, rng, rng_pub);
        &p + &a.pad_top(1)
    }

    pub fn decrypt_matrix_reg(&self, a: &PolyMatrixNTT) -> PolyMatrixNTT {
        &self.sk_reg_full.ntt() * a
    }

    pub fn decrypt_matrix_gsw(&self, a: &PolyMatrixNTT) -> PolyMatrixNTT {
        &self.sk_gsw_full.ntt() * a
    }

    fn generate_expansion_params(
        &self,
        num_exp: usize,
        m_exp: usize,
        rng: &mut ChaCha20Rng,
        rng_pub: &mut ChaCha20Rng,
    ) -> Vec<PolyMatrixNTT> {
        let params = &self.params.clone();
        let g_exp = build_gadget(params, 1, m_exp);
        let g_exp_ntt = g_exp.ntt();
        let mut res = Vec::new();

        for i in 0..num_exp {
            let t = (params.poly_len / (1 << i)) + 1;
            let tau_sk_reg = automorph_alloc(&self.sk_reg, t);
            let prod = &tau_sk_reg.ntt() * &g_exp_ntt;
            let w_exp_i = self.encrypt_matrix_reg(&prod, rng, rng_pub);
            res.push(w_exp_i);
        }
        res
    }

    pub fn generate_keys_from_seed(&mut self, seed: Seed) -> PublicParameters {
        self.generate_keys_impl(&mut ChaCha20Rng::from_seed(seed))
    }

    /// Generate the secret keys and the public parameters with randomness
    /// drawn from `rng` (a CSPRNG): the ChaCha20 stream that drives key and
    /// noise sampling is seeded with 32 bytes from `rng`.
    pub fn generate_keys<R: CryptoRng + ?Sized>(&mut self, rng: &mut R) -> PublicParameters {
        self.generate_keys_impl(&mut chacha_from(rng))
    }

    pub fn generate_secret_keys_from_seed(&mut self, seed: Seed) {
        self.generate_secret_keys_impl(&mut ChaCha20Rng::from_seed(seed))
    }

    /// Generate the secret keys only, with randomness drawn from `rng`.
    pub fn generate_secret_keys<R: CryptoRng + ?Sized>(&mut self, rng: &mut R) {
        self.generate_secret_keys_impl(&mut chacha_from(rng))
    }

    pub fn generate_keys_optional(
        &mut self,
        seed: Seed,
        generate_pub_params: bool,
    ) -> Option<Vec<u8>> {
        if generate_pub_params {
            Some(self.generate_keys_from_seed(seed).serialize())
        } else {
            self.generate_secret_keys_from_seed(seed);
            None
        }
    }

    fn generate_secret_keys_impl(&mut self, rng: &mut ChaCha20Rng) {
        gen_ternary_mat(&mut self.sk_gsw, HAMMING_WEIGHT, rng);
        gen_ternary_mat(&mut self.sk_reg, HAMMING_WEIGHT, rng);
        self.sk_gsw_full = matrix_with_identity(&self.sk_gsw);
        self.sk_reg_full = matrix_with_identity(&self.sk_reg);
        // The decode tables depend on the secret key: refresh them here only.
        (self.decode_params, self.sk_gsw_q2_ntt) = decode_cache(&self.params, &self.sk_gsw);
    }

    fn generate_keys_impl(&mut self, rng: &mut ChaCha20Rng) -> PublicParameters {
        let params = &self.params.clone();

        self.generate_secret_keys_impl(rng);
        let sk_reg_ntt = to_ntt_alloc(&self.sk_reg);

        let pp_seed = random_seed(rng);
        let mut rng_pub = ChaCha20Rng::from_seed(pp_seed);
        let mut pp = PublicParameters {
            v_packing: Vec::new(),
            v_expansion_left: Vec::new(),
            v_expansion_right: Vec::new(),
            v_conversion: Vec::new(),
            seed: pp_seed,
        };

        // Params for packing
        let gadget_conv = build_gadget(params, 1, params.t_conv);
        let gadget_conv_ntt = to_ntt_alloc(&gadget_conv);
        for i in 0..params.n {
            let scaled = scalar_multiply_alloc(&sk_reg_ntt, &gadget_conv_ntt);
            let mut ag = PolyMatrixNTT::zero(params, params.n, params.t_conv);
            ag.copy_into(&scaled, i, 0);
            let w = self.encrypt_matrix_gsw(&ag, rng, &mut rng_pub);
            pp.v_packing.push(w);
        }

        // Params for expansion
        pp.v_expansion_left =
            self.generate_expansion_params(params.g(), params.t_exp_left, rng, &mut rng_pub);
        pp.v_expansion_right = self.generate_expansion_params(
            params.stop_round() + 1,
            params.t_exp_right,
            rng,
            &mut rng_pub,
        );

        // Params for converison
        let g_conv = build_gadget(params, 2, 2 * params.t_conv);
        let sk_reg_ntt = self.sk_reg.ntt();
        let sk_reg_squared_ntt = &sk_reg_ntt * &sk_reg_ntt;
        pp.v_conversion = Vec::from_iter(once(PolyMatrixNTT::zero(params, 2, 2 * params.t_conv)));
        for i in 0..2 * params.t_conv {
            let sigma;
            if i % 2 == 0 {
                let val = g_conv.get_poly(0, i)[0];
                sigma = &sk_reg_squared_ntt * &single_poly(params, val).ntt();
            } else {
                let val = g_conv.get_poly(1, i)[0];
                sigma = &sk_reg_ntt * &single_poly(params, val).ntt();
            }
            let ct = self.encrypt_matrix_reg(&sigma, rng, &mut rng_pub);
            pp.v_conversion[0].copy_into(&ct, 0, i);
        }

        pp
    }

    /// The query for item `idx_target` (`< params.num_items()`), with fresh
    /// randomness from `rng`.
    ///
    /// The item index splits as `idx_dim0 = idx / 2^nu_2` (first-dimension
    /// row, `< dim0`) and `idx_further = idx % 2^nu_2` (fold bits). The query
    /// packs the one-hot first-dimension vector into the even coefficients
    /// `0, 2, ..., 2 (dim0 - 1)` and the fold bits (gadget-scaled) into the
    /// odd ones, as upstream; with a free first dimension only `dim0` of the
    /// `2^nu_1` even slots are populated.
    ///
    /// # Errors
    ///
    /// [`Error::IndexOutOfRange`] if `idx_target >= num_items()`;
    /// [`Error::InvalidParams`] if the parameters do not fit the packed
    /// query into the ring (`2^g > poly_len`).
    pub fn generate_query<R: CryptoRng + ?Sized>(
        &self,
        idx_target: usize,
        rng: &mut R,
    ) -> Result<Query> {
        let params = &self.params.clone();
        if idx_target >= params.num_items() {
            return Err(Error::IndexOutOfRange {
                what: "item",
                index: idx_target as u64,
                bound: params.num_items() as u64,
            });
        }
        if params.g() > params.poly_len_log2 {
            return Err(Error::invalid(
                "the packed query does not fit in one ring element",
            ));
        }
        let further_dims = params.db_dim_2;
        let idx_dim0 = idx_target / (1 << further_dims);
        let idx_further = idx_target % (1 << further_dims);
        let scale_k = params.modulus / params.pt_modulus;
        let bits_per = get_bits_per(params, params.t_gsw);

        let mut rng = chacha_from(rng);

        let query_seed = random_seed(&mut rng);
        let mut rng_pub = ChaCha20Rng::from_seed(query_seed);

        // pack query into single ciphertext
        let mut sigma = PolyMatrixRaw::zero(params, 1, 1);
        let inv_2_g_first = invert_uint_mod(1 << params.g(), params.modulus).unwrap();
        let inv_2_g_rest = invert_uint_mod(1 << (params.stop_round() + 1), params.modulus).unwrap();

        if params.db_dim_2 == 0 {
            for i in 0..params.dim0 {
                sigma.data[i].conditional_assign(&scale_k, (i as u64).ct_eq(&(idx_dim0 as u64)))
            }

            for i in 0..params.poly_len {
                sigma.data[i] = multiply_uint_mod(sigma.data[i], inv_2_g_first, params.modulus);
            }
        } else {
            for i in 0..params.dim0 {
                sigma.data[2 * i].conditional_assign(&scale_k, (i as u64).ct_eq(&(idx_dim0 as u64)))
            }

            for i in 0..further_dims as u64 {
                let mask = 1 << i;
                let bit = ((idx_further as u64) & mask).ct_eq(&mask);
                for j in 0..params.t_gsw {
                    let val = u64::conditional_select(&0, &(1u64 << (bits_per * j)), bit);
                    let idx = (i as usize) * params.t_gsw + (j as usize);
                    sigma.data[2 * idx + 1] = val;
                }
            }

            for i in 0..params.poly_len / 2 {
                sigma.data[2 * i] =
                    multiply_uint_mod(sigma.data[2 * i], inv_2_g_first, params.modulus);
                sigma.data[2 * i + 1] =
                    multiply_uint_mod(sigma.data[2 * i + 1], inv_2_g_rest, params.modulus);
            }
        }

        let ct =
            from_ntt_alloc(&self.encrypt_matrix_reg(&to_ntt_alloc(&sigma), &mut rng, &mut rng_pub));
        Ok(Query {
            ct,
            seed: query_seed,
        })
    }

    /// Decode a response into the item's coefficients: the
    /// `(instances * n) x n` matrix of polynomials over `Z_p` (polynomial
    /// `(r, c)` of instance `i` is trial `r * n + c`, coefficient `z`
    /// is `data[(((i * n + r) * n) + c) * poly_len + z]`).
    ///
    /// # Errors
    ///
    /// [`Error::ShapeMismatch`] unless `data` is exactly
    /// `params.response_bytes()` long.
    pub fn decode_response_raw(&self, data: &[u8]) -> Result<PolyMatrixRaw> {
        /*
            0. NTT over q2 the secret key

            1. read first row in q2_bit chunks
            2. read rest in q1_bit chunks
            3. NTT over q2 the first row
            4. Multiply the results of (0) and (3)
            5. Divide and round correctly
        */
        let params = &self.params.clone();
        if data.len() != params.response_bytes() {
            return Err(Error::ShapeMismatch {
                what: "response",
                expected: u64_of(params.response_bytes()),
                got: u64_of(data.len()),
            });
        }
        let p = params.pt_modulus;
        let q1 = 4 * params.pt_modulus;
        let q1_bits = log2_ceil(q1) as usize;
        let q2 = Q2_VALUES[params.q2_bits as usize];
        let q2_bits = params.q2_bits as usize;

        // Built once per key (`decode_cache`), not per call.
        let q2_params = &self.decode_params;
        let sk_gsw_q2_ntt = &self.sk_gsw_q2_ntt;

        let mut result = PolyMatrixRaw::zero(&params, params.instances * params.n, params.n);

        let mut bit_offs = 0;
        for instance in 0..params.instances {
            // this must be done during decoding
            let mut first_row = PolyMatrixRaw::zero(&q2_params, 1, params.n);
            let mut rest_rows = PolyMatrixRaw::zero(&params, params.n, params.n);
            for i in 0..params.n * params.poly_len {
                first_row.data[i] = read_arbitrary_bits(data, bit_offs, q2_bits);
                bit_offs += q2_bits;
            }
            for i in 0..params.n * params.n * params.poly_len {
                rest_rows.data[i] = read_arbitrary_bits(data, bit_offs, q1_bits);
                bit_offs += q1_bits;
            }

            let mut first_row_q2 = PolyMatrixNTT::zero(&q2_params, 1, params.n);
            to_ntt(&mut first_row_q2, &first_row);

            let sk_prod = (sk_gsw_q2_ntt * &first_row_q2).raw();

            let q1_i64 = q1 as i64;
            let q2_i64 = q2 as i64;
            let p_i128 = p as i128;
            for i in 0..params.n * params.n * params.poly_len {
                let mut val_first = sk_prod.data[i] as i64;
                if val_first >= q2_i64 / 2 {
                    val_first -= q2_i64;
                }
                let mut val_rest = rest_rows.data[i] as i64;
                if val_rest >= q1_i64 / 2 {
                    val_rest -= q1_i64;
                }

                let denom = (q2 * (q1 / p)) as i64;

                let mut r = val_first * q1_i64;
                r += val_rest * q2_i64;

                // divide r by q2, rounding
                let sign: i64 = if r >= 0 { 1 } else { -1 };
                let mut res = ((r + sign * (denom / 2)) as i128) / (denom as i128);
                res = (res + (denom as i128 / p_i128) * (p_i128) + 2 * (p_i128)) % (p_i128);
                let idx = instance * params.n * params.n * params.poly_len + i;
                result.data[idx] = res as u64;
            }
        }

        Ok(result)
    }

    /// [`Client::decode_response_raw`], bit-packed as upstream's
    /// `decode_response`: `ceil(log2 p)` bits per coefficient,
    /// `modp_words_per_chunk` coefficients per polynomial.
    ///
    /// # Errors
    ///
    /// As [`Client::decode_response_raw`].
    pub fn decode_response(&self, data: &[u8]) -> Result<Vec<u8>> {
        let result = self.decode_response_raw(data)?;
        let p_bits = log2_ceil(self.params.pt_modulus);
        Ok(result.to_vec(p_bits as usize, self.params.modp_words_per_chunk()))
    }
}

#[cfg(test)]
mod test {
    use super::*;

    fn get_params() -> Params {
        get_short_keygen_params()
    }

    #[test]
    fn init_is_correct() {
        let params = get_params();
        let client = Client::init(&params);

        assert_eq!(client.params, params);
    }

    #[test]
    fn keygen_is_correct() {
        let params = get_params();
        let mut client = Client::init(&params);

        _ = client.generate_keys(&mut test_rng(21));

        let threshold = (10.0 * params.noise_width) as u64;

        for i in 0..client.sk_gsw.data.len() {
            let val = client.sk_gsw.data[i];
            assert!((val < threshold) || ((params.modulus - val) < threshold));
        }
    }

    /// The decode tables are built once per key and follow the key: after
    /// `generate_keys` they equal a fresh computation from the secret.
    #[test]
    fn decode_tables_are_cached_per_key_and_refreshed_with_it() {
        let params = get_params();
        let mut client = Client::init(&params);
        let before = client.sk_gsw_q2_ntt.data.clone();
        assert!(before.iter().all(|&x| x == 0), "zero key, zero table");
        _ = client.generate_keys(&mut test_rng(24));
        let (fresh_params, fresh_ntt) = decode_cache(&params, &client.sk_gsw);
        assert_eq!(client.decode_params, fresh_params);
        assert_eq!(client.sk_gsw_q2_ntt.data, fresh_ntt.data);
        assert_ne!(client.sk_gsw_q2_ntt.data, before);
        // A second key replaces the tables.
        let first = client.sk_gsw_q2_ntt.data.clone();
        client.generate_secret_keys(&mut test_rng(25));
        assert_ne!(client.sk_gsw_q2_ntt.data, first);
    }

    fn get_vec(v: &Vec<PolyMatrixNTT>) -> Vec<u64> {
        v.iter().map(|d| d.as_slice().to_vec()).flatten().collect()
    }

    fn public_parameters_serialization_is_correct_for_params(params: Params) {
        let mut client = Client::init(&params);
        let pub_params = client.generate_keys(&mut test_rng(21));

        let serialized1 = pub_params.serialize();
        assert_eq!(serialized1.len(), params.setup_bytes());
        let deserialized1 = PublicParameters::deserialize(&params, &serialized1).unwrap();

        assert_eq!(pub_params.seed, deserialized1.seed);
        assert_eq!(
            get_vec(&pub_params.v_packing),
            get_vec(&deserialized1.v_packing)
        );
        assert_eq!(
            get_vec(&pub_params.v_conversion),
            get_vec(&deserialized1.v_conversion)
        );
        assert_eq!(
            get_vec(&pub_params.v_expansion_left),
            get_vec(&deserialized1.v_expansion_left)
        );
        assert_eq!(
            get_vec(&pub_params.v_expansion_right),
            get_vec(&deserialized1.v_expansion_right)
        );
        // A wrong length is an error, not a panic.
        assert!(PublicParameters::deserialize(&params, &serialized1[1..]).is_err());
    }

    #[test]
    fn public_parameters_serialization_is_correct() {
        public_parameters_serialization_is_correct_for_params(get_params())
    }

    #[test]
    fn real_public_parameters_serialization_is_correct() {
        let params = params_from_spec(&ParamSpec {
            n: 2,
            nu_1: 10,
            nu_2: 6,
            p: 512,
            q2_bits: 21,
            t_gsw: 10,
            t_conv: 4,
            t_exp_left: 16,
            t_exp_right: 56,
            instances: 11,
            db_item_size: 100000,
        });
        public_parameters_serialization_is_correct_for_params(params)
    }

    #[test]
    fn real_public_parameters_2_serialization_is_correct() {
        let params = params_from_spec(&ParamSpec {
            n: 4,
            nu_1: 9,
            nu_2: 5,
            p: 256,
            q2_bits: 20,
            t_gsw: 8,
            t_conv: 4,
            t_exp_left: 8,
            t_exp_right: 56,
            instances: 2,
            db_item_size: 65536,
        });
        public_parameters_serialization_is_correct_for_params(params)
    }

    fn query_serialization_is_correct_for_params(params: Params) {
        let mut client = Client::init(&params);
        _ = client.generate_keys(&mut test_rng(21));
        let query = client.generate_query(1, &mut test_rng(22)).unwrap();

        let serialized1 = query.serialize();
        assert_eq!(serialized1.len(), params.query_bytes());
        let deserialized1 = Query::deserialize(&params, &serialized1).unwrap();
        let serialized2 = deserialized1.serialize();

        assert_eq!(serialized1.len(), serialized2.len());
        for i in 0..serialized1.len() {
            assert_eq!(serialized1[i], serialized2[i], "at {}", i);
        }
        // The seed-derived mask is reproduced exactly.
        assert_eq!(query.ct.data, deserialized1.ct.data);
        // Out-of-range items and wrong lengths are errors, not panics.
        let past = params.num_items();
        assert!(client.generate_query(past, &mut test_rng(23)).is_err());
        assert!(Query::deserialize(&params, &serialized1[1..]).is_err());
    }

    #[test]
    fn query_serialization_is_correct() {
        query_serialization_is_correct_for_params(get_params())
    }
}

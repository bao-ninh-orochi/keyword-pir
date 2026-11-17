// PORTED-FROM: interleaved-bff-pir crates/ibff-spiral/src/spiral/params.rs @ 7e440a716e416635608548d506045081bfbf953b (MIT, Copyright (c) 2023, Blyss Inc.)
// Changed: the `ibff_spiral` paths of the kept header below are `keyword_pir_spiral` here. P14 (ring degree 4096): `Q2_VALUES` is the table of the largest prime below `2^bits` that is `1 mod 8192` (the upstream table has four entries that are not, so `Client::init` panicked), `MIN_Q2_BITS` is 16 (no such prime below `2^16`) and the new `MAX_Q2_BITS` is 30 (the u32 NTT; the table loses the sizes 31..36, which `Client::init` cannot run); the rest of the body is unchanged.
// PORTED-FROM: blyssprivacy/sdk lib/spiral-rs/src/params.rs @ fdb7206 (MIT, Copyright (c) 2023, Blyss Inc.)
// Changed:
//  - `crate::` paths become `crate::spiral::` (the vendored modules live under
//    `ibff_spiral::spiral`); rustfmt line wrapping only.
//  - No borrowed parameters: the fields move to `ParamsInner` and `Params` becomes a
//    cheap-to-clone `Arc` handle that derefs to it (`params.n`, `params.poly_len`, ... read as
//    before); the methods now live on the handle.
//  - Free first dimension: new `dim0` (real first-dimension rows, `2^(nu_1-1) < dim0 <=
//    2^nu_1`; `init` sets `2^nu_1`, `with_dim0` derives the free variant); `num_expanded`,
//    `num_items` use it. `g()` is generalised to `ceil(log2(max(2 dim0 - 1, 2 t_gsw nu_2)))` (slot
//    `2i` carries first-dimension bit `i < dim0`, slot `2k+1` fold bit `k`); it equals upstream's
//    formula whenever that is valid. `expand_queries` and `version` are removed;
//    `setup_bytes`/`query_bytes` are simplified accordingly and `response_bytes` (length of
//    `encode`) is new.

use std::mem::size_of;
use std::ops::Deref;
use std::sync::Arc;

use crate::spiral::{arith::*, client::SEED_LENGTH, ntt::*, number_theory::*, poly::*};

pub const MAX_MODULI: usize = 4;

/// Smallest `q2_bits` with a response modulus: a prime `q2 = 1 mod 2d` below `2^bits` exists from 16 bits on at
/// `d = 4096` (`2d = 8192`; there is none below `2^16`).
pub static MIN_Q2_BITS: u64 = 16;
/// Largest `q2_bits` the vendored NTT supports: its lazy butterflies keep residues below `4 q2` in a `u32`
/// (`ntt_forward`: `two_times_modulus_small`), so `q2 < 2^30`; at 31 bits the first multiplication overflows, from
/// 33 bits `q2` does not fit a `u32` (`build_ntt_tables`). This holds at any ring degree.
pub const MAX_Q2_BITS: u64 = 30;

/// The response modulus `q2` of each bit size: **the largest prime below `2^bits` that is `1 mod 8192`**, the
/// condition for a negacyclic NTT of degree `d = 4096` (`ntt::build_ntt_tables` needs a primitive `2d`-th root of
/// unity modulo `q2`); `0` where there is none (below 16 bits). The rule is checked by
/// `tests/q2_table.rs`, which recomputes every entry. Upstream's table (`blyssprivacy/sdk` `lib/spiral-rs`
/// `params.rs`) holds primes `= 1 mod 4096` chosen by another rule, four of which (12289, 12289, 61441, 520193 for
/// 14, 15, 16 and 19 bits) are `4097 mod 8192`, so `Client::init` panicked at `d = 4096`; it also lists sizes 31 to
/// 36, which the NTT cannot run.
pub static Q2_VALUES: [u64; MAX_Q2_BITS as usize + 1] = [
    0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 40961, 114689, 188417, 417793, 1032193,
    2056193, 4169729, 8380417, 16760833, 33538049, 67084289, 134176769, 268369921, 536813569,
    1073692673,
];

/// The data of a parameter set. Held behind [`Params`], a cheap-to-clone
/// handle, so that polynomial matrices, keys and queries can own their
/// parameters instead of borrowing them (no lifetime parameters).
#[derive(Debug, PartialEq, Clone)]
pub struct ParamsInner {
    pub poly_len: usize,
    pub poly_len_log2: usize,
    pub ntt_tables: Vec<Vec<Vec<u64>>>,
    pub scratch: Vec<u64>,

    pub crt_count: usize,
    pub barrett_cr_0: [u64; MAX_MODULI],
    pub barrett_cr_1: [u64; MAX_MODULI],
    pub barrett_cr_0_modulus: u64,
    pub barrett_cr_1_modulus: u64,
    pub mod0_inv_mod1: u64,
    pub mod1_inv_mod0: u64,
    pub moduli: [u64; MAX_MODULI],
    pub modulus: u64,
    pub modulus_log2: u64,
    pub noise_width: f64,

    pub n: usize,
    pub pt_modulus: u64,
    pub q2_bits: u64,
    pub t_conv: usize,
    pub t_exp_left: usize,
    pub t_exp_right: usize,
    pub t_gsw: usize,

    /// `nu_1`: the first dimension has `dim0 <= 2^db_dim_1` real rows, and
    /// `db_dim_1 = ceil(log2(dim0))` for a free first dimension (`dim0 =
    /// 2^db_dim_1` is upstream's power-of-two shape).
    pub db_dim_1: usize,
    /// `nu_2`: the fold dimension has `2^db_dim_2` entries.
    pub db_dim_2: usize,
    /// Real number of first-dimension rows: the server multiplies only these
    /// (free first dimension); the database has
    /// `dim0 * 2^db_dim_2` items.
    pub dim0: usize,
    pub instances: usize,
    pub db_item_size: usize,
}

/// Cheap-to-clone handle to a [`ParamsInner`]; derefs to it, so `params.n`,
/// `params.poly_len`, ... read as before. Equality is by value, with a
/// pointer-equality shortcut so checking that a key, a query and a database
/// share one parameter set costs nothing in the common case.
#[derive(Debug, Clone)]
pub struct Params(Arc<ParamsInner>);

impl PartialEq for Params {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0) || *self.0 == *other.0
    }
}

impl Deref for Params {
    type Target = ParamsInner;

    fn deref(&self) -> &ParamsInner {
        &self.0
    }
}

impl Params {
    pub fn get_ntt_forward_table(&self, i: usize) -> &[u64] {
        self.ntt_tables[i][0].as_slice()
    }
    pub fn get_ntt_forward_prime_table(&self, i: usize) -> &[u64] {
        self.ntt_tables[i][1].as_slice()
    }
    pub fn get_ntt_inverse_table(&self, i: usize) -> &[u64] {
        self.ntt_tables[i][2].as_slice()
    }
    pub fn get_ntt_inverse_prime_table(&self, i: usize) -> &[u64] {
        self.ntt_tables[i][3].as_slice()
    }

    pub fn get_v_neg1(&self) -> Vec<PolyMatrixNTT> {
        let mut v_neg1 = Vec::new();
        for i in 0..self.poly_len_log2 {
            let idx = self.poly_len - (1 << i);
            let mut ng1 = PolyMatrixRaw::zero(&self, 1, 1);
            ng1.data[idx] = 1;
            v_neg1.push((-&ng1).ntt());
        }
        v_neg1
    }

    pub fn get_sk_gsw(&self) -> (usize, usize) {
        (self.n, 1)
    }
    pub fn get_sk_reg(&self) -> (usize, usize) {
        (1, 1)
    }

    /// Number of first-dimension query ciphertexts: the real rows `dim0`.
    pub fn num_expanded(&self) -> usize {
        self.dim0
    }

    /// Number of items of a database: `dim0 * 2^nu_2`.
    pub fn num_items(&self) -> usize {
        self.dim0 * (1 << self.db_dim_2)
    }

    /// A copy of these parameters with a free first dimension of `dim0` real
    /// rows. `None` unless `2^(nu_1 - 1) < dim0 <= 2^nu_1`: the query
    /// expansion depth `g` depends on `ceil(log2(dim0))`, so keys, public
    /// parameters and queries of parameter sets with the same `nu_1` and
    /// different `dim0` in that range are interchangeable.
    pub fn with_dim0(&self, dim0: usize) -> Option<Params> {
        if dim0 == 0 || log2_ceil_usize(dim0) != self.db_dim_1 {
            return None;
        }
        let mut inner = ParamsInner::clone(&self.0);
        inner.dim0 = dim0;
        Some(Params(Arc::new(inner)))
    }

    pub fn item_size(&self) -> usize {
        let logp = log2(self.pt_modulus) as usize;
        self.instances * self.n * self.n * self.poly_len * logp / 8
    }

    /// Rounds of coefficient expansion (`2^g` expanded slots).
    ///
    /// Slot `2i` carries first-dimension bit `i < dim0` and slot `2k + 1` the
    /// `k`-th fold bit (`k < t_gsw * nu_2`), so `2^g` must cover
    /// `max(2 * dim0 - 1, 2 * t_gsw * nu_2)`. For `dim0 = 2^nu_1` and
    /// `t_gsw * nu_2 <= 2^nu_1` this is upstream's `ceil(log2(t_gsw * nu_2 +
    /// 2^nu_1))`; it is the same value whenever upstream's formula is valid.
    /// Without a fold dimension there are no odd slots and `g = ceil(log2 dim0)`.
    pub fn g(&self) -> usize {
        if self.db_dim_2 == 0 {
            return log2_ceil_usize(self.dim0);
        }
        let right = 2 * self.t_gsw * self.db_dim_2;
        log2_ceil_usize(usize::max(2 * self.dim0 - 1, right))
    }

    pub fn stop_round(&self) -> usize {
        log2_ceil_usize(self.t_gsw * self.db_dim_2)
    }

    pub fn setup_bytes(&self) -> usize {
        let packing_sz = ((self.n + 1) - 1) * self.t_conv;
        let mut sz_polys = self.n * packing_sz;

        let expansion_left_sz = self.g() * self.t_exp_left;
        let expansion_right_sz = (self.stop_round() + 1) * self.t_exp_right;
        let conversion_sz = 2 * self.t_conv;
        sz_polys += expansion_left_sz + expansion_right_sz + conversion_sz;

        let sz_bytes = sz_polys * self.poly_len * size_of::<u64>();
        SEED_LENGTH + sz_bytes
    }

    /// Bytes of a query: a seed and one polynomial (the packed, expanded
    /// query ciphertext without its seed-derived mask).
    pub fn query_bytes(&self) -> usize {
        SEED_LENGTH + self.poly_len * size_of::<u64>()
    }

    /// Bytes of one encoded response (`encode`): `q2_bits`-bit entries of
    /// the first row, `log2(4p)`-bit entries of the others, per instance,
    /// rounded up to 64 bits.
    pub fn response_bytes(&self) -> usize {
        let q1_bits = log2_ceil(4 * self.pt_modulus) as usize;
        let num_bits = self.instances
            * ((self.q2_bits as usize * self.n * self.poly_len)
                + (q1_bits * self.n * self.n * self.poly_len));
        ((num_bits + 63) / 64) * 64 / 8
    }

    pub fn bytes_per_chunk(&self) -> usize {
        let trials = self.n * self.n;
        let chunks = self.instances * trials;
        let bytes_per_chunk = f64::ceil(self.db_item_size as f64 / chunks as f64) as usize;
        bytes_per_chunk
    }

    pub fn modp_words_per_chunk(&self) -> usize {
        let bytes_per_chunk = self.bytes_per_chunk();
        let logp = log2(self.pt_modulus);
        let modp_words_per_chunk = f64::ceil((bytes_per_chunk * 8) as f64 / logp as f64) as usize;
        modp_words_per_chunk
    }

    pub fn crt_compose_1(&self, x: u64) -> u64 {
        assert_eq!(self.crt_count, 1);
        x
    }

    pub fn crt_compose_2(&self, x: u64, y: u64) -> u64 {
        assert_eq!(self.crt_count, 2);

        let mut val = (x as u128) * (self.mod1_inv_mod0 as u128);
        val += (y as u128) * (self.mod0_inv_mod1 as u128);

        barrett_reduction_u128(self, val)
    }

    pub fn crt_compose(&self, a: &[u64], idx: usize) -> u64 {
        if self.crt_count == 1 {
            self.crt_compose_1(a[idx])
        } else {
            self.crt_compose_2(a[idx], a[idx + self.poly_len])
        }
    }

    pub fn init(
        poly_len: usize,
        moduli: &[u64],
        noise_width: f64,
        n: usize,
        pt_modulus: u64,
        q2_bits: u64,
        t_conv: usize,
        t_exp_left: usize,
        t_exp_right: usize,
        t_gsw: usize,
        db_dim_1: usize,
        db_dim_2: usize,
        instances: usize,
        db_item_size: usize,
    ) -> Self {
        assert!(q2_bits >= MIN_Q2_BITS);

        let poly_len_log2 = log2(poly_len as u64) as usize;
        let crt_count = moduli.len();
        assert!(crt_count <= MAX_MODULI);
        let mut moduli_array = [0; MAX_MODULI];
        for i in 0..crt_count {
            moduli_array[i] = moduli[i];
        }
        let ntt_tables = build_ntt_tables(poly_len, moduli);
        let scratch = vec![0u64; crt_count * poly_len];
        let mut modulus = 1;
        for m in moduli {
            modulus *= m;
        }
        let modulus_log2 = log2_ceil(modulus);
        let (barrett_cr_0, barrett_cr_1) = get_barrett(moduli);
        let (barrett_cr_0_modulus, barrett_cr_1_modulus) = get_barrett_crs(modulus);
        let mut mod0_inv_mod1 = 0;
        let mut mod1_inv_mod0 = 0;
        if crt_count == 2 {
            mod0_inv_mod1 = moduli[0] * invert_uint_mod(moduli[0], moduli[1]).unwrap();
            mod1_inv_mod0 = moduli[1] * invert_uint_mod(moduli[1], moduli[0]).unwrap();
        }
        Self(Arc::new(ParamsInner {
            poly_len,
            poly_len_log2,
            ntt_tables,
            scratch,
            crt_count,
            barrett_cr_0,
            barrett_cr_1,
            barrett_cr_0_modulus,
            barrett_cr_1_modulus,
            mod0_inv_mod1,
            mod1_inv_mod0,
            moduli: moduli_array,
            modulus,
            modulus_log2,
            noise_width,
            n,
            pt_modulus,
            q2_bits,
            t_conv,
            t_exp_left,
            t_exp_right,
            t_gsw,
            db_dim_1,
            db_dim_2,
            dim0: 1 << db_dim_1,
            instances,
            db_item_size,
        }))
    }
}

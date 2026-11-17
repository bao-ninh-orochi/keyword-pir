// PORTED-FROM: menonsamir/ypir src/server.rs @ a73e550 (MIT, Copyright (c) 2024, Samir Menon)
// Changed: the SimplePIR path (`is_simplepir = true`, `K = 1`), scalar, safe. Ported: `generate_y_constants`,
// `generate_fake_pack_pub_params`, `YServer::new` (the layout), `multiply_with_db_ring`,
// `generate_pseudorandom_query`, `answer_hint_ring`, `answer_query`, `perform_offline_precomputation_simplepir` and
// `perform_online_computation_simplepir`, as `YpirServer`. Not ported: everything of standard YPIR
// (`lwe_multiply_batched_with_db_packed`, `generate_hint_0`, `perform_offline_precomputation`,
// `perform_online_computation`, `smaller_params`, `split_alloc`, the `K`-client batching `multiply_batched_with_db_packed::<K>`),
// `ToM512` and `ToU64` (the digits are `u16`), `AlignedMemory64`, `OfflinePrecomputedValues::{hint_0, hint_1,
// pseudorandom_query_1, smaller_server, prepacked_lwe}` (kept by the reference, not read online: the port does not
// keep the hint or the prepared ciphertexts, 33 MB and 134 MB per instance), the `Measurement` plumbing and timers.
// - The database is `Vec<u16>`, column-major (`db[col * rows + row]`, the reference's layout), validated (digits
//   below `p`, length) instead of built through raw pointer writes; `rows` is any multiple of `d` (the reference
//   pads to `2^(nu_1 + 11)` rows; `db_rows_padded` is `rows`).
// - `generate_pseudorandom_query` does not build a throwaway client and encrypt a one-hot with it: row 0 of a
//   query ciphertext is `-a`, the next polynomial of the public stream `get_seed(seed_idx)`, whatever the secret
//   and the message, so the `a`-polynomials are drawn directly (a test compares with row 0 of a real
//   `YpirClient` query). This removes the reference's use of ambient entropy from setup (S1).
// - `generate_fake_pack_pub_params`: the keys of the zero secret, with a fixed-seed noise stream and row 1 set to
//   0. Only row 0 of the fake keys is read by `precompute_pack` (the row 1 of its result is replaced online), and the
//   reference fills it with noise from the thread RNG; the port is deterministic.
// - The hint is computed per instance, immediately followed by that instance's `precompute_pack`, so the hint
//   (`d x d` words) and the prepared ciphertexts (`d` ciphertexts) of one instance are live at a time, not those
//   of all instances. `multiply_with_db_ring` returns the hint column-major, `d` words per column (the
//   reference transposes twice); `prep_pack_lwes` takes it as is.
// - The online step takes the CRT-packed query (`client::pack_query`) and the client's condensed key rows, returns
//   `Result`, and the modulus switch is `modswitch::switch`.
// - Phase 2: the public seeds are arguments (`generate_pseudorandom_query_with`, `generate_fake_pack_pub_params_with`,
//   `perform_offline_precomputation_with`; the functions without `_with` use the reference's fixed seeds), the ring degree is
//   the shape's, and `db_bytes` / `OfflinePrecomputedValues::resident_bytes` report the bytes the wrapper's `Sizes` count.

use std::ops::Range;

use keyword_pir_core::rand_core::SeedableRng;
use keyword_pir_core::{Error, Result};
use rand_chacha::ChaCha20Rng;

use crate::spiral::params::Params;
use crate::spiral::poly::{PolyMatrix, PolyMatrixNTT, PolyMatrixRaw, add_into, multiply, to_ntt};
use crate::ypir::client::raw_generate_expansion_params;
use crate::ypir::firstpass::fast_batched_dot_product;
use crate::ypir::modswitch;
use crate::ypir::packing::{
    Condensed, Precomp, YConstants, pack_many_lwes, precompute_pack, prep_pack_lwes,
};
use crate::ypir::params::{STATIC_SEED_2, YpirSeeds, YpirShape, get_seed, q_prime_1, q_prime_2};
use crate::ypir::ring::{add_into_no_reduce, negacyclic_perm};

/// `Y = X^(d / 2^l)` and `-Y` for `l = 1..=log2 d`, NTT form (`generate_y_constants`).
pub fn generate_y_constants(params: &Params) -> YConstants {
    let mut y_constants = Vec::new();
    let mut neg_y_constants = Vec::new();
    for num_cts_log2 in 1..params.poly_len_log2 + 1 {
        let num_cts = 1 << num_cts_log2;

        // Y = X^(poly_len / num_cts)
        let mut y_raw = PolyMatrixRaw::zero(params, 1, 1);
        y_raw.data[params.poly_len / num_cts] = 1;
        let y = y_raw.ntt();

        let mut neg_y_raw = PolyMatrixRaw::zero(params, 1, 1);
        neg_y_raw.data[params.poly_len / num_cts] = params.modulus - 1;
        let neg_y = neg_y_raw.ntt();

        y_constants.push(y);
        neg_y_constants.push(neg_y);
    }

    (y_constants, neg_y_constants)
}

/// The key-switching keys of the zero secret (`generate_fake_pack_pub_params`): row 0 is the public `a`-row of the
/// clients' keys (`STATIC_SEED_2`), row 1 is 0.
pub fn generate_fake_pack_pub_params(params: &Params) -> Vec<PolyMatrixNTT> {
    generate_fake_pack_pub_params_with(params, STATIC_SEED_2)
}

/// [`generate_fake_pack_pub_params`] with the public seed `seed_k` of the keys' `a`-parts.
pub fn generate_fake_pack_pub_params_with(params: &Params, seed_k: [u8; 32]) -> Vec<PolyMatrixNTT> {
    let mut pack_pub_params = raw_generate_expansion_params(
        params,
        &PolyMatrixRaw::zero(params, 1, 1),
        params.poly_len_log2,
        params.t_exp_left,
        &mut ChaCha20Rng::from_seed([0u8; 32]),
        &mut ChaCha20Rng::from_seed(seed_k),
    );
    for w in &mut pack_pub_params {
        for col in 0..w.cols {
            w.get_poly_mut(1, col).fill(0);
        }
    }
    pack_pub_params
}

/// Row 0 of the selection ciphertexts, preprocessed: `NTT(negacyclic_perm(-a_i, 0))` for the `blocks`
/// `a`-polynomials of the public stream `get_seed(public_seed_idx)` (`generate_pseudorandom_query`).
pub fn generate_pseudorandom_query(
    params: &Params,
    blocks: usize,
    public_seed_idx: u8,
) -> Vec<PolyMatrixNTT> {
    generate_pseudorandom_query_with(params, blocks, get_seed(public_seed_idx))
}

/// [`generate_pseudorandom_query`] with the public seed `seed_a` itself.
pub fn generate_pseudorandom_query_with(
    params: &Params,
    blocks: usize,
    seed_a: [u8; 32],
) -> Vec<PolyMatrixNTT> {
    let mut rng_pub = ChaCha20Rng::from_seed(seed_a);
    (0..blocks)
        .map(|_| {
            let a = PolyMatrixRaw::random_rng(params, 1, 1, &mut rng_pub);
            // -a, canonical (the reference reads row 0 of a ciphertext after an NTT round trip)
            let neg_a: Vec<u64> = a
                .get_poly(0, 0)
                .iter()
                .map(|x| if *x == 0 { 0 } else { params.modulus - *x })
                .collect();
            let transformed = negacyclic_perm(&neg_a, 0, params.modulus);
            let mut pol = PolyMatrixRaw::zero(params, 1, 1);
            pol.as_mut_slice().copy_from_slice(&transformed);
            pol.ntt()
        })
        .collect()
}

/// What the server computes once from the database, independent of every client: the constants of the packing
/// tree, the fake keys and the per-instance CDKS tables.
pub struct OfflinePrecomputedValues {
    pub y_constants: YConstants,
    pub fake_pack_pub_params: Vec<PolyMatrixNTT>,
    pub precomp: Precomp,
}

impl OfflinePrecomputedValues {
    /// Bytes held: the constants, the fake keys and the per-instance tables (`Sizes::server_resident` of the wrapper
    /// counts exactly these words).
    pub fn resident_bytes(&self) -> u64 {
        let polys = |v: &[PolyMatrixNTT]| v.iter().map(|m| m.data.len() as u64 * 8).sum::<u64>();
        let tables: u64 = self
            .precomp
            .iter()
            .map(|(res, digits, tables)| {
                res.data.len() as u64 * 8
                    + digits.iter().map(|c| c.data.len() as u64 * 8).sum::<u64>()
                    + tables
                        .iter()
                        .map(|t| t.len() as u64 * size_of::<usize>() as u64)
                        .sum::<u64>()
            })
            .sum();
        polys(&self.y_constants.0)
            + polys(&self.y_constants.1)
            + polys(&self.fake_pack_pub_params)
            + tables
    }
}

/// The database and its offline/online computation (`YServer<u16>` with `is_simplepir`).
pub struct YpirServer {
    params: Params,
    shape: YpirShape,
    /// `db[col * rows + row]`, digits below `p`.
    db: Vec<u16>,
}

impl YpirServer {
    /// A server over the column-major digit matrix `db` (`rows * cols` digits below `p`). `params` must be built
    /// for `shape` (`params::build_params`).
    pub fn new(params: &Params, shape: &YpirShape, db: Vec<u16>) -> Result<Self> {
        if params.poly_len != shape.degree()
            || params.dim0 != shape.blocks()
            || params.instances != shape.instances()
        {
            return Err(Error::Mismatch {
                what: "ypir parameters were built for another shape",
            });
        }
        let expected = shape.rows() * shape.cols();
        if db.len() != expected {
            return Err(Error::ShapeMismatch {
                what: "ypir database digits",
                expected: expected as u64,
                got: db.len() as u64,
            });
        }
        if let Some(bad) = db.iter().find(|x| u64::from(**x) >= params.pt_modulus) {
            return Err(Error::ValueOutOfRange {
                what: "ypir database digit",
                value: u64::from(*bad),
                modulus: params.pt_modulus,
            });
        }
        Ok(Self {
            params: params.clone(),
            shape: *shape,
            db,
        })
    }

    /// A server over digits given row by row: `digit(row, col)`.
    pub fn from_fn(
        params: &Params,
        shape: &YpirShape,
        mut digit: impl FnMut(usize, usize) -> u16,
    ) -> Result<Self> {
        let rows = shape.rows();
        let cols = shape.cols();
        let mut db = vec![0u16; rows * cols];
        for i in 0..rows {
            for j in 0..cols {
                db[j * rows + i] = digit(i, j);
            }
        }
        Self::new(params, shape, db)
    }

    pub fn params(&self) -> &Params {
        &self.params
    }

    pub fn shape(&self) -> &YpirShape {
        &self.shape
    }

    /// Bytes of the digit matrix (`u16` per digit).
    pub fn db_bytes(&self) -> u64 {
        self.db.len() as u64 * 2
    }

    pub fn db_rows_padded(&self) -> usize {
        self.shape.rows()
    }

    pub fn db_cols(&self) -> usize {
        self.shape.cols()
    }

    pub fn get_elem(&self, row: usize, col: usize) -> u16 {
        self.db[col * self.db_rows_padded() + row] // stored transposed
    }

    pub fn get_row(&self, row: usize) -> Vec<u16> {
        (0..self.db_cols())
            .map(|col| self.get_elem(row, col))
            .collect()
    }

    /// `b^T D` for the CRT-packed query `b` (`multiply_batched_with_db_packed::<1>`): one word per column.
    pub fn answer_query(&self, aligned_query_packed: &[u64]) -> Result<Vec<u64>> {
        let rows = self.db_rows_padded();
        let cols = self.db_cols();
        let mut result = vec![0u64; cols];
        fast_batched_dot_product(
            &self.params,
            &mut result,
            aligned_query_packed,
            rows,
            &self.db,
            rows,
            cols,
        )?;
        Ok(result)
    }

    /// For each column in `col_range`, `sum_i preprocessed_query[i] * D_{col, block i}` as a polynomial product
    /// (`multiply_with_db_ring`): the hint column `h_col`, `d` words, columns concatenated.
    pub fn multiply_with_db_ring(
        &self,
        preprocessed_query: &[PolyMatrixNTT],
        col_range: Range<usize>,
    ) -> Result<Vec<u64>> {
        let params = &self.params;
        let db_rows_poly = self.shape.blocks();
        let db_rows = self.db_rows_padded();
        if preprocessed_query.len() != db_rows_poly || col_range.end > self.db_cols() {
            return Err(Error::ShapeMismatch {
                what: "ypir hint query",
                expected: db_rows_poly as u64,
                got: preprocessed_query.len() as u64,
            });
        }

        let mut result = Vec::with_capacity(col_range.len() * params.poly_len);
        let db = &self.db;

        let mut prod = PolyMatrixNTT::zero(params, 1, 1);
        let mut db_elem_poly = PolyMatrixRaw::zero(params, 1, 1);
        let mut db_elem_ntt = PolyMatrixNTT::zero(params, 1, 1);

        for col in col_range {
            let mut sum = PolyMatrixNTT::zero(params, 1, 1);

            for row in 0..db_rows_poly {
                for z in 0..params.poly_len {
                    db_elem_poly.data[z] = u64::from(db[col * db_rows + row * params.poly_len + z]);
                }
                to_ntt(&mut db_elem_ntt, &db_elem_poly);

                multiply(&mut prod, &preprocessed_query[row], &db_elem_ntt);

                if row == db_rows_poly - 1 {
                    add_into(&mut sum, &prod);
                } else {
                    add_into_no_reduce(&mut sum, &prod);
                }
            }

            result.extend(sum.raw().as_slice());
        }
        Ok(result)
    }

    /// The hint `H = A^T D` for the first `cols` columns, `d` words per column (`answer_hint_ring`).
    pub fn answer_hint_ring(&self, public_seed_idx: u8, cols: usize) -> Result<Vec<u64>> {
        let preprocessed_query =
            generate_pseudorandom_query(&self.params, self.shape.blocks(), public_seed_idx);
        self.multiply_with_db_ring(&preprocessed_query, 0..cols)
    }

    /// The silent preprocessing (`perform_offline_precomputation_simplepir`) with the reference's fixed public seeds.
    pub fn perform_offline_precomputation_simplepir(&self) -> Result<OfflinePrecomputedValues> {
        self.perform_offline_precomputation_with(&YpirSeeds::reference())
    }

    /// The silent preprocessing for the public seeds `seeds`: a pure function of the database and the seeds.
    pub fn perform_offline_precomputation_with(
        &self,
        seeds: &YpirSeeds,
    ) -> Result<OfflinePrecomputedValues> {
        let params = &self.params;
        let num_rlwe_outputs = self.shape.instances();

        let preprocessed_query =
            generate_pseudorandom_query_with(params, self.shape.blocks(), seeds.a);
        let y_constants = generate_y_constants(params);
        let fake_pack_pub_params = generate_fake_pack_pub_params_with(params, seeds.k);

        let mut precomp: Precomp = Vec::with_capacity(num_rlwe_outputs);
        for i in 0..num_rlwe_outputs {
            // hint_0 of this instance: d columns of d words
            let hint = self.multiply_with_db_ring(
                &preprocessed_query,
                i * params.poly_len..(i + 1) * params.poly_len,
            )?;
            let prepacked_lwe = prep_pack_lwes(params, &hint, params.poly_len)?;
            drop(hint);
            precomp.push(precompute_pack(
                params,
                params.poly_len_log2,
                prepacked_lwe,
                &fake_pack_pub_params,
                &y_constants,
            )?);
        }

        Ok(OfflinePrecomputedValues {
            y_constants,
            fake_pack_pub_params,
            precomp,
        })
    }

    /// The online computation of one query (`perform_online_computation_simplepir`): first pass, packing,
    /// modulus switch. `first_dim_queries_packed` is `client::pack_query` of the `rows` words of the query,
    /// `pack_pub_params_row_1s` the client's condensed key rows. Returns one switched ciphertext (12,288 bytes) per
    /// instance.
    pub fn perform_online_computation_simplepir(
        &self,
        first_dim_queries_packed: &[u64],
        offline_vals: &OfflinePrecomputedValues,
        pack_pub_params_row_1s: &[Condensed],
    ) -> Result<Vec<Vec<u8>>> {
        let params = &self.params;
        if first_dim_queries_packed.len() != self.db_rows_padded() {
            return Err(Error::ShapeMismatch {
                what: "ypir query length",
                expected: self.db_rows_padded() as u64,
                got: first_dim_queries_packed.len() as u64,
            });
        }
        if offline_vals.precomp.len() != self.shape.instances() {
            return Err(Error::Mismatch {
                what: "ypir precomputation of another database",
            });
        }

        // RLWE reduced moduli
        let rlwe_q_prime_1 = q_prime_1();
        let rlwe_q_prime_2 = q_prime_2(params);

        let intermediate = self.answer_query(first_dim_queries_packed)?;

        let num_rlwe_outputs = self.shape.instances();
        let packed = pack_many_lwes(
            params,
            &offline_vals.precomp,
            &intermediate,
            num_rlwe_outputs,
            pack_pub_params_row_1s,
            &offline_vals.y_constants,
        )?;

        let mut packed_mod_switched = Vec::with_capacity(packed.len());
        for ct in &packed {
            let res = ct.raw();
            packed_mod_switched.push(modswitch::switch(&res, rlwe_q_prime_1, rlwe_q_prime_2)?);
        }

        Ok(packed_mod_switched)
    }
}

#[cfg(test)]
mod test {
    use keyword_pir_core::Limits;
    use keyword_pir_core::rand_core::Rng;

    use super::*;
    use crate::spiral::util::test_rng;
    use crate::ypir::client::{YpirClient, pack_query};
    use crate::ypir::params::{PT_MODULUS, SEED_0, build_params};

    fn server(rows: usize, instances: usize, seed: u64) -> YpirServer {
        let shape = YpirShape::new(rows, instances, &Limits::DEFAULT).unwrap();
        let params = build_params(&shape, PT_MODULUS, 3).unwrap();
        let mut r = test_rng(seed);
        let db: Vec<u16> = (0..rows * shape.cols())
            .map(|_| (r.next_u32() % 16384) as u16)
            .collect();
        YpirServer::new(&params, &shape, db).unwrap()
    }

    /// `(p * d) mod (X^n + 1)` mod `q`, textbook `O(n^2)` with `u128` `%` (no NTT, no Barrett).
    fn naive_negacyclic_mul(p: &[u64], d: &[u64], q: u64) -> Vec<u64> {
        let n = p.len();
        let q = u128::from(q);
        let mut out = vec![0u128; n];
        for (i, pi) in p.iter().enumerate() {
            for (j, dj) in d.iter().enumerate() {
                let prod = u128::from(*pi) * u128::from(*dj) % q;
                let k = i + j;
                if k < n {
                    out[k] = (out[k] + prod) % q;
                } else {
                    out[k - n] = (out[k - n] + q - prod) % q;
                }
            }
        }
        out.into_iter().map(|x| x as u64).collect()
    }

    #[test]
    fn pseudorandom_query_is_row_zero_of_a_real_query() {
        // the throwaway client of the reference is not needed: row 0 of any selection ciphertext is -a of the
        // public stream, whatever the secret and the index
        let s = server(2 * 2048, 1, 1);
        let params = s.params();
        let direct = generate_pseudorandom_query(params, 2, SEED_0);
        let client = YpirClient::new(params, &mut test_rng(2));
        let cts = client
            .generate_query_impl(SEED_0, 3000, &mut test_rng(3))
            .unwrap();
        for (d, ct) in direct.iter().zip(&cts) {
            let row0 = negacyclic_perm(ct.get_poly(0, 0), 0, params.modulus);
            let mut pol = PolyMatrixRaw::zero(params, 1, 1);
            pol.as_mut_slice().copy_from_slice(&row0);
            assert_eq!(d.as_slice(), pol.ntt().as_slice());
        }
    }

    #[test]
    fn hint_matches_the_textbook_negacyclic_product() {
        // H column = sum over blocks of perm0(-a_blk) * D_{col, blk} (a polynomial product), by the NTT path and by
        // the O(n^2) definition
        let s = server(2 * 2048, 1, 4);
        let params = s.params();
        let q = params.modulus;
        let cols = [0usize, 1, 1234, 2047];
        let mut rng_pub = ChaCha20Rng::from_seed(get_seed(SEED_0));
        let perms: Vec<Vec<u64>> = (0..2)
            .map(|_| {
                let a = PolyMatrixRaw::random_rng(params, 1, 1, &mut rng_pub);
                let neg: Vec<u64> = a.get_poly(0, 0).iter().map(|x| (q - x) % q).collect();
                negacyclic_perm(&neg, 0, q)
            })
            .collect();
        let hint = s.answer_hint_ring(SEED_0, 2048).unwrap();
        assert_eq!(hint.len(), 2048 * 2048);
        for col in cols {
            let mut want = vec![0u64; 2048];
            for (blk, perm) in perms.iter().enumerate() {
                let d: Vec<u64> = (0..2048)
                    .map(|z| u64::from(s.get_elem(blk * 2048 + z, col)))
                    .collect();
                let prod = naive_negacyclic_mul(perm, &d, q);
                for z in 0..2048 {
                    want[z] = (want[z] + prod[z]) % q;
                }
            }
            assert_eq!(&hint[col * 2048..(col + 1) * 2048], &want[..], "col {col}");
        }
    }

    #[test]
    fn the_lwe_layer_alone_decrypts_to_the_database() {
        // For every column j: d * (b_j + <h_j, s>) = Delta * D[idx][j] + e^T D_j, e small (T2 test plan 1c).
        let s = server(3 * 2048, 1, 5);
        let params = s.params();
        let q = i128::from(params.modulus);
        let delta = i128::from(params.modulus / params.pt_modulus);
        let client = YpirClient::new(params, &mut test_rng(6));
        for idx in [0usize, 2047, 2048, 3 * 2048 - 1] {
            let b = client
                .generate_query(SEED_0, idx, &mut test_rng(7))
                .unwrap();
            let intermediate = s.answer_query(&pack_query(params, &b)).unwrap();
            let hint = s.answer_hint_ring(SEED_0, 2048).unwrap();
            let sk = client.sk_reg().get_poly(0, 0);
            let mut worst = 0i128;
            for j in 0..2048 {
                let h = &hint[j * 2048..(j + 1) * 2048];
                let mut acc = i128::from(intermediate[j]);
                for k in 0..2048 {
                    acc += i128::from(h[k]) * i128::from(sk[k]);
                }
                let lhs = (acc.rem_euclid(q) * 2048).rem_euclid(q);
                let want = delta * i128::from(s.get_elem(idx, j));
                let diff = (lhs - want).rem_euclid(q);
                worst = worst.max(diff.min(q - diff));
            }
            // noise e^T D_j: sqrt(rows) * 2^14 * sigma, far below Delta / 2 = 2^40.9
            assert!(worst < 1 << 28, "idx {idx}: worst noise {worst}");
        }
    }

    #[test]
    fn first_pass_is_the_dot_product_with_the_query() {
        // answer_query against a direct sum over the stored digits, any rows
        let s = server(2 * 2048, 1, 8);
        let params = s.params();
        let mut r = test_rng(9);
        let b: Vec<u64> = (0..2 * 2048)
            .map(|_| r.next_u64() % params.modulus)
            .collect();
        let out = s.answer_query(&pack_query(params, &b)).unwrap();
        let q = u128::from(params.modulus);
        for j in [0usize, 5, 2047] {
            let mut sum = 0u128;
            for (i, bi) in b.iter().enumerate() {
                sum = (sum + u128::from(*bi) * u128::from(s.get_elem(i, j))) % q;
            }
            assert_eq!(u128::from(out[j]), sum);
        }
    }
}

// PORTED-FROM: menonsamir/ypir src/kernel.rs @ a73e550 (MIT, Copyright (c) 2024, Samir Menon)
// Changed: rewritten scalar and safe. `fast_batched_dot_product_avx512` (AVX-512 intrinsics, raw pointers, `ToM512`,
// `AlignedMemory64`, the batch const `K`) becomes `fast_batched_dot_product` for one query: per column, two `u64`
// accumulators (the two CRT limbs of the packed query word, `lo | hi << 32`), a Barrett reduction every `CHUNK`
// terms, then `crt_compose_2`; the structure (per column, per CRT limb, chunked reduction, compose at the end) is
// the reference's. No divisibility assumption on the row count (the reference truncates `num_chunks` and forces a
// power of two; `server.rs:172`), shape mismatches are `Error::ShapeMismatch`, not `assert_eq!`. The database is
// `&[u16]`, column-major (`b_t[j * rows + k]`, as the reference stores it transposed). `c` is overwritten (the
// reference adds to a zeroed buffer).

use keyword_pir_core::{Error, Result};

use crate::spiral::arith::{barrett_coeff_u64, barrett_u64};
use crate::spiral::params::Params;

/// Terms per accumulator before a reduction: a product is below `2^32 * 2^16 = 2^48` (a `u32` limb of the packed
/// query times a `u16` digit), so `2^15` terms stay below `2^63` whatever the inputs.
const CHUNK: usize = 1 << 15;

/// `c[j] = sum_k a[k] * b_t[j * b_rows + k] mod q` for `j < b_cols`, where `a[k] = (x mod q0) | (x mod q1) << 32`
/// is the CRT-packed query word of `x` and `b_t` the database, column-major.
pub fn fast_batched_dot_product(
    params: &Params,
    c: &mut [u64],
    a: &[u64],
    a_elems: usize,
    b_t: &[u16],
    b_rows: usize,
    b_cols: usize,
) -> Result<()> {
    if params.crt_count != 2 {
        return Err(Error::Invariant {
            what: "ypir first pass needs two CRT moduli",
        });
    }
    if a_elems != b_rows || a.len() != a_elems {
        return Err(Error::ShapeMismatch {
            what: "ypir first pass: query length",
            expected: b_rows as u64,
            got: a.len() as u64,
        });
    }
    if c.len() != b_cols || b_t.len() != b_rows.saturating_mul(b_cols) {
        return Err(Error::ShapeMismatch {
            what: "ypir first pass: database length",
            expected: b_rows.saturating_mul(b_cols) as u64,
            got: b_t.len() as u64,
        });
    }

    let mask = u64::from(u32::MAX);
    for (j, out) in c.iter_mut().enumerate() {
        let col = &b_t[j * b_rows..(j + 1) * b_rows];
        let mut acc = 0u64;
        for (a_chunk, b_chunk) in a.chunks(CHUNK).zip(col.chunks(CHUNK)) {
            let mut sum_lo = 0u64;
            let mut sum_hi = 0u64;
            for (x, y) in a_chunk.iter().zip(b_chunk) {
                let y = u64::from(*y);
                sum_lo += (*x & mask) * y;
                sum_hi += (*x >> 32) * y;
            }
            let lo = barrett_coeff_u64(params, sum_lo, 0);
            let hi = barrett_coeff_u64(params, sum_hi, 1);
            acc = barrett_u64(params, acc + params.crt_compose_2(lo, hi));
        }
        *out = acc;
    }
    Ok(())
}

#[cfg(test)]
mod test {
    use super::*;
    use crate::spiral::arith::barrett_reduction_u128;
    use crate::spiral::util::test_rng;
    use crate::ypir::client::pack_query;
    use crate::ypir::ring::test::test_params;
    use keyword_pir_core::rand_core::Rng;

    /// Textbook `sum_i b_i D_ij mod q` over `u128`, no CRT.
    fn naive(params: &Params, b: &[u64], db: &[u16], rows: usize, cols: usize) -> Vec<u64> {
        (0..cols)
            .map(|j| {
                let mut s = 0u128;
                for i in 0..rows {
                    s += u128::from(b[i]) * u128::from(db[j * rows + i]);
                }
                barrett_reduction_u128(params, s)
            })
            .collect()
    }

    #[test]
    fn first_pass_matches_the_big_integer_oracle() {
        let params = test_params();
        let mut rng = test_rng(11);
        // rows not a multiple of the chunk or of 8 (the reference kernel could not), digits up to 2^16 - 1
        for (rows, cols) in [
            (1usize, 1usize),
            (37, 5),
            (2048, 9),
            (3 * 2048 + 5, 4),
            (CHUNK + 17, 3),
        ] {
            let b: Vec<u64> = (0..rows).map(|_| rng.next_u64() % params.modulus).collect();
            let db: Vec<u16> = (0..rows * cols).map(|_| rng.next_u32() as u16).collect();
            let mut out = vec![0u64; cols];
            fast_batched_dot_product(
                &params,
                &mut out,
                &pack_query(&params, &b),
                rows,
                &db,
                rows,
                cols,
            )
            .unwrap();
            assert_eq!(out, naive(&params, &b, &db, rows, cols), "rows {rows}");
        }
    }

    #[test]
    fn worst_case_inputs_do_not_overflow() {
        // all-ones digits and the largest residues: the chunk bound (2^48 per term, 2^15 terms) holds
        let params = test_params();
        let rows = 3 * CHUNK;
        let b = vec![params.modulus - 1; rows];
        let db = vec![u16::MAX; rows * 2];
        let mut out = vec![0u64; 2];
        fast_batched_dot_product(
            &params,
            &mut out,
            &pack_query(&params, &b),
            rows,
            &db,
            rows,
            2,
        )
        .unwrap();
        assert_eq!(out, naive(&params, &b, &db, rows, 2));
    }

    #[test]
    fn shape_errors() {
        let params = test_params();
        let a = vec![0u64; 4];
        let db = vec![0u16; 8];
        let mut c = vec![0u64; 2];
        assert!(fast_batched_dot_product(&params, &mut c, &a, 4, &db, 4, 2).is_ok());
        assert!(fast_batched_dot_product(&params, &mut c, &a, 3, &db, 4, 2).is_err());
        assert!(fast_batched_dot_product(&params, &mut c, &a, 4, &db[..7], 4, 2).is_err());
        let mut c3 = vec![0u64; 3];
        assert!(fast_batched_dot_product(&params, &mut c3, &a, 4, &db, 4, 2).is_err());
    }
}

// PORTED-FROM: menonsamir/ypir src/modulus_switch.rs @ a73e550 (MIT, Copyright (c) 2024, Samir Menon)
// Changed: the `ModulusSwitch` trait on `PolyMatrixRaw` becomes the two free functions `switch` and `recover`.
// The bit stream is written and read by `write_bits` / `read_bits` below (little-endian bit order, the order of the
// reference's `write_arbitrary_bits` on little-endian machines, which reads native-endian words) instead of the
// vendored `read_arbitrary_bits`, which indexes 8 or 16 bytes at a time and would read past the end of a response
// whose length is not a multiple of 8. `recover` returns `Error::Wire` on a wrong length (the reference
// `assert_eq!`s) and `Error::ValueOutOfRange` on a first-row value not below `q'_2` (the 28-bit field holds up to
// `2^28 - 1 > q'_2 = 268369921`); `q'_1` is a power of two so every 20-bit value is canonical. The bit widths are
// computed with integer `ceil(log2)` (the reference uses `f64::log2().ceil()`); the argument names are the
// reference's: `q_1 = q'_1` (for the second row), `q_2 = q'_2` (for the first row), as `params::q_prime_1/2`. Phase 2:
// `switched_len_for` gives the length from the ring degree alone (the wrapper's closed forms).

use keyword_pir_core::{Error, Result};

use crate::spiral::arith::rescale;
use crate::spiral::params::Params;
use crate::spiral::poly::{PolyMatrix, PolyMatrixRaw};

/// `ceil(log2 q)` for `q >= 2`: bits of `q - 1`.
fn bits_of(q: u64) -> usize {
    (u64::BITS - (q - 1).leading_zeros()) as usize
}

fn write_bits(data: &mut [u8], val: u64, bit_offs: usize, num_bits: usize) {
    for b in 0..num_bits {
        if (val >> b) & 1 == 1 {
            let pos = bit_offs + b;
            data[pos / 8] |= 1 << (pos % 8);
        }
    }
}

fn read_bits(data: &[u8], bit_offs: usize, num_bits: usize) -> u64 {
    let mut val = 0u64;
    for b in 0..num_bits {
        let pos = bit_offs + b;
        val |= u64::from((data[pos / 8] >> (pos % 8)) & 1) << b;
    }
    val
}

/// Bytes of a switched ciphertext: `d (ceil(log2 q_2) + ceil(log2 q_1))` bits (`12 288` for the reference).
pub fn switched_len(params: &Params, q_1: u64, q_2: u64) -> usize {
    switched_len_for(params.poly_len, q_1, q_2)
}

/// [`switched_len`] for the ring degree `degree`, without a `Params` object.
pub fn switched_len_for(degree: usize, q_1: u64, q_2: u64) -> usize {
    (degree * (bits_of(q_2) + bits_of(q_1))).div_ceil(8)
}

/// Switch the `2 x 1` ciphertext `ct` (modulus `q`): row 0 to `q_2` (`ceil(log2 q_2)` bits per coefficient), row 1
/// to `q_1`, bit-packed, row 0 first.
pub fn switch(ct: &PolyMatrixRaw, q_1: u64, q_2: u64) -> Result<Vec<u8>> {
    if ct.rows != 2 || ct.cols != 1 {
        return Err(Error::ShapeMismatch {
            what: "ypir modulus switch: ciphertext rows",
            expected: 2,
            got: ct.rows as u64,
        });
    }
    let params = &ct.params;
    let q_1_bits = bits_of(q_2);
    let q_2_bits = bits_of(q_1);
    let mut res = vec![0u8; switched_len(params, q_1, q_2)];
    let mut bit_offs = 0;
    let (row_0, row_1) = (ct.get_poly(0, 0), ct.get_poly(1, 0));
    for z in 0..params.poly_len {
        let val_rescaled = rescale(row_0[z], params.modulus, q_2);
        write_bits(&mut res, val_rescaled, bit_offs, q_1_bits);
        bit_offs += q_1_bits;
    }
    for z in 0..params.poly_len {
        let val_rescaled = rescale(row_1[z], params.modulus, q_1);
        write_bits(&mut res, val_rescaled, bit_offs, q_2_bits);
        bit_offs += q_2_bits;
    }
    Ok(res)
}

/// The inverse of [`switch`], rescaling back to `q` (lossy by the rounding of the switch).
pub fn recover(params: &Params, q_1: u64, q_2: u64, ciphertext: &[u8]) -> Result<PolyMatrixRaw> {
    let q_1_bits = bits_of(q_2);
    let q_2_bits = bits_of(q_1);
    let total_sz_bytes = switched_len(params, q_1, q_2);
    if ciphertext.len() != total_sz_bytes {
        return Err(Error::Wire {
            what: "ypir response: wrong ciphertext length",
        });
    }

    let mut res = PolyMatrixRaw::zero(params, 2, 1);
    let mut bit_offs = 0;
    let (row_0, row_1) = res.data.as_mut_slice().split_at_mut(params.poly_len);
    for slot in row_0.iter_mut() {
        let val = read_bits(ciphertext, bit_offs, q_1_bits);
        if val >= q_2 {
            return Err(Error::ValueOutOfRange {
                what: "ypir response first-row coefficient",
                value: val,
                modulus: q_2,
            });
        }
        *slot = rescale(val, q_2, params.modulus);
        bit_offs += q_1_bits;
    }
    for slot in row_1.iter_mut() {
        let val = read_bits(ciphertext, bit_offs, q_2_bits);
        if val >= q_1 {
            return Err(Error::ValueOutOfRange {
                what: "ypir response second-row coefficient",
                value: val,
                modulus: q_1,
            });
        }
        *slot = rescale(val, q_1, params.modulus);
        bit_offs += q_2_bits;
    }

    Ok(res)
}

#[cfg(test)]
mod test {
    use super::*;
    use crate::spiral::util::test_rng;
    use crate::ypir::params::{q_prime_1, q_prime_2};
    use crate::ypir::ring::test::test_params;

    #[test]
    fn length_is_the_paper_ciphertext() {
        let p = test_params();
        assert_eq!(switched_len(&p, q_prime_1(), q_prime_2(&p)), 12_288);
    }

    #[test]
    fn switch_then_recover_is_within_the_rounding() {
        let p = test_params();
        let (q1, q2) = (q_prime_1(), q_prime_2(&p));
        let ct = PolyMatrixRaw::random_rng(&p, 2, 1, &mut test_rng(1));
        let bytes = switch(&ct, q1, q2).unwrap();
        let back = recover(&p, q1, q2, &bytes).unwrap();
        let q = i128::from(p.modulus);
        // row 0 lost log2(q / q_2) = 28 bits, row 1 36 bits: error at most q / (2 q') per coefficient
        for (row, qp) in [(0usize, q2), (1usize, q1)] {
            let bound = q / (2 * i128::from(qp)) + 1;
            for z in 0..p.poly_len {
                let d = i128::from(back.get_poly(row, 0)[z]) - i128::from(ct.get_poly(row, 0)[z]);
                let d = d.rem_euclid(q).min(q - d.rem_euclid(q));
                assert!(d <= bound, "row {row} coeff {z}: {d} > {bound}");
            }
        }
        // a second round trip is exact (the rescaled values are fixed points)
        let bytes2 = switch(&back, q1, q2).unwrap();
        assert_eq!(bytes, bytes2);
    }

    #[test]
    fn recover_rejects_malformed_input() {
        let p = test_params();
        let (q1, q2) = (q_prime_1(), q_prime_2(&p));
        assert!(recover(&p, q1, q2, &[]).is_err());
        assert!(recover(&p, q1, q2, &vec![0u8; 12_287]).is_err());
        assert!(recover(&p, q1, q2, &vec![0u8; 12_289]).is_err());
        assert!(recover(&p, q1, q2, &vec![0u8; 12_288]).is_ok());
        // all ones: the 28-bit first-row fields are 2^28 - 1 >= q'_2
        let err = recover(&p, q1, q2, &vec![0xffu8; 12_288]).err().unwrap();
        assert!(matches!(err, Error::ValueOutOfRange { .. }), "{err:?}");
        // a first-row field equal to q'_2 exactly is rejected, one below is accepted
        let mut b = vec![0u8; 12_288];
        write_bits(&mut b, q2, 0, 28);
        assert!(recover(&p, q1, q2, &b).is_err());
        let mut b = vec![0u8; 12_288];
        write_bits(&mut b, q2 - 1, 0, 28);
        assert!(recover(&p, q1, q2, &b).is_ok());
    }

    #[test]
    fn switch_rejects_a_wrong_shape() {
        let p = test_params();
        let ct = PolyMatrixRaw::zero(&p, 1, 1);
        assert!(switch(&ct, q_prime_1(), q_prime_2(&p)).is_err());
    }

    #[test]
    fn bit_helpers_round_trip_at_odd_offsets() {
        let mut buf = vec![0u8; 16];
        write_bits(&mut buf, 0x00ab_cdef, 3, 28);
        write_bits(&mut buf, 0x55555, 31, 20);
        assert_eq!(read_bits(&buf, 3, 28), 0x00ab_cdef);
        assert_eq!(read_bits(&buf, 31, 20), 0x55555);
    }
}

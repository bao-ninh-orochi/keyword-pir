// PORTED-FROM: interleaved-bff-pir crates/ibff-respire/src/respire/math/ntt.rs @ 7e440a716e416635608548d506045081bfbf953b (MIT, Copyright 2024 Alexander Burton and others)
// Changed: The test import `rand::SeedableRng` becomes `keyword_pir_core::rand_core::SeedableRng`.
// PORTED-FROM: AMACB/respire src/math/ntt.rs @ fd20d38 (MIT, Copyright 2024 Alexander Burton and others)
// Changed:
//  - `crate::math::` paths become `crate::respire::math::` (the vendored modules live under
//    `ibff_respire::respire`).
//  - Scalar and safe: the AVX2 `ntt_neg_forward`/`ntt_neg_backward` and their `cfg` gates
//    are removed; the former `*_fallback` bodies are the public functions, with `get_unchecked`
//    replaced by checked indexing, so the file has no `unsafe`.
//  - The stress test seeds from a fixed seed (rand 0.9); the unused `ratio32` columns of the
//    tables are kept (they fed the AVX2 path).
//  - rustfmt (the workspace configuration, edition 2024 style): layout and import order only.

use crate::respire::math::int_mod::IntMod;
use crate::respire::math::int_mod_cyclo_eval::IntModCycloEval;
use crate::respire::math::simd_utils::Aligned32;
use crate::respire::math::utils::{floor_log, get_ratio32, mod_inverse, reverse_bits_fast};

/// Compile time lookup table for NTT-related operations
struct NTTTable<const D: usize, const N: u64> {}

#[derive(Copy, Clone)]
struct MulTable<const N: u64> {
    value: IntMod<N>,
    #[allow(unused)]
    ratio32: u64,
}

impl<const N: u64> MulTable<N> {
    const fn zero() -> Self {
        MulTable {
            value: IntMod::from_u64_const(0_u64),
            ratio32: 0,
        }
    }
}

impl<const D: usize, const N: u64> NTTTable<D, N> {
    const W_POWERS_BIT_REVERSED: [MulTable<N>; D] = get_powers_bit_reversed::<D, N>(false);
    const W_INV_POWERS_BIT_REVERSED: [MulTable<N>; D] = get_powers_bit_reversed::<D, N>(true);
    const LOG_D: usize = floor_log(2, D as u64);
    const INV_D: IntMod<N> = IntMod::from_u64_const(mod_inverse(D as u64, N));
    #[allow(unused)]
    const INV_D_RATIO32: u64 = get_ratio32::<N>(mod_inverse(D as u64, N) % N);
}

const fn get_powers_bit_reversed<const D: usize, const N: u64>(invert: bool) -> [MulTable<N>; D] {
    let root = if invert {
        IntMod::from_u64_const(mod_inverse(IntModCycloEval::<D, N>::W, N))
    } else {
        IntMod::from_u64_const(IntModCycloEval::<D, N>::W)
    };

    let mut table = [MulTable::zero(); D];
    let mut cur = IntMod::from_u64_const(1_u64);
    let mut idx = 0;

    while idx < D {
        let ratio32 = get_ratio32::<N>(cur.into_u64_const());
        table[reverse_bits_fast::<D>(idx)] = MulTable {
            value: cur,
            ratio32,
        };

        cur = IntMod::mul_const(cur, root);
        idx += 1
    }
    table
}

pub fn ntt_neg_forward<const D: usize, const N: u64>(values: &mut Aligned32<[IntMod<N>; D]>) {
    // Algorithm 2 of https://arxiv.org/pdf/2103.16400.pdf
    for round in 0..NTTTable::<D, N>::LOG_D {
        let block_count = 1_usize << round;
        let block_half_stride = D >> (1_usize + round);
        let block_stride = 2 * block_half_stride;
        for block_idx in 0..block_count {
            let block_left_half_range =
                (block_idx * block_stride)..(block_idx * block_stride + block_half_stride);

            let w: IntMod<N> =
                NTTTable::<D, N>::W_POWERS_BIT_REVERSED[block_count + block_idx].value;
            for left_idx in block_left_half_range {
                let right_idx = left_idx + block_half_stride;
                // Butterfly
                let x = values.0[left_idx];
                let y = w * values.0[right_idx];
                values.0[left_idx] = x + y;
                values.0[right_idx] = x - y;
            }
        }
    }
}

pub fn ntt_neg_backward<const D: usize, const N: u64>(values: &mut Aligned32<[IntMod<N>; D]>) {
    // Algorithm 3 of https://arxiv.org/pdf/2103.16400.pdf
    for round in 0..NTTTable::<D, N>::LOG_D {
        let block_count = D >> (1_usize + round);
        let block_half_stride = 1 << round;
        let block_stride = 2 * block_half_stride;

        for block_idx in 0..block_count {
            let block_left_half_range =
                (block_idx * block_stride)..(block_idx * block_stride + block_half_stride);

            let w: IntMod<N> =
                NTTTable::<D, N>::W_INV_POWERS_BIT_REVERSED[block_count + block_idx].value;

            for left_idx in block_left_half_range {
                let right_idx = left_idx + block_half_stride;
                // Butterfly
                let x = values.0[left_idx];
                let y = values.0[right_idx];
                values.0[left_idx] = x + y;
                values.0[right_idx] = (x - y) * w;
            }
        }
    }

    for value in values.0.iter_mut() {
        *value *= NTTTable::<D, N>::INV_D;
    }
}

#[cfg(test)]
mod test {
    use super::*;
    use crate::respire::math::int_mod_cyclo::IntModCyclo;
    use crate::respire::math::int_mod_cyclo_eval::IntModCycloEval;
    use crate::respire::math::int_mod_poly::IntModPoly;
    use crate::respire::math::rand_sampled::RandUniformSampled;
    use crate::respire::math::ring_elem::RingElement;
    use keyword_pir_core::rand_core::SeedableRng;
    use rand_chacha::ChaCha20Rng;
    use std::iter;
    use std::time::Instant;

    const D: usize = 4;
    const P: u64 = 268369921_u64;

    #[test]
    fn test_ntt_neg_forward() {
        let mut values: Aligned32<[IntMod<P>; 4]> =
            Aligned32([1_u64.into(), 2_u64.into(), 3_u64.into(), 4_u64.into()]);
        let coeff_poly = IntModPoly::from(vec![1_u64, 2_u64, 3_u64, 4_u64]);

        let w = IntMod::from(IntModCycloEval::<D, P>::W);

        ntt_neg_forward::<D, P>(&mut values);
        let expected = [
            coeff_poly.eval(w),
            coeff_poly.eval(w.pow(5)), // swapped, since order is bit reversed
            coeff_poly.eval(w.pow(3)),
            coeff_poly.eval(w.pow(7)),
        ];

        assert_eq!(values.0, expected);
    }

    #[test]
    fn test_ntt_neg_inverses() {
        let mut values: Aligned32<[IntMod<P>; 4]> =
            Aligned32([1_u64.into(), 2_u64.into(), 3_u64.into(), 4_u64.into()]);
        let expected = values.0;

        ntt_neg_forward::<D, P>(&mut values);
        ntt_neg_backward::<D, P>(&mut values);

        assert_eq!(values.0, expected);
    }

    #[test]
    fn test_ntt_neg_mul() {
        let mut values1: Aligned32<[IntMod<P>; 4]> =
            Aligned32([1_u64.into(), 2_u64.into(), 3_u64.into(), 4_u64.into()]);
        let mut values2: Aligned32<[IntMod<P>; 4]> =
            Aligned32([5_u64.into(), 6_u64.into(), 7_u64.into(), 8_u64.into()]);

        ntt_neg_forward::<D, P>(&mut values1);
        ntt_neg_forward::<D, P>(&mut values2);
        let mut result_points = Aligned32([
            values1.0[0] * values2.0[0],
            values1.0[1] * values2.0[1],
            values1.0[2] * values2.0[2],
            values1.0[3] * values2.0[3],
        ]);
        ntt_neg_backward::<D, P>(&mut result_points);

        let coeff1_poly = IntModPoly::from(vec![1_u64, 2_u64, 3_u64, 4_u64]);
        let coeff2_poly = IntModPoly::from(vec![5_u64, 6_u64, 7_u64, 8_u64]);
        let result_poly = &coeff1_poly * &coeff2_poly;

        let (result_first, result_second) = result_poly.coeff.as_slice().split_at(4);
        // x^4 = -1
        let expected: Vec<IntMod<P>> = result_first
            .iter()
            .zip(result_second.iter().chain(iter::repeat(&IntMod::zero())))
            .map(|(x, y)| x - y)
            .collect();

        assert_eq!(expected, result_points.0);
    }

    fn test_ntt_forward_size<const DD: usize>() {
        let mut vec_mod = vec![];
        for i in 0..DD as u64 {
            vec_mod.push(IntMod::from(i + 1));
        }

        let mut values: Aligned32<[IntMod<P>; DD]> = Aligned32(vec_mod.clone().try_into().unwrap());
        let coeff_poly = IntModPoly::<P>::from(vec_mod);

        let w = IntMod::from(IntModCycloEval::<DD, P>::W);

        ntt_neg_forward::<DD, P>(&mut values);
        let mut expected = vec![];
        expected.resize(DD, IntMod::zero());
        for i in 0..DD {
            expected[reverse_bits_fast::<DD>(i)] = coeff_poly.eval(w.pow(2 * (i as u64) + 1));
        }

        assert_eq!(values.0, expected.as_slice());
    }

    #[test]
    fn test_ntt_forward_8() {
        test_ntt_forward_size::<8>();
    }

    #[test]
    fn test_ntt_forward_16() {
        test_ntt_forward_size::<16>();
    }

    #[test]
    fn test_ntt_forward_32() {
        test_ntt_forward_size::<32>();
    }

    #[test]
    fn test_ntt_forward_64() {
        test_ntt_forward_size::<64>();
    }

    #[test]
    fn test_ntt_forward_128() {
        test_ntt_forward_size::<128>();
    }

    #[ignore]
    #[test]
    fn test_ntt_stress() {
        const D: usize = 2048;
        const P: u64 = 268369921;
        type RCoeff = IntModCyclo<D, P>;
        type REval = IntModCycloEval<D, P>;

        const NUM_ITER: usize = 1 << 16;

        let mut rng = ChaCha20Rng::seed_from_u64(0x6e74);
        let mut elems = Vec::with_capacity(NUM_ITER);
        for _ in 0..NUM_ITER {
            elems.push(RCoeff::rand_uniform(&mut rng));
        }
        let elems_clone = elems.clone();

        let start = Instant::now();
        for (x_expected, x_test) in elems.into_iter().zip(elems_clone.into_iter()) {
            let x_test_eval = REval::from(x_test);
            let x_test = RCoeff::from(x_test_eval);
            assert_eq!(x_expected, x_test);
        }
        let end = Instant::now();
        eprintln!(
            "took {:?} to do {} iterations ({:?} / iter)",
            end - start,
            NUM_ITER,
            (end - start) / NUM_ITER as u32
        );
    }
}

// PORTED-FROM: interleaved-bff-pir crates/ibff-spiral/src/spiral/util.rs @ 7e440a716e416635608548d506045081bfbf953b (MIT, Copyright (c) 2023, Blyss Inc.)
// Changed: rand_core 0.10: `SeedableRng` is `keyword_pir_core::rand_core::SeedableRng` (`test_rng` is the same stream). The ring degree, the two moduli and the error width are the crate constant `crate::params::LATTICE` (d = 4096; P14) instead of the literals `2048`, `[268369921, 249561089]` and `6.4`: in `params_from_spec`, in the test constructors `get_test_params`, `get_short_keygen_params` and in the test `params_from_spec_correct`; the item-size default of `params_from_spec` uses `LATTICE.ring_degree`.
// PORTED-FROM: blyssprivacy/sdk lib/spiral-rs/src/util.rs @ fdb7206 (MIT, Copyright (c) 2023, Blyss Inc.)
// Changed:
//  - `crate::` paths become `crate::spiral::` (the vendored modules live under
//    `ibff_spiral::spiral`); rustfmt line wrapping only.
//  - No JSON, no files: `params_from_json{,_obj}`, `get_params_from_store` (reads
//    `../params_store.json`, `println!`), the JSON `CFG_*` constants, `get_empty_params` and the
//    `serde_json`/`std::fs` imports are removed; `ParamSpec` + `params_from_spec` carry the same
//    defaults (item size, `q2_bits` clamp) without JSON.
//  - Ported to rand 0.9: the ambient-randomness helpers (`get_seed`, `get_seeded_rng`,
//    `get_chacha_rng`, `get_static_*`; `SmallRng`, `thread_rng`) are replaced by `test_rng(seed)`,
//    a fixed-seed ChaCha20 stream.
//  - `FAST_SPEC` names the fast test parameter set so a test can derive a variant (replaces
//    mutating a `Params` field).
//  - No direct-upload parameters (`get_no_expansion_testing_params`, `ParamSpec::{expand_queries,
//    version}` removed); `reorient_reg_ciphertexts` reorients the real `dim0` rows (free first
//    dimension).

use crate::params::LATTICE;
use crate::spiral::{arith::*, params::*, poly::*};
use keyword_pir_core::rand_core::SeedableRng;
use rand_chacha::ChaCha20Rng;

pub fn calc_index(indices: &[usize], lengths: &[usize]) -> usize {
    let mut idx = 0usize;
    let mut prod = 1usize;
    for i in (0..indices.len()).rev() {
        idx += indices[i] * prod;
        prod *= lengths[i];
    }
    idx
}

pub fn decompose_index(indices: &mut [usize], index: usize, lengths: &[usize]) {
    let mut cur = index;
    let mut prod = 1usize;
    for i in 1..lengths.len() {
        prod *= lengths[i];
    }

    for i in 0..lengths.len() {
        let val = cur / prod;
        cur -= val * prod;
        indices[i] = val;
        if i < lengths.len() - 1 {
            prod /= lengths[i + 1];
        }
    }
}

pub fn get_test_params() -> Params {
    Params::init(
        LATTICE.ring_degree,
        &LATTICE.moduli,
        LATTICE.error_width,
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

pub fn get_short_keygen_params() -> Params {
    Params::init(
        LATTICE.ring_degree,
        &LATTICE.moduli,
        LATTICE.error_width,
        2,
        256,
        20,
        4,
        4,
        4,
        4,
        9,
        6,
        1,
        2048,
    )
}

pub fn get_expansion_testing_params() -> Params {
    params_from_spec(&ParamSpec {
        n: 2,
        nu_1: 9,
        nu_2: 6,
        p: 256,
        q2_bits: 20,
        t_gsw: 8,
        t_conv: 4,
        t_exp_left: 8,
        t_exp_right: 56,
        instances: 1,
        db_item_size: 8192,
    })
}

pub const FAST_SPEC: ParamSpec = ParamSpec {
    n: 2,
    nu_1: 6,
    nu_2: 2,
    p: 256,
    q2_bits: 20,
    t_gsw: 8,
    t_conv: 4,
    t_exp_left: 8,
    t_exp_right: 8,
    instances: 1,
    db_item_size: 8192,
};

pub fn get_fast_expansion_testing_params() -> Params {
    params_from_spec(&FAST_SPEC)
}

/// A deterministic ChaCha20 stream for tests and fixtures (the library itself
/// never seeds from anywhere but the caller's rng).
pub fn test_rng(seed: u64) -> ChaCha20Rng {
    ChaCha20Rng::seed_from_u64(seed)
}

/// The fields of a Spiral parameter set (the JSON object of upstream,
/// without the JSON): `params_from_spec` fills in the fixed ring, moduli and
/// noise width of the crate's lattice (`crate::params::LATTICE`).
#[derive(Clone, Copy, Debug)]
pub struct ParamSpec {
    pub n: usize,
    pub nu_1: usize,
    pub nu_2: usize,
    pub p: u64,
    pub q2_bits: u64,
    pub t_gsw: usize,
    pub t_conv: usize,
    pub t_exp_left: usize,
    pub t_exp_right: usize,
    pub instances: usize,
    /// `0` means "all `n^2 * d * ceil(log2 p) / 8` bytes of the item" (`d` the ring degree), as upstream.
    pub db_item_size: usize,
}

pub fn params_from_spec(spec: &ParamSpec) -> Params {
    let q2_bits = u64::max(spec.q2_bits, MIN_Q2_BITS);
    let mut db_item_size = spec.db_item_size;
    if db_item_size == 0 {
        db_item_size = spec.instances * spec.n * spec.n;
        db_item_size = db_item_size * LATTICE.ring_degree * log2_ceil(spec.p) as usize / 8;
    }
    Params::init(
        LATTICE.ring_degree,
        &LATTICE.moduli,
        LATTICE.error_width,
        spec.n,
        spec.p,
        q2_bits,
        spec.t_conv,
        spec.t_exp_left,
        spec.t_exp_right,
        spec.t_gsw,
        spec.nu_1,
        spec.nu_2,
        spec.instances,
        db_item_size,
    )
}

pub fn read_arbitrary_bits(data: &[u8], bit_offs: usize, num_bits: usize) -> u64 {
    let word_off = bit_offs / 64;
    let bit_off_within_word = bit_offs % 64;
    if (bit_off_within_word + num_bits) <= 64 {
        let idx = word_off * 8;
        let val = u64::from_ne_bytes(data[idx..idx + 8].try_into().unwrap());
        (val >> bit_off_within_word) & ((1u64 << num_bits) - 1)
    } else {
        let idx = word_off * 8;
        let val = u128::from_ne_bytes(data[idx..idx + 16].try_into().unwrap());
        ((val >> bit_off_within_word) & ((1u128 << num_bits) - 1)) as u64
    }
}

pub fn write_arbitrary_bits(data: &mut [u8], mut val: u64, bit_offs: usize, num_bits: usize) {
    let word_off = bit_offs / 64;
    let bit_off_within_word = bit_offs % 64;
    val = val & ((1u64 << num_bits) - 1);
    if (bit_off_within_word + num_bits) <= 64 {
        let idx = word_off * 8;
        let mut cur_val = u64::from_ne_bytes(data[idx..idx + 8].try_into().unwrap());
        cur_val &= !(((1u64 << num_bits) - 1) << bit_off_within_word);
        cur_val |= val << bit_off_within_word;
        data[idx..idx + 8].copy_from_slice(&u64::to_ne_bytes(cur_val));
    } else {
        let idx = word_off * 8;
        let mut cur_val = u128::from_ne_bytes(data[idx..idx + 16].try_into().unwrap());
        let mask = !(((1u128 << num_bits) - 1) << bit_off_within_word);
        cur_val &= mask;
        cur_val |= (val as u128) << bit_off_within_word;
        data[idx..idx + 16].copy_from_slice(&u128::to_ne_bytes(cur_val));
    }
}

pub fn reorient_reg_ciphertexts(params: &Params, out: &mut [u64], v_reg: &Vec<PolyMatrixNTT>) {
    let poly_len = params.poly_len;
    let crt_count = params.crt_count;

    assert_eq!(crt_count, 2);
    assert!(log2(params.moduli[0]) <= 32);

    let num_reg_expanded = params.dim0;
    let ct_rows = v_reg[0].rows;
    let ct_cols = v_reg[0].cols;

    assert_eq!(ct_rows, 2);
    assert_eq!(ct_cols, 1);

    for j in 0..num_reg_expanded {
        for r in 0..ct_rows {
            for m in 0..ct_cols {
                for z in 0..params.poly_len {
                    let idx_a_in =
                        r * (ct_cols * crt_count * poly_len) + m * (crt_count * poly_len);
                    let idx_a_out = z * (num_reg_expanded * ct_cols * ct_rows)
                        + j * (ct_cols * ct_rows)
                        + m * (ct_rows)
                        + r;
                    let val1 = v_reg[j].data[idx_a_in + z] % params.moduli[0];
                    let val2 = v_reg[j].data[idx_a_in + params.poly_len + z] % params.moduli[1];

                    out[idx_a_out] = val1 | (val2 << 32);
                }
            }
        }
    }
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn params_from_spec_correct() {
        let b = params_from_spec(&ParamSpec {
            n: 2,
            nu_1: 9,
            nu_2: 6,
            p: 256,
            q2_bits: 20,
            t_gsw: 8,
            t_conv: 4,
            t_exp_left: 8,
            t_exp_right: 56,
            instances: 1,
            db_item_size: 2048,
        });
        let c = Params::init(
            LATTICE.ring_degree,
            &LATTICE.moduli,
            LATTICE.error_width,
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
        );
        assert_eq!(b, c);
    }

    #[test]
    fn test_decompose_calc_correct() {
        let lengths = [5, 4, 3];
        let indices = [2, 1, 2];
        let idx = calc_index(&indices, &lengths);
        let mut gues_indices = [0, 0, 0];
        decompose_index(&mut gues_indices, idx, &lengths);
        assert_eq!(indices, gues_indices);
    }

    #[test]
    fn test_read_write_arbitrary_bits() {
        let len = 4096;
        let num_bits = 9;
        let mut data = vec![0u8; len];
        let scaled_len = len * 8 / num_bits - 64;
        let mut bit_offs = 0;
        let get_from = |i: usize| -> u64 { ((i * 7 + 13) % (1 << num_bits)) as u64 };
        for i in 0..scaled_len {
            write_arbitrary_bits(data.as_mut_slice(), get_from(i), bit_offs, num_bits);
            bit_offs += num_bits;
        }
        bit_offs = 0;
        for i in 0..scaled_len {
            let val = read_arbitrary_bits(data.as_slice(), bit_offs, num_bits);
            assert_eq!(val, get_from(i));
            bit_offs += num_bits;
        }
    }
}

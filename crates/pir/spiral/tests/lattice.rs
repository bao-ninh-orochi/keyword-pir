//! The lattice constant (`params::LATTICE`, P14): ring degree 4096, the moduli, the error width and the secret
//! weight are in one place, and every consumer (the vendored parameter object, the closed forms of `layout`, the wire
//! checks, the noise model) agrees with it.

use keyword_pir_spiral::layout::{self, Q, query_bytes};
use keyword_pir_spiral::params::{LATTICE, POLY_LEN, SpiralConfig, SpiralParams};
use keyword_pir_spiral::spiral::client::HAMMING_WEIGHT;
use keyword_pir_spiral::spiral::util::{ParamSpec, params_from_spec};

#[test]
fn the_lattice_is_the_one_of_p14() {
    assert_eq!(LATTICE.ring_degree, 4096);
    assert_eq!(LATTICE.moduli, [268_369_921, 249_561_089]);
    assert_eq!(LATTICE.error_width, 6.4);
    assert_eq!(LATTICE.hamming_weight, 256);
    assert_eq!(LATTICE.modulus(), 66_974_689_739_603_969);
    assert_eq!(LATTICE.modulus_bits(), 56);
    // Both primes are `1 mod 2d`: the negacyclic NTT of degree 4096 exists.
    for p in LATTICE.moduli {
        assert_eq!(p % (2 * LATTICE.ring_degree as u64), 1, "{p}");
    }
    assert_eq!(POLY_LEN, LATTICE.ring_degree);
    assert_eq!(Q, LATTICE.modulus());
    assert_eq!(HAMMING_WEIGHT, LATTICE.hamming_weight);
}

#[test]
fn every_parameter_object_is_built_on_the_lattice() {
    let cfg = SpiralConfig {
        n: 1,
        kappa: 8,
        dim0: 2,
        nu2: 1,
        t_gsw: 8,
        t_conv: 4,
        t_exp_left: 8,
        t_exp_right: 28,
        q2_bits: 20,
    };
    let params = SpiralParams::new(cfg).unwrap();
    let v = params.vendored();
    assert_eq!(v.poly_len, LATTICE.ring_degree);
    assert_eq!(&v.moduli[..2], &LATTICE.moduli);
    assert_eq!(v.modulus, LATTICE.modulus());
    assert_eq!(v.modulus_log2, u64::from(LATTICE.modulus_bits()));
    assert_eq!(v.noise_width, LATTICE.error_width);
    assert_eq!(v.query_bytes() as u64, query_bytes());
    assert_eq!(query_bytes(), 32 + 4096 * 8);
    // The test constructors of the vendored layer are on the same lattice.
    let spec = ParamSpec {
        n: 1,
        nu_1: 1,
        nu_2: 1,
        p: 256,
        q2_bits: 20,
        t_gsw: 8,
        t_conv: 4,
        t_exp_left: 8,
        t_exp_right: 28,
        instances: 1,
        db_item_size: 0,
    };
    let s = params_from_spec(&spec);
    assert_eq!(s.poly_len, LATTICE.ring_degree);
    // `0` is "the whole item": `n^2 * d * ceil(log2 p) / 8` bytes.
    assert_eq!(s.db_item_size, 4096 * 8 / 8);
}

#[test]
fn the_sizes_follow_the_ring_degree() {
    let cfg = SpiralConfig {
        n: 2,
        kappa: 4,
        dim0: 505,
        nu2: 6,
        t_gsw: 8,
        t_conv: 3,
        t_exp_left: 5,
        t_exp_right: 20,
        q2_bits: 19,
    };
    assert_eq!(cfg.item_coefficients(), 2 * 2 * 4096);
    // `d * (q2_bits * n + (kappa + 2) * n^2) / 8`.
    assert_eq!(layout::response_bytes(&cfg), 4096 * (19 * 2 + 6 * 4) / 8);
    // One polynomial of the ring in NTT form is two residues, 8 bytes each.
    assert_eq!(
        layout::stored_key_bytes(&cfg) - layout::SEED_BYTES,
        // n(n+1) t_conv + g 2 t_left + (stop_round + 1) 2 t_right + 4 t_conv, g = 10, stop_round = 6.
        (2 * 3 * 3 + 10 * 2 * 5 + 7 * 2 * 20 + 4 * 3) * 4096 * 2 * 8
    );
}

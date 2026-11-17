// PORTED-FROM: menonsamir/ypir src/params.rs @ a73e550 (MIT, Copyright (c) 2024, Samir Menon)
// Changed: the SimplePIR path only (`params_for_scenario_simplepir` and `internal_params_for`); the standard-YPIR
// `params_for_scenario`, `LWEParams` and the `serde_json` parameter reader are not ported (the parameters are
// Rust values, no JSON). The ring degree, the moduli, the error width and the secret width are one constant,
// `YPIR_LATTICE`, kept apart from the `LATTICE` of Spiral (d = 4096): phase 2 moves YPIR to 128 bits by changing
// this one constant and the reduced moduli. The row count is `YpirShape::rows`, any multiple of `d` (a free first
// dimension, as the Spiral port has; upstream pads to a power of two), checked before any allocation. The reduced
// moduli are functions (`q_prime_1`, `q_prime_2`) instead of the `GetQPrime` trait. Seeds: `scheme.rs` constants
// `STATIC_PUBLIC_SEED`, `SEED_0`, `STATIC_SEED_2` and `client.rs` `get_seed`. Phase 2: the ring degree is a field of
// `YpirShape` (`YPIR_LATTICE.ring_degree` is the default, `TINY_RING_DEGREE` the conformance set), and `YpirSeeds` carries
// the two public seeds the PIR derives from the build seed (the reference's fixed seeds stay for the known-answer test
// and the phase-1 tests). P16: the secret is the paper's discrete Gaussian of width `YPIR_LATTICE.secret_width` (the error's),
// not the reference code's sparse ternary one: `hamming_weight` is replaced by `secret_width`.

use keyword_pir_core::{Error, Limits, Result};

use crate::spiral::arith::{log2_ceil, log2_ceil_usize};
use crate::spiral::params::{MAX_Q2_BITS, Params, Q2_VALUES};

/// The RLWE lattice of YPIR+SP as the reference code sets it (`params.rs:8`, `:92`; `spiral-rs` `client.rs:13`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct YpirLattice {
    /// Ring degree `d` of `Z_q[X] / (X^d + 1)`: `poly_len` default of `ext_params_from_json` (`params.rs:35`).
    pub ring_degree: usize,
    /// The two NTT primes of `q`: `DEFAULT_MODULI` (`params.rs:8`), both `1 mod 2d`.
    pub moduli: [u64; 2],
    /// Width `s` of the discrete Gaussian error, `s = 6.4 sqrt(2 pi)` (`noise_width` of `internal_params_for`,
    /// `params.rs:92`; the sampler of the fork and of the port weight `exp(-pi x^2 / s^2)`, so the standard
    /// deviation is 6.4).
    pub error_width: f64,
    /// Width of the discrete Gaussian the RLWE secret is drawn from: the **paper's** choice (Sec. 3 and 4: the secret is
    /// sampled from the error distribution), the same width as the error. The reference **code** samples a sparse
    /// ternary secret (`HAMMING_WEIGHT` 256, `spiral-rs` `client.rs:13`), 121.35 bits by the full lattice estimator;
    /// the Gaussian secret is 131.50 bits (P16, `reports/Y2a-ypir-params.md`), so the port follows the paper here.
    pub secret_width: f64,
}

impl YpirLattice {
    /// `q`, the product of the two moduli.
    pub const fn modulus(&self) -> u64 {
        self.moduli[0] * self.moduli[1]
    }
}

/// The reference lattice (phase 1). `d = 2048`, `q = 268369921 * 249561089`.
pub const YPIR_LATTICE: YpirLattice = YpirLattice {
    ring_degree: 2048,
    moduli: [268_369_921, 249_561_089],
    error_width: 16.042_421,
    secret_width: 16.042_421,
};

/// `d`, the ring degree.
pub const POLY_LEN: usize = YPIR_LATTICE.ring_degree;
/// `log2 d`.
pub const POLY_LEN_LOG2: usize = 11;
/// `kappa` of the reference SimplePIR variant: `p = 1 << 14` (`params_for_scenario_simplepir`, `params.rs:131`).
pub const PT_BITS: u32 = 14;
/// `p = 2^14`.
pub const PT_MODULUS: u64 = 1 << PT_BITS;
/// The bit size of the reduced modulus of the first row, `q2_bits = 28` (`params.rs:132`).
pub const Q2_BITS: u64 = 28;
/// Key-switching gadget length `t_exp_left = 3` (`params.rs:133`).
pub const T_EXP_LEFT: usize = 3;
/// The reduced modulus of the second row, `q'_1 = 2^20` (`GetQPrime for Params`, `params.rs:149`).
pub const fn q_prime_1() -> u64 {
    1 << 20
}

/// The reduced modulus of the first row, `q'_2 = Q2_VALUES[q2_bits]` (`params.rs:153-160`; the paper names the two
/// moduli the other way round, `noise_analysis.rs:131`).
pub fn q_prime_2(params: &Params) -> u64 {
    if params.q2_bits == params.modulus_log2 {
        params.modulus
    } else {
        Q2_VALUES[params.q2_bits as usize]
    }
}

/// `q'_2` without a `Params` object: `Q2_VALUES[Q2_BITS]`.
pub fn q_prime_2_const() -> u64 {
    Q2_VALUES[Q2_BITS as usize]
}

/// The public seed of the `a`-polynomials of the query ciphertexts is `get_seed(SEED_0)` (`scheme.rs:19-21`).
pub const STATIC_PUBLIC_SEED: [u8; 32] = [0u8; 32];
/// Index of the public seed of the query `a`-polynomials (`scheme.rs:22`).
pub const SEED_0: u8 = 0;
/// The public seed of the `a`-parts of the packing keys (`scheme.rs:26-28`).
pub const STATIC_SEED_2: [u8; 32] = {
    let mut s = [0u8; 32];
    s[0] = 2;
    s
};

/// `get_seed` (`client.rs:140`): the static public seed with its first byte replaced by the index.
pub fn get_seed(public_seed_idx: u8) -> [u8; 32] {
    let mut seed = STATIC_PUBLIC_SEED;
    seed[0] = public_seed_idx;
    seed
}

/// The ring degree of the conformance set (`YpirSp::tiny`): a small power of two, so a setup costs milliseconds. Not a
/// deployment set; the lattice hardness is not claimed for it.
pub const TINY_RING_DEGREE: usize = 128;

/// The two public seeds of one instance: the `a`-polynomials of the selection ciphertexts and the `a`-parts of the
/// packing keys. The PIR derives them from the build seed; the reference fixes them (`STATIC_PUBLIC_SEED`,
/// `STATIC_SEED_2`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct YpirSeeds {
    /// Seed of the query `a`-polynomials (the reference's `get_seed(SEED_0)`).
    pub a: [u8; 32],
    /// Seed of the packing keys' `a`-parts (the reference's `STATIC_SEED_2`).
    pub k: [u8; 32],
}

impl YpirSeeds {
    /// The reference's fixed seeds.
    pub fn reference() -> Self {
        Self {
            a: get_seed(SEED_0),
            k: STATIC_SEED_2,
        }
    }
}

/// The database shape of one SP instance: `rows` rows of `instances * d` columns of `kappa`-bit digits.
///
/// The reference derives `nu_1` from `rows` with `rows = 2^(nu_1 + 11)` and `instances = ceil(item_bits / (d * 14))`
/// (`params_for_scenario_simplepir`); the port keeps `instances` and lets `rows` be any multiple of `d`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct YpirShape {
    degree: usize,
    rows: usize,
    instances: usize,
}

impl YpirShape {
    /// At the reference ring degree. `rows` must be a positive multiple of `d`, `instances` positive; the digit
    /// matrix and the first-pass vectors must fit `limits` (`u32` words).
    pub fn new(rows: usize, instances: usize, limits: &Limits) -> Result<Self> {
        Self::with_degree(POLY_LEN, rows, instances, limits)
    }

    /// At ring degree `degree` (a power of two, a multiple of 8, at most 4096: the moduli are `1 mod 8192`).
    pub fn with_degree(
        degree: usize,
        rows: usize,
        instances: usize,
        limits: &Limits,
    ) -> Result<Self> {
        if !degree.is_power_of_two() || !(64..=4096).contains(&degree) {
            return Err(Error::invalid(
                "ypir: the ring degree must be a power of two in 64..=4096",
            ));
        }
        if rows == 0 || rows % degree != 0 {
            return Err(Error::invalid(
                "ypir: rows must be a positive multiple of the ring degree",
            ));
        }
        if instances == 0 {
            return Err(Error::invalid("ypir: instances must be positive"));
        }
        let cols = (instances as u64)
            .checked_mul(degree as u64)
            .ok_or_else(|| Error::invalid("ypir: instance count overflows"))?;
        let cells = (rows as u64)
            .checked_mul(cols)
            .ok_or_else(|| Error::invalid("ypir: database size overflows"))?;
        limits.check_u16("ypir database", cells)?;
        // the first pass holds the CRT-packed query (u64 per row) and the CDKS tables (3 polys of d u64 per node, d - 1 nodes)
        limits.check("ypir query", 2 * rows as u64)?;
        let tables = (instances as u64)
            .checked_mul(2 * 3 * degree as u64 * (degree as u64 - 1))
            .ok_or_else(|| Error::invalid("ypir: instance count overflows"))?;
        limits.check("ypir packing tables", tables)?;
        Ok(Self {
            degree,
            rows,
            instances,
        })
    }

    /// The ring degree `d`.
    pub fn degree(&self) -> usize {
        self.degree
    }

    /// Number of rows `rho`.
    pub fn rows(&self) -> usize {
        self.rows
    }

    /// Number of `d`-column instances `c`.
    pub fn instances(&self) -> usize {
        self.instances
    }

    /// `rho / d`, the number of selection ciphertexts.
    pub fn blocks(&self) -> usize {
        self.rows / self.degree
    }

    /// `omega = c * d`.
    pub fn cols(&self) -> usize {
        self.instances * self.degree
    }
}

/// `internal_params_for` (`params.rs:69-97`) with the fixed SP values `n = 1`, `nu_2 = 1`, `t_gsw = 3`,
/// `t_conv = 4`, `t_exp_right = 2`; `p` and `t_exp_left` are arguments (the reference passes `p = 2^14`,
/// `t_exp_left = 3`; the packing tests use other values).
pub fn build_params(shape: &YpirShape, p: u64, t_exp_left: usize) -> Result<Params> {
    if t_exp_left == 0 || t_exp_left > 56 {
        return Err(Error::invalid("ypir: t_exp_left must be in 1..=56"));
    }
    if !p.is_power_of_two() || p < 2 {
        return Err(Error::invalid("ypir: p must be a power of two"));
    }
    if Q2_BITS > MAX_Q2_BITS {
        return Err(Error::Invariant {
            what: "ypir: q2_bits above MAX_Q2_BITS",
        });
    }
    let nu_1 = log2_ceil_usize(shape.blocks());
    let db_item_size = shape.instances * shape.degree * log2_ceil(p) as usize / 8;
    let params = Params::init(
        shape.degree,
        &YPIR_LATTICE.moduli,
        YPIR_LATTICE.error_width,
        1,
        p,
        Q2_BITS,
        4,
        t_exp_left,
        2,
        3,
        nu_1,
        1,
        shape.instances,
        db_item_size,
    );
    params.with_dim0(shape.blocks()).ok_or(Error::Invariant {
        what: "ypir: first-dimension rows do not match nu_1",
    })
}

/// The reference parameter set of YPIR+SP (`params_for_scenario_simplepir`): `p = 2^14`, `t_exp_left = 3`.
pub fn params_for_shape(shape: &YpirShape) -> Result<Params> {
    build_params(shape, PT_MODULUS, T_EXP_LEFT)
}

/// `params_for_scenario_simplepir(num_items, item_size_bits)` (`params.rs:122-139`): `rows = num_items` rounded up
/// to a multiple of `d`, `instances = ceil(item_bits / (d * 14))`.
pub fn shape_for_scenario_simplepir(
    num_items: usize,
    item_size_bits: usize,
    limits: &Limits,
) -> Result<YpirShape> {
    let rows = num_items.div_ceil(POLY_LEN) * POLY_LEN;
    let instances = item_size_bits.div_ceil(POLY_LEN * PT_BITS as usize).max(1);
    YpirShape::new(rows, instances, limits)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lattice_constants_are_the_reference() {
        assert_eq!(YPIR_LATTICE.modulus(), 66_974_689_739_603_969);
        // both primes are 1 mod 2d (NTT-friendly) and q = 1 mod p, the fact the additive modes rely on
        for m in YPIR_LATTICE.moduli {
            assert_eq!(m % (2 * POLY_LEN as u64), 1);
        }
        assert_eq!(YPIR_LATTICE.modulus() % PT_MODULUS, 1);
        // 6.4 sqrt(2 pi) to the digits the reference writes
        assert!(
            (YPIR_LATTICE.error_width - 6.4 * (2.0 * std::f64::consts::PI).sqrt()).abs() < 1e-6
        );
    }

    #[test]
    fn reference_params_match_the_paper() {
        let shape = YpirShape::new(2 * POLY_LEN, 1, &Limits::DEFAULT).unwrap();
        let params = params_for_shape(&shape).unwrap();
        assert_eq!(params.poly_len, 2048);
        assert_eq!(params.modulus_log2, 56);
        assert_eq!(params.t_exp_left, 3);
        assert_eq!(params.pt_modulus, 1 << 14);
        assert_eq!(q_prime_1(), 1 << 20);
        assert_eq!(q_prime_2(&params), 268_369_921);
        assert_eq!(params.dim0, 2);
        // Delta = floor(q / p), 2^41.89 (T2 report 4.1)
        assert_eq!(params.modulus / params.pt_modulus, 4_087_810_653_052);
    }

    #[test]
    fn shape_rejects_bad_input() {
        let l = Limits::DEFAULT;
        assert!(YpirShape::new(0, 1, &l).is_err());
        assert!(YpirShape::new(2047, 1, &l).is_err());
        assert!(YpirShape::new(2048, 0, &l).is_err());
        assert!(YpirShape::new(usize::MAX - 2047, 1, &l).is_err());
        assert!(YpirShape::new(2048, usize::MAX, &l).is_err());
        assert!(YpirShape::new(1 << 40, 4, &l).is_err());
        let small = Limits {
            max_buffer_words: 1000,
        };
        assert!(YpirShape::new(2048, 1, &small).is_err());
    }

    #[test]
    fn scenario_shape() {
        let l = Limits::DEFAULT;
        // 2^20 items of 256 B = 2048 bits: one instance (28 672 bits) and rows rounded up
        let s = shape_for_scenario_simplepir(1 << 20, 2048, &l).unwrap();
        assert_eq!((s.rows(), s.instances()), (1 << 20, 1));
        let s = shape_for_scenario_simplepir(5000, 28_673, &l).unwrap();
        assert_eq!((s.rows(), s.instances()), (6144, 2));
    }

    #[test]
    fn seeds() {
        assert_eq!(get_seed(0), [0u8; 32]);
        assert_eq!(get_seed(2), STATIC_SEED_2);
    }
}

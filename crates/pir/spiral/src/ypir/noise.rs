// PORTED-FROM: menonsamir/ypir src/noise_analysis.rs @ a73e550 (MIT, Copyright (c) 2024, Samir Menon)
// Changed: the ring pass of YPIR+SP. Ported: `tau_double`, `sigma_2_double`, `delta_double` (Theorem 3.3 of the paper,
// the "DoublePIR" second pass, which in SP is the only pass: the first pass is the SimplePIR product inside the
// ring ciphertext, `l2 = rows` terms), `YpirSchemeParams` (as `YpirSpSchemeParams`: only the `d2, l2, p2, s2, q2,
// q2_1_prime, q2_2_prime, t` fields), `z`, `delta_double`, `expected_outer_noise`, `measure_noise_width_squared`.
// Not ported: `tau_simple`, `sigma_2_simple`, `delta_simple`, `simplepir_correctness` and the LWE fields (`l1`, `d1`, `p1`,
// `s1`, `q1`, `q1_prime`; the first layer of standard YPIR), `Default` (a 64 GB database), the tests that build
// a client from the fork (`test_linear_accumulation_noise`, ignored upstream with a `todo!`). `from_params` takes the
// row count from the shape (`l2 = rows`), the reference takes `db_cols` of the second dimension. The measurement
// reads the decryption of `YpirClient` and centres the difference mod `q` (the reference's `diff.min(q - diff)`
// is wrong for a negative difference that wrapped); it is the same statistic otherwise. `gadget_base` (the digit
// the code uses, `2^get_bits_per`) is new, to compare with the analysis' `z = ceil(2^(ceil(log2 q) / t))`, which is not a
// power of two (here 2^18.67 against the code's 2^19). Formulas are the paper's as the code writes them (see the
// block comment kept below). Phase 2: `z()` is the CODE's digit (`2^get_bits_per`, 2^19 at `t = 3`), as the coordinator
// ruled; the reference's `z` is `z_as_coded()`. `from_ring` builds the parameters from `(d, t, p, rows)` with no `Params` object
// (the wrapper's `plan` allocates nothing).

use std::f64::consts::PI;

use crate::spiral::arith::rescale;
use crate::spiral::gadget::get_bits_per;
use crate::spiral::params::Params;
use crate::spiral::params::Q2_VALUES;
use crate::spiral::poly::PolyMatrixRaw;
use crate::ypir::params::{Q2_BITS, YPIR_LATTICE, q_prime_1, q_prime_2};

/*
    \taudouble &= \frac{\qtilde_{2, 2}}{2 p} - (\qtilde_{2, 2} \bmod p) - \frac{1}{2}
        \left( 2 + (\qtilde_{2, 2} \bmod p) + (\qtilde_{2, 2} / q_2)(q_2 \bmod p) \right) \\
    \sigmadouble^2 &\le (\qtilde_{2, 2} / \qtilde_{2, 1})^2 d_2 \sigma_2^2 / 4 +
        (\qtilde_{2, 2} / q_2)^2 (\sigma_2^2 / 4) (\ell_2 p^2 + (d_2^2 - 1)(t d_2 z^2) / 3)

    t = \lfloor \log_z q_2 \rfloor + 1
*/

pub fn tau_double(q_2: f64, qtilde_2_2: f64, p: f64) -> f64 {
    let term1 = qtilde_2_2 / (2.0 * p);
    let term2 = -(qtilde_2_2 % p);
    let term3 = -(1.0 / 2.0) * (2.0 + (qtilde_2_2 % p) + (qtilde_2_2 / q_2) * (q_2 % p)) / 2.0;

    term1 + term2 + term3
}

pub fn sigma_2_double(
    d_2: f64,
    q_2: f64,
    qtilde_2_2: f64,
    qtilde_2_1: f64,
    sigma_2: f64,
    p: f64,
    z: f64,
    l_2: f64,
) -> f64 {
    let t = (q_2.log2() / z.log2()).floor() + 1.0;
    let term1 = (qtilde_2_2 / qtilde_2_1).powi(2) * d_2 * sigma_2.powi(2) / 4.0;
    let term2 = (qtilde_2_2 / q_2).powi(2)
        * (sigma_2.powi(2) / 4.0)
        * (l_2 * p.powi(2) + (d_2.powi(2) - 1.0) * (t * d_2 * z.powi(2)) / 3.0);

    term1 + term2
}

/// `(delta, sigma^2)`: the failure probability bound `2 exp(-pi tau^2 / sigma^2)` and the subgaussian parameter.
pub fn delta_double(
    d_2: f64,
    q_2: f64,
    qtilde_2_2: f64,
    qtilde_2_1: f64,
    sigma_2: f64,
    p: f64,
    z: f64,
    l_2: f64,
) -> (f64, f64) {
    let tau = tau_double(q_2, qtilde_2_2, p);
    let sigma_2 = sigma_2_double(d_2, q_2, qtilde_2_2, qtilde_2_1, sigma_2, p, z, l_2);
    let delta = 2.0 * (-PI * tau.powi(2) / sigma_2).exp();
    (delta, sigma_2)
}

/// The parameters of the analysis, for one shape.
pub struct YpirSpSchemeParams {
    pub d2: f64,
    /// The number of terms of the first pass, `rho` (the second dimension `db_cols` in standard YPIR).
    pub l2: f64,
    pub p2: f64,
    pub s2: f64,
    pub q2: f64,
    pub q2_1_prime: f64,
    pub q2_2_prime: f64,
    pub t: f64,
    /// The gadget digit base of the code, `2^get_bits_per(ceil(log2 q), t)`.
    z_code: f64,
}

/// The allowance on the subgaussian parameter `sigma^2` that the plan's bound carries on top of the formula: the measured
/// noise of the packed response sits at 0.71 to 1.46 times the formula with the code's digit (the noise of the 33 key
/// polynomials is fixed within a query and the gadget digits have a non-zero mean, so one query's variance is not the
/// formula's average; `tests/ypir_noise.rs`, Y1 and Y2c runs), and the formula is a subgaussian parameter, not an upper
/// bound on the realised variance. The factor 2 is the study's gate G2 (`reports/Y2a-ypir-params.md`, section 1) and the
/// tolerance of the noise test. The Gaussian secret (P16) changes the measurement by +1.5 % only: its term, the rounding
/// of the first row to `q'_2` times `s`, is already modelled with a Gaussian secret (`d s^2 / 4` in
/// `sigma_2_double`), the key-switching term does not involve `s`.
pub const NOISE_MARGIN: f64 = 2.0;

/// The digit width in bits of the vendored gadget (`gadget::get_bits_per`) at `modulus_log2 = ceil(log2 q)` and `t`
/// digits: `floor(modulus_log2 / t) + 1`, one bit if `t = modulus_log2`.
pub fn gadget_bits(modulus_log2: u64, t: usize) -> usize {
    if t as u64 == modulus_log2 {
        1
    } else {
        (modulus_log2 / t as u64) as usize + 1
    }
}

impl YpirSpSchemeParams {
    pub fn from_params(params: &Params, rows: usize) -> Self {
        // Warning: the paper uses reversed reference to q_prime_1 and q_prime_2
        let q2_1_prime = q_prime_2(params) as f64;
        let q2_2_prime = q_prime_1() as f64;

        assert!(q2_1_prime >= q2_2_prime);

        Self {
            d2: params.poly_len as f64,
            l2: rows as f64,
            p2: params.pt_modulus as f64,
            s2: params.noise_width,
            q2: params.modulus as f64,
            q2_1_prime,
            q2_2_prime,
            t: params.t_exp_left as f64,
            z_code: Self::gadget_base(params),
        }
    }

    /// The same parameters from `(d, t, p, rows)` at the lattice constants, without building a `Params` (no table is
    /// allocated): the moduli, the error width and the reduced moduli are `YPIR_LATTICE`, `q_prime_1()` and
    /// `Q2_BITS`.
    pub fn from_ring(degree: usize, t_exp_left: usize, pt_modulus: u64, rows: usize) -> Self {
        let q = YPIR_LATTICE.modulus();
        let modulus_log2 = u64::from(u64::BITS - (q - 1).leading_zeros());
        Self {
            d2: degree as f64,
            l2: rows as f64,
            p2: pt_modulus as f64,
            s2: YPIR_LATTICE.error_width,
            q2: q as f64,
            q2_1_prime: Q2_VALUES[Q2_BITS as usize] as f64,
            q2_2_prime: q_prime_1() as f64,
            t: t_exp_left as f64,
            z_code: 2.0f64.powi(gadget_bits(modulus_log2, t_exp_left) as i32),
        }
    }

    /// The gadget decomposition base `z` the analysis uses: **the code's digit** `2^get_bits_per` (the coordinator's
    /// ruling; the reference's formula is [`YpirSpSchemeParams::z_as_coded`]).
    pub fn z(&self) -> f64 {
        self.z_code
    }

    /// The reference's `z`, as `noise_analysis.rs` computes it: `ceil(2^(ceil(log2 q) / t))`, 2^18.67 at `t = 3`
    /// (the code cuts digits of 2^19).
    pub fn z_as_coded(&self) -> f64 {
        2.0f64.powf(self.q2.log2().ceil() / self.t).ceil()
    }

    /// The digit base the vendored gadget uses: `2^(floor(ceil(log2 q) / t) + 1)` (`get_bits_per`).
    pub fn gadget_base(params: &Params) -> f64 {
        2.0f64.powi(get_bits_per(params, params.t_exp_left) as i32)
    }

    pub fn delta_double(&self) -> (f64, f64) {
        delta_double(
            self.d2,
            self.q2,
            self.q2_2_prime,
            self.q2_1_prime,
            self.s2,
            self.p2,
            self.z(),
            self.l2,
        )
    }

    /// `delta_double` with an explicit gadget base `z` and `t` digits (to compare the analysis' `z` with the
    /// code's digit).
    pub fn delta_double_with_gadget(&self, z: f64) -> (f64, f64) {
        delta_double(
            self.d2,
            self.q2,
            self.q2_2_prime,
            self.q2_1_prime,
            self.s2,
            self.p2,
            z,
            self.l2,
        )
    }

    pub fn delta(&self) -> f64 {
        self.delta_double().0
    }

    /// `log2 delta` of one coefficient, computed in the log domain (no underflow where `delta` is below `2^-1074`):
    /// `1 - pi tau^2 / (sigma^2 ln 2)` with the code's digit.
    pub fn log2_delta(&self) -> f64 {
        self.log2_delta_with(1.0)
    }

    /// [`YpirSpSchemeParams::log2_delta`] with `sigma^2` multiplied by [`NOISE_MARGIN`]: the bound of the plan.
    pub fn log2_delta_margin(&self) -> f64 {
        self.log2_delta_with(NOISE_MARGIN)
    }

    fn log2_delta_with(&self, margin: f64) -> f64 {
        let tau = tau_double(self.q2, self.q2_2_prime, self.p2);
        let sigma_2 = margin
            * sigma_2_double(
                self.d2,
                self.q2,
                self.q2_2_prime,
                self.q2_1_prime,
                self.s2,
                self.p2,
                self.z(),
                self.l2,
            );
        1.0 - PI * tau.powi(2) / (sigma_2 * std::f64::consts::LN_2)
    }

    /// The square of the subgaussian parameter for the outer ciphertext noise, in units of `q`.
    pub fn expected_outer_noise(&self) -> f64 {
        let (_, sigma_2) = self.delta_double();
        (self.q2 / self.q2_2_prime).powi(2) * sigma_2
    }
}

/// `2 pi` times the mean square of the noise of `ct` over `coeffs_to_measure` coefficients: `dec` the raw
/// decryption (mod `q`), `pt` the plaintext digits; the noise of coefficient `i` is `dec[i] - rescale(pt[i], p, q)`
/// centred mod `q` (`measure_noise_width_squared`). The subgaussian parameter squared of a Gaussian of standard
/// deviation `sigma` is `2 pi sigma^2`.
pub fn measure_noise_width_squared(
    params: &Params,
    dec_result: &PolyMatrixRaw,
    pt: &PolyMatrixRaw,
    coeffs_to_measure: usize,
) -> f64 {
    let m_i64 = params.modulus as i64;
    let mut total = 0f64;
    for i in 0..coeffs_to_measure {
        let decrypted_val = dec_result.data[i] as i64;
        let true_val = rescale(pt.data[i], params.pt_modulus, params.modulus) as i64;
        let diff = (decrypted_val - true_val).rem_euclid(m_i64);
        let diff_mod = diff.min(m_i64 - diff);
        total += (diff_mod as f64).powi(2);
    }
    let variance = total / params.poly_len as f64;

    // noise_standard_deviation * sqrt(2*pi) == subg_width
    // variance * 2*pi == subg_width^2
    variance * 2.0 * PI
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::spiral::poly::PolyMatrix;
    use crate::ypir::params::{PT_MODULUS, YpirShape, build_params, params_for_shape};
    use keyword_pir_core::Limits;

    fn analysis(rows: usize) -> (Params, YpirSpSchemeParams) {
        let shape = YpirShape::new(
            rows,
            1,
            &Limits {
                max_buffer_words: u64::MAX,
            },
        )
        .unwrap();
        let params = params_for_shape(&shape).unwrap();
        let a = YpirSpSchemeParams::from_params(&params, rows);
        (params, a)
    }

    #[test]
    fn analysis_gives_the_t2_figures_with_the_reference_digit() {
        // T2 report 4.2 (the reference's z = 2^18.67): tau = 31.5, sigma^2 = 25.5, log2 delta = -175.6 for any rho
        let (_p, a) = analysis(2048);
        let (delta, sigma2) = a.delta_double_with_gadget(a.z_as_coded());
        let tau = tau_double(a.q2, a.q2_2_prime, a.p2);
        assert!((tau - 31.5).abs() < 0.1, "tau {tau}");
        assert!((sigma2 - 25.5).abs() < 0.5, "sigma^2 {sigma2}");
        assert!(
            (delta.log2() - (-175.6)).abs() < 1.0,
            "log2 delta {}",
            delta.log2()
        );
        for rows in [2048 * 100, 1 << 25] {
            let (_, b) = analysis(rows);
            let d = b.delta_double_with_gadget(b.z_as_coded()).0;
            assert!((d.log2() - delta.log2()).abs() < 0.5);
        }
    }

    #[test]
    fn analysis_with_the_code_digit_is_the_default() {
        // the ruling: z is the code's 2^19, log2 delta = -113.6 at d = 2048, still far below the 2^-40 gate
        let (p, a) = analysis(2048);
        assert_eq!(a.z(), 524_288.0);
        assert_eq!(a.z(), YpirSpSchemeParams::gadget_base(&p));
        let d = a.delta().log2();
        assert!((d - (-113.6)).abs() < 0.5, "{d}");
        assert!(d < -40.0);
        assert!(a.expected_outer_noise() > a.delta_double_with_gadget(a.z_as_coded()).1);
    }

    #[test]
    fn log2_delta_matches_delta_and_does_not_underflow() {
        let a = YpirSpSchemeParams::from_ring(2048, 3, PT_MODULUS, 2048);
        assert!((a.log2_delta() - a.delta().log2()).abs() < 1e-6);
        // a tiny ring has a delta below f64's range: the log-domain value is finite
        let tiny = YpirSpSchemeParams::from_ring(128, 3, PT_MODULUS, 128);
        assert!(tiny.log2_delta().is_finite() && tiny.log2_delta() < -1000.0);
        assert_eq!(tiny.delta(), 0.0);
        // the margin form is the formula with twice the variance
        assert!(a.log2_delta_margin() > a.log2_delta());
        assert!((a.log2_delta_margin() - (-56.3)).abs() < 0.2);
    }

    #[test]
    fn the_plan_bound_at_the_design_workloads_is_below_the_gate() {
        // 10^6 cells: 256 B (W = 2048 bits) at c = 4, rho 18,432; 1024 B (W = 8192 bits) at c = 8, rho 36,864. The digits a
        // cell reads are ceil(W / 14) + 1; the bound is the margin form of one coefficient plus the union over them.
        for (rows, bits) in [(18_432usize, 2048u64), (36_864, 8192)] {
            let a = YpirSpSchemeParams::from_ring(2048, 3, PT_MODULUS, rows);
            let digits = (bits.div_ceil(14) + 1) as f64;
            let one = a.log2_delta_margin();
            assert!((one - (-56.3)).abs() < 0.2, "{one}");
            let cell = one + digits.log2();
            assert!(cell < -40.0, "rho {rows}: {cell}");
        }
    }

    #[test]
    fn from_ring_equals_from_params() {
        for (rows, t) in [(2048usize, 3usize), (16384, 3), (4096, 4), (2048, 5)] {
            let shape = YpirShape::new(
                rows,
                1,
                &Limits {
                    max_buffer_words: u64::MAX,
                },
            )
            .unwrap();
            let p = build_params(&shape, PT_MODULUS, t).unwrap();
            let a = YpirSpSchemeParams::from_params(&p, rows);
            let b = YpirSpSchemeParams::from_ring(2048, t, PT_MODULUS, rows);
            assert_eq!(a.delta_double(), b.delta_double());
            assert_eq!(a.z(), b.z());
        }
        // the gadget digit at every t equals the vendored one
        let shape = YpirShape::new(2048, 1, &Limits::DEFAULT).unwrap();
        for t in 1..=56usize {
            let p = build_params(&shape, PT_MODULUS, t).unwrap();
            assert_eq!(
                gadget_bits(p.modulus_log2, t),
                crate::spiral::gadget::get_bits_per(&p, t)
            );
        }
    }

    #[test]
    fn standard_ypir_p_2_15_matches_the_paper() {
        // the paper's 2^-40 for p = 2^15 (T2 4.2: -41.8), with the reference's z
        let (_p, mut a) = analysis(2048);
        a.p2 = 32768.0;
        let d = a.delta_double_with_gadget(a.z_as_coded()).0.log2();
        assert!((d - (-41.8)).abs() < 1.0, "{d}");
    }

    #[test]
    fn gadget_base_is_the_code_digit() {
        let (p, a) = analysis(2048);
        assert_eq!(YpirSpSchemeParams::gadget_base(&p), 524_288.0);
        // the reference's z is 2^18.67, not the code's 2^19
        assert!((a.z_as_coded().log2() - 56.0 / 3.0).abs() < 1e-3);
        // the code's digit makes the bound weaker, not by orders of magnitude
        let with_code = a.delta().log2();
        assert!(with_code < -40.0);
        assert!(with_code > a.delta_double_with_gadget(a.z_as_coded()).0.log2());
    }

    #[test]
    fn measure_noise_is_centred() {
        let (p, _a) = analysis(2048);
        let mut dec = PolyMatrixRaw::zero(&p, 1, 1);
        let pt = PolyMatrixRaw::zero(&p, 1, 1);
        // noise -3 wraps to q - 3
        dec.data[0] = p.modulus - 3;
        let w = measure_noise_width_squared(&p, &dec, &pt, 1);
        assert!((w - 9.0 * 2.0 * PI / 2048.0).abs() < 1e-9);
    }
}

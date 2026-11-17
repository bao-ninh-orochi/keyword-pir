//! YPIR+SP noise against the analysis (Theorem 3.3 as `noise_analysis.rs` writes it, `ypir::noise`): the measured
//! noise of the packed, modulus-switched ciphertext as the client recovers it, over many coefficient decryptions,
//! with the number of decode failures. Every coefficient of a response ciphertext is one decryption (the analysis'
//! `delta` is a per-coefficient failure probability), so one query at `c` instances gives `2048 c` of them.

mod ypir_common;

use keyword_pir_spiral::ypir::modswitch;
use keyword_pir_spiral::ypir::noise::{YpirSpSchemeParams, measure_noise_width_squared};
use keyword_pir_spiral::ypir::params::{PT_MODULUS, q_prime_1, q_prime_2};
use ypir_common::{query_once, random_server, rng};

use keyword_pir_core::rand_core::Rng;
use keyword_pir_spiral::spiral::poly::{PolyMatrix, PolyMatrixRaw};

struct Measured {
    /// Mean over ciphertexts of `2 pi * mean square noise` (in `q` units), the analysis' subgaussian parameter.
    mean: f64,
    max: f64,
    /// The analysis as `noise_analysis.rs` computes it (`z = ceil(2^(ceil(log2 q) / t))`, 2^18.67 here).
    expected: f64,
    /// The same formula with the digit base the code uses (`2^19`, `get_bits_per`).
    expected_code_digit: f64,
    decryptions: usize,
    failures: usize,
}

fn measure(rows: usize, instances: usize, p: u64, queries: usize, seed: u64) -> Measured {
    let (server, params) = random_server(rows, instances, p, seed);
    let offline = server.perform_offline_precomputation_simplepir().unwrap();
    let mut r = rng(seed + 1);
    let (mut sum, mut max, mut n) = (0f64, 0f64, 0usize);
    let (mut decryptions, mut failures) = (0usize, 0usize);
    for qn in 0..queries {
        let idx = (r.next_u64() % rows as u64) as usize;
        let (decoded, response, client) =
            query_once(&server, &offline, idx, seed * 1000 + qn as u64);
        let row = server.get_row(idx);
        for (i, ct_bytes) in response.iter().enumerate() {
            let ct =
                modswitch::recover(&params, q_prime_1(), q_prime_2(&params), ct_bytes).unwrap();
            let dec = client.decrypt_matrix_reg(&ct.ntt()).raw();
            let mut pt = PolyMatrixRaw::zero(&params, 1, 1);
            for z in 0..2048 {
                pt.data[z] = u64::from(row[i * 2048 + z]);
            }
            let s2 = measure_noise_width_squared(&params, &dec, &pt, 2048);
            sum += s2;
            max = max.max(s2);
            n += 1;
        }
        decryptions += decoded.len();
        failures += decoded
            .iter()
            .zip(&row)
            .filter(|(a, b)| **a != u64::from(**b))
            .count();
    }
    let a = YpirSpSchemeParams::from_params(&params, rows);
    let expected_code_digit = a.expected_outer_noise();
    let (_, sigma2) = a.delta_double_with_gadget(a.z_as_coded());
    let expected_reference = (a.q2 / a.q2_2_prime).powi(2) * sigma2;
    Measured {
        mean: sum / n as f64,
        max,
        expected: expected_reference,
        expected_code_digit,
        decryptions,
        failures,
    }
}

fn report(name: &str, m: &Measured) {
    println!(
        "{name}: {} decryptions, {} failures; measured s'^2 mean 2^{:.2} max 2^{:.2}; analysis (as coded) 2^{:.2}, ratio {:.3}; analysis with the code's digit 2^{:.2}, ratio {:.3}",
        m.decryptions,
        m.failures,
        m.mean.log2(),
        m.max.log2(),
        m.expected.log2(),
        m.mean / m.expected,
        m.expected_code_digit.log2(),
        m.mean / m.expected_code_digit
    );
}

/// The measured noise is the analysis with the code's digit base, within the spread of a few keys. The analysis as
/// the reference writes it uses `z = 2^18.67` where the code cuts the modulus into digits of `2^19`; the dominant
/// key-switching term scales with `z^2`, so the measurement sits about 1.5 times above the formula as coded and
/// about 0.9 times the formula with the code's digit. Per-query means spread by a factor of about 2 (the key noise
/// is fixed within a query and the digits have a non-zero mean), so the tolerance is 2 on the mean of a few
/// queries and 0.25 below; no decode failure is allowed (the failure bound `delta` is 2^-175).
fn assert_noise_matches_the_analysis(m: &Measured) {
    assert!(
        m.mean <= 2.0 * m.expected_code_digit,
        "mean {} above 2 x analysis {}",
        m.mean,
        m.expected_code_digit
    );
    assert!(
        m.mean >= 0.25 * m.expected_code_digit,
        "mean {} below 0.25 x analysis {}: the analysis is loose by more than 4x",
        m.mean,
        m.expected_code_digit
    );
}

#[test]
fn noise_at_rho_2048_matches_the_analysis() {
    let m = measure(2048, 1, PT_MODULUS, 12, 21);
    report("rho 2048, c 1", &m);
    assert!(m.decryptions >= 1000);
    assert_eq!(m.failures, 0);
    assert_noise_matches_the_analysis(&m);
}

#[test]
fn noise_at_rho_16384_two_instances_matches_the_analysis() {
    let m = measure(8 * 2048, 2, PT_MODULUS, 3, 22);
    report("rho 16384, c 2", &m);
    assert!(m.decryptions >= 1000);
    assert_eq!(m.failures, 0);
    assert_noise_matches_the_analysis(&m);
}

#[test]
fn p_2_15_stress_only_the_rms_is_checked() {
    // the standard-YPIR plaintext modulus: the analysis gives delta = 2^-41.8 (T2 4.2), so failures are not asserted
    // beyond a handful; the point is that the formula is not off by orders of magnitude (same pipeline, p = 2^15)
    let m = measure(2048, 1, 1 << 15, 12, 23);
    report("p 2^15, rho 2048, c 1", &m);
    assert_noise_matches_the_analysis(&m);
    assert!(m.failures <= 2);
}

#[test]
#[ignore = "heavy: 1000 full queries at rho = 2048, about 2 minutes; the default tests run 12 and 3 queries"]
fn noise_1000_queries_rho_2048() {
    let m = measure(2048, 1, PT_MODULUS, 1000, 31);
    report("1000 queries, rho 2048, c 1", &m);
    assert_eq!(m.failures, 0);
    assert_noise_matches_the_analysis(&m);
}

#[test]
#[ignore = "heavy: rho = 2^17 needs a 512 MB database and a hint of 64 x 2048 NTT products per column; run alone"]
fn noise_at_rho_2_17() {
    let m = measure(1 << 17, 1, PT_MODULUS, 10, 32);
    report("rho 2^17, c 1", &m);
    assert_eq!(m.failures, 0);
    assert_noise_matches_the_analysis(&m);
}

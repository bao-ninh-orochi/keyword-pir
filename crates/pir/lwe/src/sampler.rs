// PORTED-FROM: LanePIR crates/lanepir-lwe/src/sampler.rs @ 13b6a5a4cc3f17970893baf998638be9bd0509ad (Apache-2.0)
// Changed: rand 0.10 renames only. `use rand::{RngCore, SeedableRng}` becomes
// `use rand_core::{Rng, SeedableRng}` (`next_u32`/`next_u64` need `Rng` in scope),
// `rand::CryptoRng` becomes `rand_core::CryptoRng`, the tests import `rand_core::SeedableRng`.
// A doc line about the env var is dropped. `Seed` is the crate-private `[u8; 32]` alias of `params.rs`. The keystream and the three
// sampling laws are unchanged (the hint digests of the golden test pin them).

// PORTED-FROM: IKPIR crates/ikpir-common/src/backend/frodo/sampler.rs @ fcfb2b5 (Apache-2.0)
// PORTED-FROM: IKPIR crates/ikpir-common/src/backend/simple/sampler.rs @ fcfb2b5 (Apache-2.0)
// Changed: `sample_a`/`sample_a_parallel` from both files are deduplicated into
// `sample_public_matrix`/`sample_public_matrix_parallel_with_threads`; the latter takes an
// explicit thread count instead of reading `IKPIR_SETUP_THREADS` itself. The 32-byte
// `crate::params::Seed` goes straight into `ChaCha20Rng::from_seed` (IKPIR zero-padded a
// 16-byte seed to 32 bytes first). Every sampler is bound on `R: rand_core::CryptoRng + ?Sized`
// instead of `RngCore`. `sample_ternary_into`, `sample_uniform_zq_into`, and
// `sample_discrete_gaussian_into` (plus its `uniform_unit` helper) are otherwise verbatim.
// Review round 2026-11-12: `sample_ternary_into` maps a draw to 0, 1, -1 by arithmetic instead of a
// `match`, and the Gaussian sign is applied without a branch; both emit the same stream (a test
// keeps the old `match` as reference). The docs state which sampler is constant-time.

//! Public-matrix expansion and the secret/error samplers, ported from
//! IKPIR (see `NOTICE`).
//!
//! # Purpose
//!
//! Four deterministic-or-caller-seeded primitives every LA-PIR operation
//! is built from: [`sample_public_matrix`] (and its bit-identical
//! [`sample_public_matrix_parallel_with_threads`] twin) expand the public
//! LWE matrix `A` from a 32-byte seed; [`sample_ternary_into`],
//! [`sample_uniform_zq_into`], and [`sample_discrete_gaussian_into`] fill
//! a secret or error buffer from a caller-supplied cryptographic RNG.
//!
//! # Design / architecture
//!
//! - `sample_public_matrix` is keyed by the public seed: same seed and
//!   same `(rows, lwe_dim)` always produce byte-identical output. Unlike
//!   IKPIR (16-byte seed, zero-padded to ChaCha20's 32-byte seed), this
//!   crate's [`crate::params::Seed`] is already 32 bytes and goes
//!   straight into `ChaCha20Rng::from_seed`.
//! - `sample_public_matrix_parallel_with_threads` is `ChaCha20Rng`'s
//!   seekability applied directly: worker `t`, owning output words
//!   `[o, o + len)`, seeds an RNG from the same seed, calls
//!   `set_word_pos(o)`, and fills its slice — reproducing exactly the
//!   words the sequential expansion would have written there.
//! - `sample_ternary_into` pulls 2 bits per sample and rejects `0b11`, so
//!   the three remaining outcomes are equiprobable (~25% of PRG bandwidth
//!   wasted, cheap next to the downstream matvec).
//! - `sample_discrete_gaussian_into` is a weight-table rejection sampler
//!   for the true discrete Gaussian `D_σ` (`P(X = x) ∝ exp(−x²/(2σ²))`),
//!   modeled on the canonical SimplePIR reference (`ahenzinger/simplepir`,
//!   `pir/gauss.go`), generalized to a runtime `σ`.
//! - Every sampler is bound on `R: rand_core::CryptoRng + ?Sized` (not merely
//!   `RngCore`): the security argument (Fig. `fig:lwe` of the CSF paper)
//!   needs the secret and error to come from an unpredictable source, and
//!   the bound documents that requirement at every call site rather than
//!   only in prose.
//!
//! # Related files
//!
//! `params.rs` (`Seed`), `scheme.rs` (`LweScheme::sample_secret`/
//! `sample_error` forward here), `matrix.rs` (`expand_public_matrix*`),
//! `parallel.rs` (the fan-out `sample_public_matrix_parallel_with_threads`
//! uses).

use rand_chacha::ChaCha20Rng;
use rand_core::{Rng, SeedableRng};

use crate::parallel;
use crate::params::Seed;

/// Sample the public matrix `Aᵀ` in row-major shape `(rows × lwe_dim)`.
///
/// # Arguments
///
/// - `seed`    — 32-byte public seed.
/// - `rows`    — number of rows (`ρ`).
/// - `lwe_dim` — LWE dimension `n`.
///
/// # Constraints
///
/// `rows · lwe_dim` must fit in `usize`; callers (`matrix.rs`) check the
/// product against `Limits` before calling this.
///
/// # Returns
///
/// `Vec<u32>` of length `rows · lwe_dim`, successive `ChaCha20(seed)`
/// outputs. Determinism: the same `(seed, rows, lwe_dim)` always produces
/// byte-identical output.
///
/// # Complexity
///
/// `Θ(rows · lwe_dim)` ChaCha20 outputs.
pub(crate) fn sample_public_matrix(seed: &Seed, rows: u32, lwe_dim: u32) -> Vec<u32> {
    // Internal invariant, not a caller-triggerable error: `matrix::expand_public_matrix*`
    // always calls `check_matrix_dims` first, which caps `lwe_dim <= MAX_LWE_DIM` and checks
    // `rows * lwe_dim` against `Limits`. It is also structurally unreachable on every 64-bit
    // target this workspace ships for: `u32::MAX as usize * u32::MAX as usize` is still below
    // `u64::MAX`, so the product below can never actually overflow `usize` regardless of the
    // caller. `saturating_mul` therefore never saturates in practice; it is the non-panicking
    // fallback the crate's error conventions ask internal invariants to have.
    debug_assert!(
        (rows as usize).checked_mul(lwe_dim as usize).is_some(),
        "public matrix dimensions overflow usize"
    );
    let len = (rows as usize).saturating_mul(lwe_dim as usize);
    let mut rng = ChaCha20Rng::from_seed(*seed);
    let mut out = vec![0u32; len];
    for cell in &mut out {
        *cell = rng.next_u32();
    }
    out
}

/// Multi-threaded twin of [`sample_public_matrix`] — **bit-identical
/// output** — fanned out across an explicit worker count so tests can
/// force the parallel path regardless of the machine.
///
/// Falls back to [`sample_public_matrix`] when `threads <= 1` or the
/// output is smaller than [`parallel::PAR_MIN_WORDS`].
///
/// # Complexity
///
/// Same `Θ(rows · lwe_dim)` ChaCha20 words as [`sample_public_matrix`],
/// spread over `threads` workers.
pub(crate) fn sample_public_matrix_parallel_with_threads(
    seed: &Seed,
    rows: u32,
    lwe_dim: u32,
    threads: usize,
) -> Vec<u32> {
    // See `sample_public_matrix`'s identical comment: unreachable through any validated
    // caller, and structurally impossible to overflow `usize` on a 64-bit target regardless.
    debug_assert!(
        (rows as usize).checked_mul(lwe_dim as usize).is_some(),
        "public matrix dimensions overflow usize"
    );
    let len = (rows as usize).saturating_mul(lwe_dim as usize);
    if threads <= 1 || len < parallel::PAR_MIN_WORDS {
        return sample_public_matrix(seed, rows, lwe_dim);
    }

    let mut out = vec![0u32; len];
    let chunk = parallel::balanced_chunk_len(len, parallel::CHACHA_BUFFER_WORDS, threads);
    parallel::par_chunks_mut(&mut out, chunk, |offset, part| {
        let mut rng = ChaCha20Rng::from_seed(*seed);
        rng.set_word_pos(offset as u128);
        for cell in part {
            *cell = rng.next_u32();
        }
    });
    out
}

/// Fill `dst` with uniform ternary `{−1, 0, +1}` samples (FrodoPIR's
/// secret and error distribution).
///
/// # Arguments
///
/// - `rng` — any `CryptoRng`; the caller controls determinism by passing
///   a seeded RNG.
/// - `dst` — output buffer; entries are `0`, `1`, or `u32::MAX` (`−1` via
///   `u32` wraparound, so the matvec accumulator's arithmetic works in
///   `Z_{2^32}` without sign-extension).
///
/// # Constant time
///
/// The mapping of a draw to `0, 1, −1` has no branch and no table lookup on the value. What
/// remains data-dependent is the rejection of `0b11` (how many words are consumed), which is
/// independent of the accepted values.
///
/// # Complexity
///
/// Expected `O(dst.len() · 8/3 bits)` PRG output.
pub(crate) fn sample_ternary_into<R: rand_core::CryptoRng + ?Sized>(rng: &mut R, dst: &mut [u32]) {
    let mut idx = 0;
    while idx < dst.len() {
        let mut word = rng.next_u32();
        for _ in 0..16 {
            if idx == dst.len() {
                return;
            }
            // Branch-free on the secret value (F-SEC-05): `v` in 0..=2 maps to 0, 1, -1 mod 2^32
            // by arithmetic and is always written; the write is kept (`idx` advances) iff
            // `v != 0b11`, so a rejected draw is overwritten by the next one. Same output stream as
            // the original `match` (0 -> 0, 1 -> 1, 2 -> u32::MAX, 3 rejected).
            let v = word & 0b11;
            dst[idx] = (v & 1).wrapping_sub(v >> 1);
            idx += usize::from(v != 0b11);
            word >>= 2;
        }
    }
}

/// Fill `dst` with uniform `Z_q` samples (`q = 2³²`; SimplePIR's secret
/// distribution).
///
/// `next_u32` is already uniform over `0..=2³²−1`, so no rejection is
/// needed.
///
/// # Complexity
///
/// `O(dst.len())` PRG outputs.
pub(crate) fn sample_uniform_zq_into<R: rand_core::CryptoRng + ?Sized>(
    rng: &mut R,
    dst: &mut [u32],
) {
    for cell in dst.iter_mut() {
        *cell = rng.next_u32();
    }
}

/// Fill `dst` with true discrete-Gaussian samples `D_σ` over `ℤ`,
/// `P(X = x) ∝ exp(−x²/(2σ²))`, encoded as two's-complement `u32`
/// (SimplePIR's error distribution, Fig. `fig:lwe` of the CSF paper).
///
/// # Algorithm
///
/// A table rejection sampler modeled on the canonical SimplePIR reference
/// (`ahenzinger/simplepir`, `pir/gauss.go`). The support is cut to
/// `x ∈ [−t, t]` with tail cut `t = ⌈20σ⌉` (truncated mass below
/// `e^{−t²/(2σ²)} ≈ e^{−200}` at `σ = 6.4`, negligible against any
/// per-cell decode budget this workspace targets). An acceptance-weight
/// table `w` is built once per call: `w[0] = 1/2` and
/// `w[x] = exp(−x²/(2σ²))` for `1 ≤ x ≤ t` (the halved `w[0]` compensates
/// for `+0` and `−0` collapsing to the single value `0`). Each output
/// draws an unbiased magnitude `x ← Uniform{0, …, t}` (rejection sampling
/// on `next_u64`, never plain modulo) and `y ← Uniform[0, 1)`, accepting
/// `x` iff `y < w[x]`; the accepted magnitude is then negated with
/// probability `1/2`.
///
/// # Constant time
///
/// **Not constant-time.** The sign is applied without a branch, but the acceptance test indexes
/// `weights[candidate]` with the candidate magnitude and branches on the outcome, so a co-located
/// attacker with cache or branch-predictor probes can learn the error coefficients. The trial
/// count is independent of the accepted value, so remote timing of a whole query reveals nothing.
/// A constant-time CDT sampler would change the RNG stream and so every pinned known answer; it is
/// not done here (F-SEC-05).
///
/// # Complexity
///
/// Expected `≈ (t + 1) / (σ√(π/2)) ≈ 16` accept/reject iterations per
/// sample at `σ = 6.4`.
pub(crate) fn sample_discrete_gaussian_into<R: rand_core::CryptoRng + ?Sized>(
    rng: &mut R,
    sigma: f64,
    dst: &mut [u32],
) {
    debug_assert!(sigma > 0.0 && sigma.is_finite());
    if dst.is_empty() {
        return;
    }

    let t = (20.0 * sigma).ceil() as usize;
    let two_sigma_sq = 2.0 * sigma * sigma;
    let mut weights = Vec::with_capacity(t + 1);
    weights.push(0.5);
    weights.extend((1..=t).map(|x| (-((x * x) as f64) / two_sigma_sq).exp()));

    // Unbiased magnitude draw m <- Uniform{0, ..., t}: `next_u64() % base`
    // alone is biased whenever `base` does not divide 2^64, so instead
    // reject draws >= zone, the largest multiple of `base` that fits in a
    // u64 -- the remaining range is then an exact multiple of `base`, so
    // `% base` is exactly uniform over it.
    let base = (t as u64) + 1;
    let zone = u64::MAX - (u64::MAX % base);

    for cell in dst.iter_mut() {
        let magnitude = loop {
            let candidate = loop {
                let u = rng.next_u64();
                if u < zone {
                    break (u % base) as usize;
                }
            };
            let y = uniform_unit(rng);
            if y < weights[candidate] {
                break candidate;
            }
        };
        // Branch-free sign: `(m ^ -s) + s` is `-m` for `s = 1` and `m` for `s = 0`, in two's
        // complement `u32` (identical output to the former `if negate`).
        let sign = (rng.next_u64() & 1) as u32;
        *cell = (magnitude as u32 ^ sign.wrapping_neg()).wrapping_add(sign);
    }
}

/// Draw a uniform `[0, 1)` double from `rng`, using the high 53 bits of
/// one `next_u64` for full mantissa precision.
#[inline]
fn uniform_unit<R: rand_core::CryptoRng + ?Sized>(rng: &mut R) -> f64 {
    let u = rng.next_u64() >> 11; // 53 bits
    (u as f64) * (1.0_f64 / ((1u64 << 53) as f64))
}

#[cfg(test)]
mod tests {
    use super::*;
    use rand_core::SeedableRng;

    const LWE_DIM: u32 = 1275;

    #[test]
    fn sample_public_matrix_determinism() {
        let seed = [0x42u8; 32];
        let a1 = sample_public_matrix(&seed, 4, LWE_DIM);
        let a2 = sample_public_matrix(&seed, 4, LWE_DIM);
        assert_eq!(a1, a2);
    }

    #[test]
    fn sample_public_matrix_distinctness() {
        let seed1 = [0x11u8; 32];
        let seed2 = [0x22u8; 32];
        let a1 = sample_public_matrix(&seed1, 4, LWE_DIM);
        let a2 = sample_public_matrix(&seed2, 4, LWE_DIM);
        let differ = a1.iter().zip(a2.iter()).filter(|(x, y)| x != y).count();
        assert!(
            differ * 100 >= a1.len() * 99,
            "fewer than 99% cells differ: {differ}/{}",
            a1.len()
        );
    }

    #[test]
    fn sample_public_matrix_shape() {
        let seed = [0u8; 32];
        let a = sample_public_matrix(&seed, 4, LWE_DIM);
        assert_eq!(a.len(), (4 * LWE_DIM) as usize);
    }

    /// The parallel path is byte-identical to the reference. Shaped above
    /// `parallel::PAR_MIN_WORDS` so the fan-out actually runs.
    #[test]
    fn sample_public_matrix_parallel_matches_sequential() {
        let seed = [0x5Au8; 32];
        let n_rows = 256u32;
        assert!(
            (n_rows as usize) * (LWE_DIM as usize) >= parallel::PAR_MIN_WORDS,
            "test shape must exceed the parallel threshold"
        );
        assert_eq!(
            sample_public_matrix_parallel_with_threads(&seed, n_rows, LWE_DIM, 4),
            sample_public_matrix(&seed, n_rows, LWE_DIM)
        );
    }

    /// Below `threads <= 1` or the size threshold, the parallel entry
    /// point degrades to the reference schedule but still matches it.
    #[test]
    fn sample_public_matrix_parallel_falls_back_below_threshold() {
        let seed = [0x5Bu8; 32];
        assert_eq!(
            sample_public_matrix_parallel_with_threads(&seed, 2, 8, 4),
            sample_public_matrix(&seed, 2, 8)
        );
        assert_eq!(
            sample_public_matrix_parallel_with_threads(&seed, 256, LWE_DIM, 1),
            sample_public_matrix(&seed, 256, LWE_DIM)
        );
    }

    /// Pins the primitive `sample_public_matrix_parallel_with_threads`
    /// rests on: a fresh RNG seeked to word `o` emits exactly the words
    /// the sequential stream has at `o`, for chunk lengths on and off the
    /// 64-word buffer edge, and for a chunk longer than the whole output.
    #[test]
    fn chacha_seek_reproduces_stream_at_every_chunking() {
        let seed = [0xC3u8; 32];
        let expected = sample_public_matrix(&seed, 8, 512);
        for chunk in [1usize, 15, 16, 63, 64, 100, 4096, 9000] {
            let mut got = vec![0u32; expected.len()];
            for (i, part) in got.chunks_mut(chunk).enumerate() {
                let mut rng = ChaCha20Rng::from_seed(seed);
                rng.set_word_pos((i * chunk) as u128);
                for cell in part {
                    *cell = rng.next_u32();
                }
            }
            assert_eq!(got, expected, "chunk={chunk}");
        }
    }

    #[test]
    fn ternary_distribution() {
        let n: usize = 100_000;
        let mut rng = ChaCha20Rng::from_seed([0xABu8; 32]);
        let mut dst = vec![0u32; n];
        sample_ternary_into(&mut rng, &mut dst);

        let count_zero = dst.iter().filter(|&&x| x == 0).count();
        let count_one = dst.iter().filter(|&&x| x == 1).count();
        let count_neg = dst.iter().filter(|&&x| x == u32::MAX).count();

        let sigma = ((2.0 * n as f64) / 9.0).sqrt();
        let lo = 5.0f64.mul_add(-sigma, n as f64 / 3.0) as usize;
        let hi = 5.0f64.mul_add(sigma, n as f64 / 3.0) as usize;

        assert!(
            (lo..=hi).contains(&count_zero),
            "zero count {count_zero} out of [{lo}, {hi}]"
        );
        assert!(
            (lo..=hi).contains(&count_one),
            "one count {count_one} out of [{lo}, {hi}]"
        );
        assert!(
            (lo..=hi).contains(&count_neg),
            "neg count {count_neg} out of [{lo}, {hi}]"
        );
    }

    #[test]
    fn ternary_determinism() {
        let mut rng1 = ChaCha20Rng::from_seed([0x77u8; 32]);
        let mut rng2 = ChaCha20Rng::from_seed([0x77u8; 32]);
        let mut dst1 = vec![0u32; LWE_DIM as usize];
        let mut dst2 = vec![0u32; LWE_DIM as usize];
        sample_ternary_into(&mut rng1, &mut dst1);
        sample_ternary_into(&mut rng2, &mut dst2);
        assert_eq!(dst1, dst2);
    }

    #[test]
    fn ternary_support() {
        let mut rng = ChaCha20Rng::from_seed([0x55u8; 32]);
        let mut dst = vec![0u32; LWE_DIM as usize];
        sample_ternary_into(&mut rng, &mut dst);
        for &v in &dst {
            assert!(
                v == 0 || v == 1 || v == u32::MAX,
                "unexpected ternary value: {v}"
            );
        }
    }

    #[test]
    fn uniform_zq_determinism() {
        let mut rng1 = ChaCha20Rng::from_seed([0x77u8; 32]);
        let mut rng2 = ChaCha20Rng::from_seed([0x77u8; 32]);
        let mut dst1 = vec![0u32; LWE_DIM as usize];
        let mut dst2 = vec![0u32; LWE_DIM as usize];
        sample_uniform_zq_into(&mut rng1, &mut dst1);
        sample_uniform_zq_into(&mut rng2, &mut dst2);
        assert_eq!(dst1, dst2);
    }

    #[test]
    fn uniform_zq_mean() {
        let n = 50_000usize;
        let mut rng = ChaCha20Rng::from_seed([0xABu8; 32]);
        let mut dst = vec![0u32; n];
        sample_uniform_zq_into(&mut rng, &mut dst);
        let mean: f64 = dst.iter().map(|&x| f64::from(x)).sum::<f64>() / n as f64;
        let expected = (1u64 << 31) as f64;
        let sigma_mean = (1u64 << 32) as f64 / 12.0_f64.sqrt() / (n as f64).sqrt();
        assert!(
            (mean - expected).abs() < 5.0 * sigma_mean,
            "uniform Z_q mean = {mean}, expected ~= {expected} (+/-{:.0})",
            5.0 * sigma_mean
        );
    }

    #[test]
    fn gaussian_first_two_moments() {
        let sigma = 6.4_f64;
        let n = 20_000usize;
        let mut rng = ChaCha20Rng::from_seed([0xCDu8; 32]);
        let mut dst = vec![0u32; n];
        sample_discrete_gaussian_into(&mut rng, sigma, &mut dst);

        let signed: Vec<f64> = dst.iter().map(|&x| f64::from(x as i32)).collect();
        let mean: f64 = signed.iter().sum::<f64>() / n as f64;
        let var: f64 = signed.iter().map(|&x| (x - mean).powi(2)).sum::<f64>() / n as f64;

        let sigma_mean = sigma / (n as f64).sqrt();
        assert!(
            mean.abs() < 5.0 * sigma_mean,
            "gaussian mean = {mean}, expected ~= 0 (+/-{:.3})",
            5.0 * sigma_mean
        );

        let var_std = sigma * sigma * (2.0 / n as f64).sqrt();
        let expected_var = sigma * sigma;
        assert!(
            (var - expected_var).abs() < 5.0 * var_std,
            "gaussian variance = {var}, expected ~= {expected_var} (+/-{:.3})",
            5.0 * var_std
        );
    }

    #[test]
    fn gaussian_support_is_bounded() {
        let sigma = 6.4_f64;
        let t = (20.0 * sigma).ceil() as i32; // 128
        let mut rng = ChaCha20Rng::from_seed([0x11u8; 32]);
        let mut dst = vec![0u32; 50_000];
        sample_discrete_gaussian_into(&mut rng, sigma, &mut dst);

        let mut max_abs = 0i32;
        for &raw in &dst {
            let x = raw as i32;
            assert!(x.abs() <= t, "sample {x} exceeds tail cut t={t}");
            max_abs = max_abs.max(x.abs());
        }
        assert!(
            f64::from(max_abs) > 3.0 * sigma,
            "max |x| = {max_abs} never exceeded 3*sigma = {}",
            3.0 * sigma
        );
    }

    #[test]
    fn gaussian_determinism() {
        let sigma = 6.4_f64;
        let n = 2_000usize;

        let seed_a = [0x33u8; 32];
        let mut rng_a1 = ChaCha20Rng::from_seed(seed_a);
        let mut rng_a2 = ChaCha20Rng::from_seed(seed_a);
        let mut dst_a1 = vec![0u32; n];
        let mut dst_a2 = vec![0u32; n];
        sample_discrete_gaussian_into(&mut rng_a1, sigma, &mut dst_a1);
        sample_discrete_gaussian_into(&mut rng_a2, sigma, &mut dst_a2);
        assert_eq!(dst_a1, dst_a2, "same seed must give identical output");

        let seed_b = [0x44u8; 32];
        let mut rng_b = ChaCha20Rng::from_seed(seed_b);
        let mut dst_b = vec![0u32; n];
        sample_discrete_gaussian_into(&mut rng_b, sigma, &mut dst_b);
        assert_ne!(
            dst_a1, dst_b,
            "different seeds must (overwhelmingly likely) differ"
        );
    }

    /// Goodness-of-fit against the target law `D_σ`: the weight table's
    /// log-ratio shape, `+x`/`−x` symmetry, the first two moments, and
    /// `P(0)` against the exact (tail-cut) normalizer, each at a 6-SE
    /// bound (per-seed failure probability ~1e-9, so a correct sampler
    /// keeps passing once it passes once).
    #[test]
    fn gaussian_matches_discrete_gaussian_law() {
        let sigma = 6.4_f64;
        let t = (20.0 * sigma).ceil() as i64; // 128

        let n = 200_000usize;
        let mut rng = ChaCha20Rng::from_seed([0x55u8; 32]);
        let mut dst = vec![0u32; n];
        sample_discrete_gaussian_into(&mut rng, sigma, &mut dst);

        let idx = |x: i64| (x + t) as usize;
        let mut counts = vec![0u64; (2 * t + 1) as usize];
        let mut sum = 0.0f64;
        let mut sum_sq = 0.0f64;
        for &raw in &dst {
            let x = i64::from(raw as i32);
            counts[idx(x)] += 1;
            sum += x as f64;
            sum_sq += (x as f64) * (x as f64);
        }
        let c = |x: i64| counts[idx(x)] as f64;

        let bound = (2.0 * sigma) as i64; // 12
        for x in 1..=bound {
            let expected = -((x * x) as f64) / (2.0 * sigma * sigma);
            let observed_pos = (c(x) / c(0)).ln();
            let observed_neg = (c(-x) / c(0)).ln();
            assert!(
                (observed_pos - expected).abs() <= 0.15,
                "x={x}: ln(c[x]/c[0])={observed_pos} vs expected {expected}"
            );
            assert!(
                (observed_neg - expected).abs() <= 0.15,
                "x=-{x}: ln(c[-x]/c[0])={observed_neg} vs expected {expected}"
            );

            let diff = (c(x) - c(-x)).abs();
            let se = (c(x) + c(-x)).sqrt();
            assert!(
                diff <= 6.0 * se,
                "x={x}: |c[x]-c[-x]|={diff} exceeds 6*SE={}",
                6.0 * se
            );
        }

        let mean = sum / n as f64;
        let var = sum_sq / n as f64 - mean * mean;
        let mean_se = sigma / (n as f64).sqrt();
        assert!(
            mean.abs() <= 6.0 * mean_se,
            "mean {mean} exceeds 6*SE={}",
            6.0 * mean_se
        );
        let var_se = (2.0 / n as f64).sqrt() * sigma * sigma;
        assert!(
            (var - sigma * sigma).abs() <= 6.0 * var_se,
            "var {var} exceeds 6*SE={} from sigma^2={}",
            6.0 * var_se,
            sigma * sigma
        );

        let mut z = 0.0f64;
        for x in -t..=t {
            z += (-((x * x) as f64) / (2.0 * sigma * sigma)).exp();
        }
        let p0_exact = 1.0 / z;
        let p0_empirical = c(0) / n as f64;
        let p0_se = (p0_exact * (1.0 - p0_exact) / n as f64).sqrt();
        assert!(
            (p0_empirical - p0_exact).abs() <= 6.0 * p0_se,
            "empirical P(0)={p0_empirical} vs exact {p0_exact}, 6*SE={}",
            6.0 * p0_se
        );
    }

    #[test]
    fn gaussian_runtime_sigma() {
        let n = 100_000usize;
        for (i, &sigma) in [2.0_f64, 12.0_f64].iter().enumerate() {
            let t = (20.0 * sigma).ceil() as i32;
            let mut seed = [0x66u8; 32];
            seed[0] = seed[0].wrapping_add(i as u8);
            let mut rng = ChaCha20Rng::from_seed(seed);
            let mut dst = vec![0u32; n];
            sample_discrete_gaussian_into(&mut rng, sigma, &mut dst);

            let mut sum = 0.0f64;
            let mut sum_sq = 0.0f64;
            for &raw in &dst {
                let x = raw as i32;
                assert!(
                    x.abs() <= t,
                    "sigma={sigma}: sample {x} exceeds tail cut t={t}"
                );
                sum += f64::from(x);
                sum_sq += f64::from(x) * f64::from(x);
            }
            let mean = sum / n as f64;
            let var = sum_sq / n as f64 - mean * mean;
            let var_se = (2.0 / n as f64).sqrt() * sigma * sigma;
            assert!(
                (var - sigma * sigma).abs() <= 6.0 * var_se,
                "sigma={sigma}: var {var} exceeds 6*SE={} from sigma^2={}",
                6.0 * var_se,
                sigma * sigma
            );
        }
    }

    /// The branch-free samplers emit the stream of the original branching ones (the KATs pin the
    /// same thing at two seeds; this covers every length around a word boundary and the sign).
    #[test]
    fn branch_free_samplers_match_the_branching_reference() {
        fn ternary_reference<R: rand_core::CryptoRng + ?Sized>(rng: &mut R, dst: &mut [u32]) {
            let mut idx = 0;
            while idx < dst.len() {
                let mut word = rng.next_u32();
                for _ in 0..16 {
                    if idx == dst.len() {
                        return;
                    }
                    match word & 0b11 {
                        0 => {
                            dst[idx] = 0;
                            idx += 1;
                        }
                        1 => {
                            dst[idx] = 1;
                            idx += 1;
                        }
                        2 => {
                            dst[idx] = u32::MAX;
                            idx += 1;
                        }
                        _ => {}
                    }
                    word >>= 2;
                }
            }
        }
        for len in [0usize, 1, 2, 15, 16, 17, 31, 32, 33, 1000] {
            for seed in 0..8u8 {
                let (mut a, mut b) = (
                    ChaCha20Rng::from_seed([seed; 32]),
                    ChaCha20Rng::from_seed([seed; 32]),
                );
                let (mut got, mut want) = (vec![9u32; len], vec![9u32; len]);
                sample_ternary_into(&mut a, &mut got);
                ternary_reference(&mut b, &mut want);
                assert_eq!(got, want, "len {len} seed {seed}");
                // The RNG ends in the same state.
                assert_eq!(a.next_u64(), b.next_u64(), "len {len} seed {seed}");
            }
        }
        // Gaussian sign: `(m ^ -s) + s` is `-m` or `m`.
        for m in [0u32, 1, 5, 128] {
            assert_eq!((m ^ 1u32.wrapping_neg()).wrapping_add(1), m.wrapping_neg());
            assert_eq!((m ^ 0u32.wrapping_neg()).wrapping_add(0), m);
        }
    }
}

//! Unbiased uniform integers below a bound, on `rand_core::Rng` alone.
//!
//! `rand` 0.10 puts `random_range` in the `RngExt` extension trait of the `rand` crate, which is not
//! a normal dependency of this repository (CLAUDE.md section 7). This is the one place that
//! replaces it: Lemire's widening-multiply method with rejection, the algorithm `rand` uses for
//! integer ranges, so the result is exactly uniform.

use keyword_pir_core::rand_core::Rng;

/// A uniform integer in `0..n`, for `n > 0`.
///
/// One `next_u64` per draw, plus a redraw with probability below `n / 2^64`.
pub fn uniform_below<T: Rng + ?Sized>(rng: &mut T, n: u64) -> u64 {
    assert!(n > 0, "uniform_below: the bound must be positive");
    // `2^64 mod n`: low halves below it are the biased ones.
    let zone = n.wrapping_neg() % n;
    loop {
        let m = u128::from(rng.next_u64()) * u128::from(n);
        if (m as u64) >= zone {
            return (m >> 64) as u64;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use keyword_pir_core::rand_core::SeedableRng;
    use rand_chacha::ChaCha20Rng;

    #[test]
    fn stays_below_the_bound_and_reaches_every_value() {
        let mut rng = ChaCha20Rng::seed_from_u64(0x756e);
        for n in [1u64, 2, 3, 15, 32, 1000] {
            let mut seen = vec![false; n as usize];
            for _ in 0..(200 * n) {
                let x = uniform_below(&mut rng, n);
                assert!(x < n);
                seen[x as usize] = true;
            }
            assert!(seen.iter().all(|&s| s), "n = {n}");
        }
        // A bound near 2^64 exercises the rejection zone.
        let n = u64::MAX - 5;
        for _ in 0..1000 {
            assert!(uniform_below(&mut rng, n) < n);
        }
    }

    #[test]
    fn is_close_to_uniform() {
        let mut rng = ChaCha20Rng::seed_from_u64(0x7531);
        let n = 15u64;
        let draws = 150_000u64;
        let mut count = [0u64; 15];
        for _ in 0..draws {
            count[uniform_below(&mut rng, n) as usize] += 1;
        }
        let expect = (draws / n) as f64;
        // Each count is Binomial(draws, 1/15): sd about 97; 6 sd is the tolerance.
        for (v, &c) in count.iter().enumerate() {
            assert!((c as f64 - expect).abs() < 600.0, "value {v}: {c}");
        }
    }
}

// PORTED-FROM: rust-random/rand src/seq/slice.rs @ rand-0.10.3 (MIT OR Apache-2.0, Copyright 2018-2023 Developers of the Rand project)
// PORTED-FROM: rust-random/rand src/seq/increasing_uniform.rs @ rand-0.10.3 (MIT OR Apache-2.0, Copyright 2018-2023 Developers of the Rand project)
// PORTED-FROM: rust-random/rand src/distr/uniform_int.rs @ rand-0.10.3 (MIT OR Apache-2.0, Copyright 2018-2023 Developers of the Rand project)
// Changed: `SliceRandom::shuffle` for slices shorter than `u32::MAX`, with the `IncreasingUniform`
// chooser and the `u32` case of `random_range(..bound)` (biased Canon's method, rand's default
// feature set), written over `rand_core::Rng` so that this crate needs no `rand` dependency
// (`rand` is a dev-dependency only). The stream is the one of rand 0.10.3 (a test compares it with
// `rand::seq::SliceRandom`), which is also the one of rand 0.9 that spiral-rs' ternary-key
// generation used. The `u64` fallback for longer slices is dropped (the callers shuffle one
// ring polynomial, 4096 coefficients in this crate; the doc line below names the same). Ported because upstream spiral-rs shuffles the ternary secret
// with `rand`'s `shuffle`.

use keyword_pir_core::rand_core::Rng;

/// `rng.random_range(..bound)` for `u32`, `bound > 0` (rand's `UniformInt<u32>::sample_single`).
fn random_below(rng: &mut (impl Rng + ?Sized), bound: u32) -> u32 {
    // `range = high - low + 1` with `high = bound - 1`, `low = 0`.
    let range = bound;
    let wmul = |x: u32| {
        let t = u64::from(x) * u64::from(range);
        ((t >> 32) as u32, t as u32)
    };
    let (mut result, lo_order) = wmul(rng.next_u32());
    // if the sample is biased, generate a new one to reduce the bias
    if lo_order > range.wrapping_neg() {
        let (new_hi_order, _) = wmul(rng.next_u32());
        let is_overflow = lo_order.checked_add(new_hi_order).is_none();
        result += u32::from(is_overflow);
    }
    result
}

/// Rand's `IncreasingUniform`: after returning a number in `[0, n]`, `n` grows by one; random
/// bits are drawn a chunk (a product `(n+1)(n+2)...`) at a time.
struct IncreasingUniform<'a, R: Rng + ?Sized> {
    rng: &'a mut R,
    n: u32,
    chunk: u32,
    chunk_remaining: u8,
}

/// `(bound, count)` with `bound = m (m+1) ... (m + count - 1)`, the largest product that fits `u32`.
fn calculate_bound_u32(m: u32) -> (u32, u8) {
    let mut product = m;
    let mut current = m + 1;
    loop {
        if let Some(p) = product.checked_mul(current) {
            product = p;
            current += 1;
        } else {
            let count = (current - m) as u8;
            return (product, count);
        }
    }
}

impl<'a, R: Rng + ?Sized> IncreasingUniform<'a, R> {
    fn new(rng: &'a mut R, n: u32) -> Self {
        // If n = 0, the first number returned is always 0: no random number needed.
        let chunk_remaining = if n == 0 { 1 } else { 0 };
        Self {
            rng,
            n,
            chunk: 0,
            chunk_remaining,
        }
    }

    /// A number in `[0, n]`; then `n += 1`.
    fn next_index(&mut self) -> usize {
        let next_n = self.n + 1;
        let next_chunk_remaining = match self.chunk_remaining.checked_sub(1) {
            Some(r) => r,
            None => {
                let (bound, remaining) = calculate_bound_u32(next_n);
                self.chunk = random_below(self.rng, bound);
                remaining - 1
            }
        };
        let result = if next_chunk_remaining == 0 {
            self.chunk as usize
        } else {
            let r = self.chunk % next_n;
            self.chunk /= next_n;
            r as usize
        };
        self.chunk_remaining = next_chunk_remaining;
        self.n = next_n;
        result
    }
}

/// Shuffle `slice` in place (Durstenfeld's Fisher-Yates), as `rand::seq::SliceRandom::shuffle`.
///
/// The slice must be shorter than `u32::MAX` (debug-asserted); the only caller shuffles one ring
/// ring polynomial (4096 coefficients at the crate's ring degree).
pub fn shuffle<T>(slice: &mut [T], rng: &mut (impl Rng + ?Sized)) {
    let len = slice.len();
    if len <= 1 {
        return;
    }
    debug_assert!(u32::try_from(len).is_ok_and(|l| l < u32::MAX));
    let mut chooser = IncreasingUniform::new(rng, 0);
    for i in 0..len {
        let index = chooser.next_index();
        slice.swap(i, index);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use keyword_pir_core::rand_core::SeedableRng;
    use rand::seq::SliceRandom;
    use rand_chacha::ChaCha20Rng;

    #[test]
    fn matches_rand_0_10_shuffle_and_leaves_the_stream_in_the_same_place() {
        for (seed, len) in [
            (1u64, 2usize),
            (2, 3),
            (3, 13),
            (4, 14),
            (5, 512),
            (6, 1000),
        ] {
            let mut a: Vec<u32> = (0..len as u32).collect();
            let mut b = a.clone();
            let mut ra = ChaCha20Rng::seed_from_u64(seed);
            let mut rb = ChaCha20Rng::seed_from_u64(seed);
            shuffle(&mut a, &mut ra);
            b.shuffle(&mut rb);
            assert_eq!(a, b, "len {len}");
            assert_eq!(ra.next_u64(), rb.next_u64(), "stream position, len {len}");
        }
    }

    #[test]
    fn short_slices_are_untouched_and_draw_nothing() {
        let mut r = ChaCha20Rng::seed_from_u64(9);
        let first = ChaCha20Rng::seed_from_u64(9).next_u64();
        let mut empty: [u8; 0] = [];
        let mut one = [7u8];
        shuffle(&mut empty, &mut r);
        shuffle(&mut one, &mut r);
        assert_eq!(one, [7]);
        assert_eq!(r.next_u64(), first);
    }
}

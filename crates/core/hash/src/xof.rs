// PORTED-FROM: LanePIR crates/lanepir-hash/src/xof.rs @ 13b6a5a4cc3f17970893baf998638be9bd0509ad (Apache-2.0)
// Changed: module docs rewritten; the one-byte `Domain` enum is replaced by an open `&str` label encoded as `le64(len) || utf8` (D77); `PROTOCOL_TAG` is `keyword-pir/v1` and public; `tweak` renamed `index`; `Xof::below`, `lemire_below` and the crafted-draw unit tests are unchanged; `Xof::below_nonzero` is the same draw for a range that is non-empty by type, and `below` wraps it.

//! Domain-separated SHAKE128 reader (`Xof`) and exact rejection-sampled
//! ranges (`below`), the random-oracle primitive every keyed derivation in
//! this workspace is built on.
//!
//! # Encoding
//!
//! Every [`Xof`] absorbs exactly one message, built from six fields in order:
//! the literal [`PROTOCOL_TAG`], `le64(len(domain))`, the UTF-8 `domain`
//! label, a 32-byte seed, an 8-byte little-endian index, an 8-byte
//! little-endian key length, and the key bytes. The tag, seed and index have
//! fixed width; domain and key are length-prefixed, so the encoding is
//! injective: two different `(domain, seed, index, key)` tuples never absorb
//! the same byte string.
//!
//! # Domain labels
//!
//! A domain is any `&str`; the registry is open. The convention is
//! `"<plugin>/<role>"`. The labels in [`RESERVED_DOMAINS`] (`"seed"`,
//! `"seed/indexed"` and `"fingerprint"`) belong to this crate's own functions:
//! [`Xof::new`], [`crate::hash_u64`] and [`crate::hash_below`] reject them with
//! a `debug_assert!`, so a plugin cannot reproduce a derived seed or a
//! fingerprint by accident. Release builds do not check, and no output changes.
//! [`Xof::new_reserved`] is the explicit opt-out.
//!
//! # Invariants
//!
//! - Two different domains or seeds behave as independent random oracles.
//! - [`Xof::below`] is exactly uniform on `[0, n)` (Lemire multiply-shift
//!   with rejection), never a biased `% n` reduction. The rejection draws
//!   consume further stream words, so the stream position after `below` is
//!   part of the contract.
//! - One [`Xof`] is opened per logical call: [`Xof::new`] does the one-shot
//!   absorb, and callers squeeze everything they need from the reader.

use crate::error::HashError;
use shake::{ExtendableOutput, Shake128, Shake128Reader, Update, XofReader};
use std::num::NonZeroU64;

/// Domains owned by this crate's own functions (`derive_seed`,
/// `derive_seed_indexed`, `master_from_u64` and `fingerprint`); see the module
/// docs.
pub const RESERVED_DOMAINS: [&str; 3] = ["seed", "seed/indexed", "fingerprint"];

/// A 256-bit seed: the unit every keyed derivation in this crate is keyed by.
pub type Seed32 = [u8; 32];

/// The fixed literal absorbed first: pins every derivation to one protocol
/// and version, so it can never collide with SHAKE128 used unkeyed, or by an
/// unrelated protocol, over the same remaining bytes.
pub const PROTOCOL_TAG: &[u8] = b"keyword-pir/v1";

/// A domain-separated SHAKE128 reader: absorb once in [`Xof::new`], then
/// squeeze an arbitrary amount of output via [`Xof::read`],
/// [`Xof::next_u64`], or [`Xof::below`].
///
/// # Complexity
///
/// Construction costs one Keccak-f permutation per 168 absorbed bytes: the
/// fixed header (70 bytes plus the domain length) plus `key` itself, so one
/// permutation for ordinary domains and keys. Squeezing costs one additional
/// permutation per 168 bytes read.
#[derive(Debug)]
pub struct Xof {
    reader: Shake128Reader,
}

impl Xof {
    /// Opens a fresh SHAKE128 stream over
    /// `"keyword-pir/v1" ‖ le64(len(domain)) ‖ domain ‖ seed ‖ le64(index) ‖
    /// le64(len(key)) ‖ key`.
    ///
    /// `domain` must not be one of [`RESERVED_DOMAINS`]; that is a
    /// `debug_assert!` (debug builds panic, release builds proceed unchanged).
    /// Use [`Xof::new_reserved`] to open a reserved domain on purpose.
    #[must_use]
    pub fn new(domain: &str, seed: &Seed32, index: u64, key: &[u8]) -> Self {
        debug_assert!(
            !RESERVED_DOMAINS.contains(&domain),
            "domain {domain:?} is reserved for keyword-pir-hash's own functions"
        );
        Self::new_reserved(domain, seed, index, key)
    }

    /// [`Xof::new`] without the reserved-domain check: this crate's own
    /// derivations and its known-answer tests open the reserved domains
    /// through it. Outputs are identical to `new` for every input.
    #[must_use]
    pub fn new_reserved(domain: &str, seed: &Seed32, index: u64, key: &[u8]) -> Self {
        let mut hasher = Shake128::default();
        hasher.update(PROTOCOL_TAG);
        hasher.update(&(domain.len() as u64).to_le_bytes());
        hasher.update(domain.as_bytes());
        hasher.update(seed);
        hasher.update(&index.to_le_bytes());
        hasher.update(&(key.len() as u64).to_le_bytes());
        hasher.update(key);
        Self {
            reader: hasher.finalize_xof(),
        }
    }

    /// Squeezes `out.len()` bytes from the stream, continuing wherever
    /// the previous squeeze (if any) left off.
    pub fn read(&mut self, out: &mut [u8]) {
        self.reader.read(out);
    }

    /// Squeezes the next 8 bytes of the stream as a little-endian `u64`.
    pub fn next_u64(&mut self) -> u64 {
        let mut buf = [0u8; 8];
        self.read(&mut buf);
        u64::from_le_bytes(buf)
    }

    /// Draws a value exactly uniform on `[0, n)`, by Lemire multiply-shift
    /// with rejection: draw `x ← next_u64()`, form `m = x·n` over `u128`,
    /// and accept the high word `m >> 64` unless the low word
    /// `l = m mod 2^64` falls below the rejection threshold
    /// `t = (2^64 − n) mod n`, in which case redraw. The XOF stream never
    /// ends, so this always terminates with a result that is exactly
    /// uniform on `[0, n)` — not merely close to uniform, the way a
    /// direct `% n` reduction of a fixed-width word would be. The exact
    /// rejection probability is `t / 2^64`, which is always under
    /// `n / 2^64` (about `2^-46` at the paper's largest `ρ`, a rare event
    /// and not a speed concern there). It is not small for huge `n`: it
    /// peaks at about `1/2` near `n = 2^63`, then falls back toward `0`
    /// as `n` climbs on toward `2^64`.
    ///
    /// # Errors
    ///
    /// Returns [`HashError::EmptyRange`] if `n == 0`: there is no value
    /// in an empty range to draw.
    pub fn below(&mut self, n: u64) -> Result<u64, HashError> {
        let n = NonZeroU64::new(n).ok_or(HashError::EmptyRange)?;
        Ok(self.below_nonzero(n))
    }

    /// [`Xof::below`] for a range that is non-empty by type: the same draws, no error case. Use it where the
    /// range comes from validated geometry, so an empty range cannot occur.
    pub fn below_nonzero(&mut self, n: NonZeroU64) -> u64 {
        lemire_below(n.get(), || self.next_u64())
    }
}

/// The core of Lemire multiply-shift-with-rejection, factored out of
/// [`Xof::below`] so its rejection logic can be driven directly by a
/// crafted sequence of draws in tests, rather than only indirectly
/// through SHAKE128 output and a distribution statistic. Requires
/// `n >= 1`; `below` checks `n == 0` and returns
/// [`HashError::EmptyRange`] before ever calling this.
fn lemire_below(n: u64, mut next: impl FnMut() -> u64) -> u64 {
    let mut product = u128::from(next()) * u128::from(n);
    let mut low = product as u64;
    if low < n {
        let threshold = n.wrapping_neg() % n;
        while low < threshold {
            product = u128::from(next()) * u128::from(n);
            low = product as u64;
        }
    }
    (product >> 64) as u64
}

#[cfg(test)]
mod tests {
    //! A distribution statistic alone does not prove rejection ever
    //! fires: both a "never reject" stub
    //! (`(x as u128 * n) >> 64` with no redraw) and a naive
    //! `next_u64() % n` pass its chi-squared threshold at n = 7 and its
    //! balance threshold at n = 2^63 + 1 comfortably. These tests
    //! instead drive [`lemire_below`] with a fixed, crafted
    //! sequence of draws and check the exact draw count and returned
    //! value, which does distinguish the correct rejection behaviour
    //! from either bug. Keep both kinds of test: the statistics catch a
    //! wrong *distribution* (a real risk this exact-value style can't
    //! see), these catch a wrong *rejection decision*.

    use super::{Xof, lemire_below};

    /// Chi-squared at `n = 7` and balance at `n = 2^63 + 1`: the statistical half of "keep both kinds of test".
    /// Fixed inputs, so the draws (and the outcome) are deterministic; the thresholds sit far above what SHAKE128
    /// output gives, and far below what a biased reduction gives.
    #[test]
    fn below_is_exact_uniform() {
        // n = 7: 70 000 draws, expected 10 000 per bucket, chi-squared on 6 degrees of freedom.
        let mut x = Xof::new("test/uniform", &[1; 32], 0, b"n=7");
        let mut counts = [0u64; 7];
        for _ in 0..70_000 {
            counts[usize::try_from(x.below(7).unwrap()).unwrap()] += 1;
        }
        let chi2: f64 = counts
            .iter()
            .map(|&c| (c as f64 - 10_000.0).powi(2) / 10_000.0)
            .sum();
        // 99.999% quantile of chi-squared(6) is about 32.0
        assert!(chi2 < 32.0, "chi2 = {chi2}, counts = {counts:?}");
        // n = 2^63 + 1: the answer is below n, and the halves around n / 2 are balanced (a plain `% n` would
        // put about 2/3 of the mass in the low half).
        let n = (1u64 << 63) + 1;
        let mut x = Xof::new("test/uniform", &[1; 32], 0, b"n=2^63+1");
        let draws = 20_000u32;
        let mut low = 0u32;
        for _ in 0..draws {
            let v = x.below(n).unwrap();
            assert!(v < n);
            low += u32::from(v < n / 2);
        }
        // binomial(20 000, 1/2): sd about 71; 6 sd = 424
        assert!(
            low.abs_diff(draws / 2) < 424,
            "low half drew {low} of {draws}"
        );
    }

    /// A draw whose low word falls under the rejection threshold must be
    /// rejected, and the next draw's high word returned instead — not
    /// the first draw's, which is what a "never reject" bug would return.
    #[test]
    fn lemire_below_rejects_a_low_word_under_threshold_and_uses_the_next_draw() {
        let n: u64 = 3;
        let threshold = n.wrapping_neg() % n;

        let x1: u64 = 0;
        let low1 = (u128::from(x1) * u128::from(n)) as u64;
        assert!(
            low1 < threshold,
            "test is not exercising the rejection branch"
        );

        let x2: u64 = u64::MAX;
        let low2 = (u128::from(x2) * u128::from(n)) as u64;
        assert!(
            low2 >= threshold,
            "test's second draw would itself be rejected"
        );
        let expected = ((u128::from(x2) * u128::from(n)) >> 64) as u64;

        let mut draws = [x1, x2].into_iter();
        let got = lemire_below(n, || draws.next().expect("only two draws expected"));
        assert_eq!(got, expected);
        assert!(
            draws.next().is_none(),
            "lemire_below drew more than two words"
        );
    }

    /// A draw whose low word already meets the rejection threshold is
    /// accepted on the first try: exactly one draw is consumed, and the
    /// result is that draw's own high word.
    #[test]
    fn lemire_below_accepts_a_draw_at_or_above_threshold_on_the_first_try() {
        let n: u64 = 5;
        let threshold = n.wrapping_neg() % n;

        let x1: u64 = 1u64 << 62;
        let low1 = (u128::from(x1) * u128::from(n)) as u64;
        assert!(low1 >= threshold, "test's draw would itself be rejected");
        let expected = ((u128::from(x1) * u128::from(n)) >> 64) as u64;
        assert_ne!(
            expected, 0,
            "test should exercise a nonzero accepted result"
        );

        let mut draws = [x1].into_iter();
        let got = lemire_below(n, || draws.next().expect("only one draw expected"));
        assert_eq!(got, expected);
        assert!(
            draws.next().is_none(),
            "lemire_below drew more than one word"
        );
    }

    /// `n = 1` always returns 0, in exactly one draw, for any input word.
    #[test]
    fn lemire_below_of_one_always_returns_zero_in_one_draw() {
        for x in [0u64, 1, 2, u64::MAX / 2, u64::MAX] {
            let mut draws = std::iter::once(x);
            let got = lemire_below(1, || draws.next().expect("only one draw expected"));
            assert_eq!(
                got, 0,
                "lemire_below(1, ..) returned nonzero for draw {x:#x}"
            );
        }
    }

    /// The same reject-then-accept mechanics as above, but at
    /// `n = 2^63 + 1`: the regime `below_is_exact_uniform`'s huge-`n`
    /// case exercises statistically, pinned here to an exact sequence.
    #[test]
    fn lemire_below_rejects_at_n_just_above_two_to_the_63_and_uses_the_next_draw() {
        let n: u64 = (1u64 << 63) + 1;
        let threshold = n.wrapping_neg() % n;
        assert!(threshold > 0, "test assumes n does not divide 2^64 evenly");

        let x1: u64 = 0;
        let low1 = (u128::from(x1) * u128::from(n)) as u64;
        assert!(
            low1 < threshold,
            "test is not exercising the rejection branch"
        );

        let x2: u64 = u64::MAX;
        let low2 = (u128::from(x2) * u128::from(n)) as u64;
        assert!(
            low2 >= threshold,
            "test's second draw would itself be rejected"
        );
        let expected = ((u128::from(x2) * u128::from(n)) >> 64) as u64;

        let mut draws = [x1, x2].into_iter();
        let got = lemire_below(n, || draws.next().expect("only two draws expected"));
        assert_eq!(got, expected);
        assert!(
            draws.next().is_none(),
            "lemire_below drew more than two words"
        );
    }
}

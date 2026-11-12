// PORTED-FROM: LanePIR crates/lanepir-ribbon/src/word.rs @ 13b6a5a4cc3f17970893baf998638be9bd0509ad (Apache-2.0)
// Changed: nothing
// Note (header only, the body is verbatim): the body's references use LanePIR's numbering, not this paper's: "Section 6.1" and "Table `structure-full`" are LanePIR's, "Appendix B" is the Z_{2^kappa} solver (here `fig:anylane` step 3, `lem:lift`), `placement.rs` is core's `Placer` and `lanepir-hash`/`lanepir-keyword` are LanePIR crates.

//! The `BandWord` trait, generic over the Ribbon band width `β`, and its
//! instantiations for `u32`, `u64`, `u128`, and `U256` (`β ∈ {32, 64, 128,
//! 256}`).
//!
//! # Purpose
//!
//! Every Ribbon band is a `β`-bit coefficient word (Section 6.1 of the
//! paper, `c(k) ∈ {0,1}^β`), and the elimination walk (`lane.rs`) and the
//! `Z_{2^κ}` solver (`solve.rs`, Appendix B) both work by shifting,
//! XOR-ing, and scanning the set bits of these words. `BandWord` factors
//! that small bit-vector algebra out from any one width so `lane.rs` and
//! `placement.rs` are written once and monomorphized per `β`.
//!
//! # Design
//!
//! - `u32`, `u64`, and `u128` reuse the built-in integer operations
//!   directly. `U256` is a hand-rolled `[u64; 4]` (limb `i` holds bits
//!   `64i .. 64i + 64`, least-significant limb first) since no primitive
//!   256-bit integer exists; `β = 256` is a diagnostics-only width (the
//!   paper's `L = 1, 2` rows of Table `structure-full`), so `U256`'s
//!   multi-limb cost is acceptable there.
//! - Every method is **total**: an out-of-contract argument (a shift
//!   count `≥ BITS`, a short or long byte slice) never panics — it
//!   saturates or truncates instead. `lane::walk` never violates the
//!   preconditions in practice (its own invariants guarantee `n < BITS`
//!   for every `shr`), but the trait methods stay safe under direct,
//!   out-of-contract misuse too, per this workspace's "no panics on
//!   caller-supplied input" rule. Integer-to-integer narrowing (`u64 as
//!   u32`) is never used on a value that can exceed the target width;
//!   only float-to-int and same-width bit-reinterpretation casts appear,
//!   both of which are total in Rust.
//!
//! # Related files
//!
//! `band.rs` (bands over a `BandWord`), `lane.rs` (the elimination walk,
//! the hottest consumer of this trait), `placement.rs`, `solve.rs`.

/// A Ribbon band coefficient word of a fixed bit width `BITS` (the band
/// width `β` of the paper), with the small bit-vector operations the
/// elimination walk (`lane::walk`) and the `Z_{2^κ}` solver need.
///
/// `Self::ZERO`'s bit 0 is always clear, matching "no pivot" (`lane.rs`)
/// and "band vector fully eliminated / dependent" (`lane::walk`).
pub trait BandWord: Copy + Eq + Default + core::fmt::Debug + Send + Sync + 'static {
    /// The band width `β`: the number of bits this word represents.
    const BITS: u32;
    /// The all-zero word.
    const ZERO: Self;

    /// Reads `Self::BITS / 8` little-endian bytes into a word: bit `j` of
    /// the word is bit `j % 8` of byte `j / 8` of `bytes`.
    ///
    /// Total: if `bytes` is shorter than `BITS / 8`, the missing high
    /// bytes are treated as zero; if longer, the extra bytes are
    /// ignored. Callers that must reject a wrong-length slice (as
    /// opposed to this low-level, always-defined primitive) validate the
    /// length themselves — see `Band::from_le_bytes`.
    fn from_le_bytes(bytes: &[u8]) -> Self;

    /// `true` iff every bit is clear.
    fn is_zero(self) -> bool;

    /// Bitwise XOR.
    fn xor(self, rhs: Self) -> Self;

    /// The index of the lowest set bit, or `Self::BITS` if `self` is
    /// zero (there is no std `trailing_zeros() -> Option<u32>` for every
    /// width this trait covers, so the sentinel matches the built-in
    /// integer methods' own convention).
    fn trailing_zeros(self) -> u32;

    /// Logical right shift by `n` bits. Total: `n ≥ Self::BITS` shifts
    /// every bit out and returns `Self::ZERO`, rather than the panic (or,
    /// pre-1.87, platform-defined masking) a bare `>>` would give.
    fn shr(self, n: u32) -> Self;

    /// The value of bit `j` (`0` = least significant). Total: `j ≥
    /// Self::BITS` returns `false`.
    fn bit(self, j: u32) -> bool;

    /// `self` with its lowest set bit cleared (`x & (x - 1)`, computed
    /// without a panicking underflow when `self` is zero: clearing the
    /// lowest bit of zero is zero).
    fn clear_lowest_set_bit(self) -> Self;

    /// The number of set bits.
    fn count_ones(self) -> u32;

    /// The ascending indices of the set bits, as an iterator. The
    /// default implementation is `trailing_zeros` /
    /// `clear_lowest_set_bit` in a loop and needs no per-type override.
    fn set_bits(self) -> SetBits<Self> {
        SetBits(self)
    }
}

/// Iterator over the ascending indices of a [`BandWord`]'s set bits, from
/// [`BandWord::set_bits`].
#[derive(Clone, Copy, Debug)]
pub struct SetBits<W>(W);

impl<W: BandWord> Iterator for SetBits<W> {
    type Item = u32;

    fn next(&mut self) -> Option<u32> {
        if self.0.is_zero() {
            return None;
        }
        let j = self.0.trailing_zeros();
        self.0 = self.0.clear_lowest_set_bit();
        Some(j)
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        let n = self.0.count_ones() as usize;
        (n, Some(n))
    }
}

impl<W: BandWord> ExactSizeIterator for SetBits<W> {}

/// `true` iff `beta` is one of this crate's four supported band widths.
///
/// Every module that dispatches on `β` at run time (`lanepir-hash`'s
/// `band()`, `lanepir-keyword`'s width dispatch) checks this before
/// picking a `W`.
#[must_use]
pub const fn supported_beta(beta: u32) -> bool {
    matches!(beta, 32 | 64 | 128 | 256)
}

/// Copies `min(bytes.len(), N)` bytes of `bytes` into a zeroed `[u8; N]`
/// buffer, for the fixed-width integer impls of `from_le_bytes`. Never
/// panics, regardless of `bytes.len()`.
fn le_bytes_into<const N: usize>(bytes: &[u8]) -> [u8; N] {
    let mut buf = [0u8; N];
    let n = bytes.len().min(N);
    buf[..n].copy_from_slice(&bytes[..n]);
    buf
}

macro_rules! impl_band_word_for_uint {
    ($t:ty, $bits:expr) => {
        impl BandWord for $t {
            const BITS: u32 = $bits;
            const ZERO: Self = 0;

            fn from_le_bytes(bytes: &[u8]) -> Self {
                <$t>::from_le_bytes(le_bytes_into(bytes))
            }

            fn is_zero(self) -> bool {
                self == 0
            }

            fn xor(self, rhs: Self) -> Self {
                self ^ rhs
            }

            fn trailing_zeros(self) -> u32 {
                <$t>::trailing_zeros(self)
            }

            fn shr(self, n: u32) -> Self {
                if n >= Self::BITS { 0 } else { self >> n }
            }

            fn bit(self, j: u32) -> bool {
                if j >= Self::BITS {
                    false
                } else {
                    (self >> j) & 1 == 1
                }
            }

            fn clear_lowest_set_bit(self) -> Self {
                self & self.wrapping_sub(1)
            }

            fn count_ones(self) -> u32 {
                <$t>::count_ones(self)
            }
        }
    };
}

impl_band_word_for_uint!(u32, 32);
impl_band_word_for_uint!(u64, 64);
impl_band_word_for_uint!(u128, 128);

/// A 256-bit band coefficient word (`β = 256`), stored as four 64-bit
/// limbs, least-significant first: limb `i` holds bits `64i .. 64i + 64`.
///
/// `β = 256` is used only in diagnostics (the paper's Table
/// `structure-full`, `L ∈ {1, 2}`), so the multi-limb cost of this type
/// is acceptable there and nowhere on a timed path.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct U256(pub [u64; 4]);

impl BandWord for U256 {
    const BITS: u32 = 256;
    const ZERO: Self = U256([0; 4]);

    fn from_le_bytes(bytes: &[u8]) -> Self {
        let mut limbs = [0u64; 4];
        for (i, limb) in limbs.iter_mut().enumerate() {
            let start = i * 8;
            let chunk = if start < bytes.len() {
                &bytes[start..(start + 8).min(bytes.len())]
            } else {
                &[][..]
            };
            *limb = u64::from_le_bytes(le_bytes_into(chunk));
        }
        U256(limbs)
    }

    fn is_zero(self) -> bool {
        self.0 == [0; 4]
    }

    fn xor(self, rhs: Self) -> Self {
        U256(std::array::from_fn(|i| self.0[i] ^ rhs.0[i]))
    }

    fn trailing_zeros(self) -> u32 {
        let mut acc = 0u32;
        for i in 0..4 {
            if self.0[i] != 0 {
                return acc + self.0[i].trailing_zeros();
            }
            acc += 64;
        }
        acc // all limbs zero: BITS
    }

    fn shr(self, n: u32) -> Self {
        if n >= Self::BITS {
            return Self::ZERO;
        }
        let q = (n / 64) as usize;
        let r = n % 64; // r < 64, so every shift below is in range.
        U256(std::array::from_fn(|i| {
            let lo_idx = i + q;
            if lo_idx >= 4 {
                return 0; // shifted entirely out of range.
            }
            let lo = self.0[lo_idx] >> r;
            let hi = if r == 0 || lo_idx + 1 >= 4 {
                0
            } else {
                self.0[lo_idx + 1] << (64 - r)
            };
            lo | hi
        }))
    }

    fn bit(self, j: u32) -> bool {
        if j >= Self::BITS {
            return false;
        }
        let idx = (j / 64) as usize;
        let off = j % 64;
        (self.0[idx] >> off) & 1 == 1
    }

    fn clear_lowest_set_bit(self) -> Self {
        // Clearing the lowest set bit only ever touches the lowest
        // nonzero limb (every limb below it is already zero, and
        // subtracting 1 from that limb alone cannot borrow past it).
        let mut out = self.0;
        for limb in out.iter_mut() {
            if *limb != 0 {
                *limb &= limb.wrapping_sub(1);
                break;
            }
        }
        U256(out)
    }

    fn count_ones(self) -> u32 {
        self.0.iter().map(|limb| limb.count_ones()).sum()
    }
}

#[cfg(test)]
mod tests {
    //! Direct algebraic checks for every `BandWord` impl, plus the
    //! stronger cross-type differential check
    //! (`band_word_ops_match_bitvec_reference`, a proptest against a
    //! `Vec<bool>` reference, one instantiation per width) and a
    //! dedicated `U256` cross-limb shift proptest
    //! (`u256_shift_across_limbs`).

    use super::*;
    use proptest::prelude::*;

    #[test]
    fn supported_beta_accepts_exactly_the_four_widths() {
        for beta in 0..=300u32 {
            assert_eq!(supported_beta(beta), matches!(beta, 32 | 64 | 128 | 256));
        }
    }

    #[test]
    fn zero_is_default_and_is_zero_for_every_width() {
        assert!(u32::ZERO.is_zero());
        assert!(u64::ZERO.is_zero());
        assert!(u128::ZERO.is_zero());
        assert!(U256::ZERO.is_zero());
        assert_eq!(u32::default(), u32::ZERO);
        assert_eq!(u64::default(), u64::ZERO);
        assert_eq!(u128::default(), u128::ZERO);
        assert_eq!(U256::default(), U256::ZERO);
    }

    #[test]
    fn trailing_zeros_of_zero_is_bits() {
        assert_eq!(BandWord::trailing_zeros(0u32), 32);
        assert_eq!(BandWord::trailing_zeros(0u64), 64);
        assert_eq!(BandWord::trailing_zeros(0u128), 128);
        assert_eq!(U256::ZERO.trailing_zeros(), 256);
    }

    #[test]
    fn shr_out_of_range_is_zero_not_a_panic() {
        assert_eq!(BandWord::shr(0xFFFF_FFFFu32, 32), 0);
        assert_eq!(BandWord::shr(0xFFFF_FFFFu32, 1_000), 0);
        assert_eq!(U256([u64::MAX; 4]).shr(256), U256::ZERO);
        assert_eq!(U256([u64::MAX; 4]).shr(9_000), U256::ZERO);
    }

    #[test]
    fn shr_in_range_matches_the_builtin_operator_for_fixed_widths() {
        let x = 0xABCD_1234u32;
        for n in 0..32 {
            assert_eq!(BandWord::shr(x, n), x >> n);
        }
    }

    #[test]
    fn bit_out_of_range_is_false() {
        assert!(!BandWord::bit(u32::MAX, 32));
        assert!(!BandWord::bit(u32::MAX, 9_000));
        assert!(!U256([u64::MAX; 4]).bit(256));
    }

    #[test]
    fn clear_lowest_set_bit_of_zero_is_zero() {
        assert_eq!(BandWord::clear_lowest_set_bit(0u32), 0);
        assert_eq!(BandWord::clear_lowest_set_bit(0u64), 0);
        assert_eq!(BandWord::clear_lowest_set_bit(0u128), 0);
        assert_eq!(U256::ZERO.clear_lowest_set_bit(), U256::ZERO);
    }

    #[test]
    fn clear_lowest_set_bit_clears_exactly_one_bit() {
        let x = 0b1011_0100u32;
        let y = BandWord::clear_lowest_set_bit(x);
        assert_eq!(y, 0b1011_0000);
        assert_eq!(x.count_ones() - 1, y.count_ones());
    }

    #[test]
    fn set_bits_lists_ascending_indices() {
        let x = 0b1011_0100u32;
        let idx: Vec<u32> = x.set_bits().collect();
        assert_eq!(idx, vec![2, 4, 5, 7]);
        assert_eq!(0u32.set_bits().collect::<Vec<_>>(), Vec::<u32>::new());
    }

    #[test]
    fn set_bits_size_hint_matches_count_ones() {
        let x = 0b1011_0100u32;
        let it = x.set_bits();
        assert_eq!(it.len(), x.count_ones() as usize);
    }

    #[test]
    fn from_le_bytes_reads_bit_j_from_byte_j_div_8() {
        // bit 0 of byte 0, and bit 0 of byte 4 (bit 32 overall).
        let mut bytes = [0u8; 16];
        bytes[0] = 0b0000_0001;
        bytes[4] = 0b0000_0001;
        // u32/u64/u128 also have an inherent `from_le_bytes([u8; N])`
        // (a fixed-size array, not a slice); fully qualified syntax picks
        // the `BandWord` trait method under test instead.
        let w = <u128 as BandWord>::from_le_bytes(&bytes);
        assert!(w.bit(0));
        assert!(w.bit(32));
        assert!(!w.bit(1));
    }

    #[test]
    fn from_le_bytes_is_total_under_short_and_long_slices() {
        // Short: missing high bytes are zero.
        let w = <u32 as BandWord>::from_le_bytes(&[0xFF]);
        assert_eq!(w, 0x0000_00FF);
        // Long: extra bytes are ignored.
        let w = <u32 as BandWord>::from_le_bytes(&[0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF]);
        assert_eq!(w, 0xFFFF_FFFF);
        // Empty.
        assert_eq!(<u32 as BandWord>::from_le_bytes(&[]), 0);
    }

    #[test]
    fn u256_from_le_bytes_matches_per_limb_little_endian() {
        let mut bytes = [0u8; 32];
        bytes[8] = 0x01; // bit 64: lowest bit of limb 1.
        bytes[31] = 0x80; // bit 255: highest bit of limb 3.
        let w = U256::from_le_bytes(&bytes);
        assert_eq!(w.0, [0, 1, 0, 1u64 << 63]);
    }

    #[test]
    fn u256_shift_across_limb_boundary() {
        // A single bit at position 70 (limb 1, offset 6), shifted right
        // by 70, must land exactly on bit 0.
        let mut w = U256::ZERO;
        w.0[1] = 1 << 6;
        assert_eq!(w.shr(70), U256([1, 0, 0, 0]));
    }

    #[test]
    fn u256_shift_by_exact_multiple_of_64_moves_whole_limbs() {
        let w = U256([1, 2, 3, 4]);
        assert_eq!(w.shr(64), U256([2, 3, 4, 0]));
        assert_eq!(w.shr(128), U256([3, 4, 0, 0]));
    }

    #[test]
    fn u256_trailing_zeros_and_count_ones_span_limbs() {
        let w = U256([0, 0, 1 << 3, 0]);
        assert_eq!(w.trailing_zeros(), 128 + 3);
        assert_eq!(w.count_ones(), 1);

        let w = U256([u64::MAX, u64::MAX, u64::MAX, u64::MAX]);
        assert_eq!(w.count_ones(), 256);
    }

    #[test]
    fn u256_clear_lowest_set_bit_touches_only_the_lowest_nonzero_limb() {
        let w = U256([0, 0b110, 0xFF, 0]);
        let cleared = w.clear_lowest_set_bit();
        assert_eq!(cleared, U256([0, 0b100, 0xFF, 0]));
    }

    #[test]
    fn u256_xor_is_elementwise() {
        let a = U256([1, 2, 3, 4]);
        let b = U256([5, 6, 7, 8]);
        assert_eq!(a.xor(b), U256([4, 4, 4, 12]));
    }

    /// Decodes `bytes` the way `BandWord::from_le_bytes` is documented to
    /// (bit `i` = bit `i % 8` of byte `i / 8`, zero for any `i` beyond
    /// `bytes`), independently of any `BandWord` impl, as the reference
    /// every operation below is checked against.
    fn reference_bits(bytes: &[u8], bits_len: u32) -> Vec<bool> {
        (0..bits_len)
            .map(|i| {
                let byte = bytes.get((i / 8) as usize).copied().unwrap_or(0);
                (byte >> (i % 8)) & 1 == 1
            })
            .collect()
    }

    /// Checks every `BandWord` operation for `W` against a plain
    /// `Vec<bool>` model of the same bits, decoded independently by
    /// [`reference_bits`]. `bytes` may be shorter, exactly, or longer
    /// than `W::BITS / 8`, exercising `from_le_bytes`'s total behavior
    /// on both sides at once.
    fn check_against_bitvec_reference<W: BandWord>(bytes: &[u8], shift: u32, bit_idx: u32) {
        let bits = reference_bits(bytes, W::BITS);
        let w = W::from_le_bytes(bytes);

        // from_le_bytes, via bit(j) over the whole width.
        for i in 0..W::BITS {
            assert_eq!(
                w.bit(i),
                bits[i as usize],
                "from_le_bytes/bit mismatch at {i}"
            );
        }
        // bit(j) is also total beyond BITS.
        for j in W::BITS..W::BITS + 8 {
            assert!(!w.bit(j), "bit({j}) must be false beyond the width");
        }
        let j = bit_idx % (W::BITS + 8);
        assert_eq!(w.bit(j), bits.get(j as usize).copied().unwrap_or(false));

        // is_zero.
        assert_eq!(w.is_zero(), bits.iter().all(|&b| !b));

        // count_ones.
        assert_eq!(w.count_ones(), bits.iter().filter(|&&b| b).count() as u32);

        // xor: self ^ self = 0, self ^ ZERO = self, and bitwise against a
        // second, independently decoded value.
        assert!(w.xor(w).is_zero());
        assert_eq!(w.xor(W::ZERO), w);
        let bytes2: Vec<u8> = bytes.iter().map(|b| b.rotate_left(3) ^ 0xA5).collect();
        let bits2 = reference_bits(&bytes2, W::BITS);
        let w2 = W::from_le_bytes(&bytes2);
        let xored = w.xor(w2);
        for i in 0..W::BITS {
            assert_eq!(
                xored.bit(i),
                bits[i as usize] ^ bits2[i as usize],
                "xor mismatch at {i}"
            );
        }

        // trailing_zeros: the lowest set index, or BITS if none.
        let expected_tz = bits.iter().position(|&b| b).map_or(W::BITS, |p| p as u32);
        assert_eq!(w.trailing_zeros(), expected_tz);

        // shr(n) for n < BITS (out-of-range shr is covered separately by
        // shr_out_of_range_is_zero_not_a_panic).
        let n = shift % W::BITS;
        let shifted = w.shr(n);
        for i in 0..W::BITS {
            let src = i + n;
            let expected = if src >= W::BITS {
                false
            } else {
                bits[src as usize]
            };
            assert_eq!(shifted.bit(i), expected, "shr({n}) mismatch at {i}");
        }

        // clear_lowest_set_bit: exactly the lowest set index cleared, or
        // a no-op on zero.
        let cleared = w.clear_lowest_set_bit();
        match bits.iter().position(|&b| b) {
            Some(pos) => {
                for i in 0..W::BITS {
                    let expected = i as usize != pos && bits[i as usize];
                    assert_eq!(
                        cleared.bit(i),
                        expected,
                        "clear_lowest_set_bit mismatch at {i}"
                    );
                }
            }
            None => assert!(cleared.is_zero()),
        }

        // set_bits: ascending set-bit indices.
        let expected_positions: Vec<u32> = bits
            .iter()
            .enumerate()
            .filter(|&(_, &b)| b)
            .map(|(i, _)| i as u32)
            .collect();
        assert_eq!(w.set_bits().collect::<Vec<_>>(), expected_positions);
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(256))]

        #[test]
        fn band_word_ops_match_bitvec_reference_u32(
            bytes in prop::collection::vec(any::<u8>(), 0..=8),
            shift in any::<u32>(),
            bit_idx in any::<u32>(),
        ) {
            check_against_bitvec_reference::<u32>(&bytes, shift, bit_idx);
        }

        #[test]
        fn band_word_ops_match_bitvec_reference_u64(
            bytes in prop::collection::vec(any::<u8>(), 0..=14),
            shift in any::<u32>(),
            bit_idx in any::<u32>(),
        ) {
            check_against_bitvec_reference::<u64>(&bytes, shift, bit_idx);
        }

        #[test]
        fn band_word_ops_match_bitvec_reference_u128(
            bytes in prop::collection::vec(any::<u8>(), 0..=24),
            shift in any::<u32>(),
            bit_idx in any::<u32>(),
        ) {
            check_against_bitvec_reference::<u128>(&bytes, shift, bit_idx);
        }
    }

    proptest! {
        // U256's per-case cost is higher (four-limb arithmetic, BITS =
        // 256 inner loops): fewer cases keeps this in the same runtime
        // ballpark as the three narrower widths above.
        #![proptest_config(ProptestConfig::with_cases(64))]

        #[test]
        fn band_word_ops_match_bitvec_reference_u256(
            bytes in prop::collection::vec(any::<u8>(), 0..=40),
            shift in any::<u32>(),
            bit_idx in any::<u32>(),
        ) {
            check_against_bitvec_reference::<U256>(&bytes, shift, bit_idx);
        }

        /// A band whose two set bits land in independently chosen limbs,
        /// shifted by an amount that itself crosses a limb boundary:
        /// stresses `U256::shr`'s cross-limb carry beyond the two fixed
        /// examples above (`u256_shift_across_limb_boundary`,
        /// `u256_shift_by_exact_multiple_of_64_moves_whole_limbs`).
        #[test]
        fn u256_shift_across_limbs(
            bit_a in 0u32..256,
            bit_b in 0u32..256,
            n in 0u32..256,
        ) {
            let mut bits = vec![false; 256];
            bits[bit_a as usize] = true;
            bits[bit_b as usize] = true;
            let mut limbs = [0u64; 4];
            for (i, &set) in bits.iter().enumerate() {
                if set {
                    limbs[i / 64] |= 1u64 << (i % 64);
                }
            }
            let w = U256(limbs);

            let shifted = w.shr(n);
            for i in 0..256u32 {
                let src = i + n;
                let expected = src < 256 && bits[src as usize];
                prop_assert_eq!(shifted.bit(i), expected, "shr({}) mismatch at bit {}", n, i);
            }
        }
    }
}

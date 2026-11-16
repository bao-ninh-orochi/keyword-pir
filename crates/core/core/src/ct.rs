// PORTED-FROM: LanePIR crates/lanepir-keyword/src/ct.rs @ 13b6a5a4cc3f17970893baf998638be9bd0509ad (Apache-2.0)
// Changed: `pub(crate)` becomes `pub` (D78); module docs retargeted to core (wording per D31). `ct_eq_u64_mask` and the tests are unchanged.
// Upstream provenance: IKPIR crates/ikpir-client/src/ct.rs @ fcfb2b5 (Apache-2.0), body verbatim.

//! `ct_eq_u64_mask`, a constant-time equality check, used by the client's
//! branchless fingerprint comparison over the `L` lanes it recovers
//! (LanePIR's Construction 2, the any-lane Ribbon of paper Fig. 6: "lane selection is branchless"): each lane's decoded
//! fingerprint is compared against `fp(k)` with this mask so that which
//! lane matched (or that none did) never depends on a data-dependent
//! branch.
//!
//! # Invariants
//!
//! Public in core (D78): adapters and compose both use it.
//!
//! # Related files
//!
//! `codec.rs` (`PayloadCodec::fingerprint`, whose output this compares).

/// Branchless `u64` equality mask: returns `u64::MAX` if `a == b`, else `0`.
///
/// Standard constant-time trick: `x ^ b == 0` iff `a == b`; squeeze that
/// zero/non-zero into bit 63 via `x | -x`, shift down, then subtract 1 to
/// flip the meaning.
///
/// Used by lane decoders for the branchless fingerprint comparison;
/// `ct_eq_mask_is_exact` below checks it directly.
#[inline]
#[must_use]
pub const fn ct_eq_u64_mask(a: u64, b: u64) -> u64 {
    let x = a ^ b;
    ((x | x.wrapping_neg()) >> 63).wrapping_sub(1)
}

#[cfg(test)]
mod tests {
    //! `ct_eq_mask_is_exact`: the mask matches `a == b` exactly, over
    //! fixed edge cases plus the full random `u64` domain.

    use proptest::prelude::*;

    /// The proptest config of this crate's tests: a fixed ChaCha seed and no persistence file, so every run (and every
    /// CI run) draws the same cases and a failure reproduces (`docs/testing.md`). Change the seed only on purpose.
    fn fixed(cases: u32) -> ProptestConfig {
        ProptestConfig {
            cases,
            rng_algorithm: proptest::test_runner::RngAlgorithm::ChaCha,
            rng_seed: proptest::test_runner::RngSeed::Fixed(0x6b77_7069_7231),
            failure_persistence: None,
            ..ProptestConfig::default()
        }
    }

    use super::*;

    #[test]
    fn ct_eq_mask_is_exact() {
        let equal_cases = [
            (0u64, 0u64),
            (1, 1),
            (u64::MAX, u64::MAX),
            (1u64 << 63, 1u64 << 63),
            (12_345, 12_345),
        ];
        for (a, b) in equal_cases {
            assert_eq!(
                ct_eq_u64_mask(a, b),
                u64::MAX,
                "{a} == {b} must mask to all-ones"
            );
        }

        let unequal_cases = [
            (0u64, 1u64),
            (1, 0),
            (u64::MAX, 0),
            (0, u64::MAX),
            (1u64 << 63, 0),
            (1u64 << 63, u64::MAX),
            (u64::MAX - 1, u64::MAX),
        ];
        for (a, b) in unequal_cases {
            assert_eq!(ct_eq_u64_mask(a, b), 0, "{a} != {b} must mask to zero");
        }
    }

    proptest! {
        #![proptest_config(fixed(256))]
        #[test]
        fn ct_eq_mask_matches_naive_equality(a in any::<u64>(), b in any::<u64>()) {
            let expected = if a == b { u64::MAX } else { 0 };
            prop_assert_eq!(ct_eq_u64_mask(a, b), expected);
        }

        #[test]
        fn ct_eq_mask_is_reflexive(a in any::<u64>()) {
            prop_assert_eq!(ct_eq_u64_mask(a, a), u64::MAX);
        }
    }
}

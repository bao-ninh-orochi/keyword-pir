// PORTED-FROM: LanePIR crates/lanepir-lwe/src/arith.rs @ 13b6a5a4cc3f17970893baf998638be9bd0509ad (Apache-2.0)
// Changed: nothing
// Note (header only, the body is verbatim): "Appendix C" in the body is SimplePIR's Appendix C, not appendix C of this
// paper (the any-lane Ribbon, D69).

// PORTED-FROM: IKPIR crates/ikpir-common/src/backend/frodo/arith.rs @ fcfb2b5 (Apache-2.0)
// PORTED-FROM: IKPIR crates/ikpir-common/src/backend/simple/arith.rs @ fcfb2b5 (Apache-2.0)
// Changed: the two source files were byte-identical in IKPIR (duplicated per its own "each
// backend reads as a self-contained reference" rule); here they are deduplicated into one file.
// `round_p_to_q` is renamed `lift_p_to_q`; `round_q_to_p` is unchanged. `center_lift` and
// `to_canonical` are new (not in IKPIR, which never centers database cells): this crate's
// SimplePIR shape does center its cells (Appendix C), so lifting a canonical `Z_p` cell to its
// centered representative, and back, needed a home.

//! Δ-scaling and canonical/centered lifting between `Z_p` and `Z_q`.
//!
//! # Purpose
//!
//! Three `O(1)` per-cell primitives the rest of the crate builds on:
//! [`lift_p_to_q`] embeds a plaintext coefficient into the ciphertext
//! ring for query construction (`Δ·q[i]`), [`round_q_to_p`] is the
//! decode-time inverse used by every `recover*` function, and
//! [`center_lift`]/[`to_canonical`] move a database cell between the
//! canonical `[0, p)` and centered `[−p/2, p/2)` representations Appendix
//! C selects per scheme.
//!
//! # Design / architecture
//!
//! - `lift_p_to_q(x)` = `x << (32 − κ)`: `Δ = q/p` is always a power of
//!   two (`p = 2^κ`, Lemma 1's hypothesis), so the multiply is a shift.
//! - `round_q_to_p(y)` = `⌊(y + Δ/2) / Δ⌋`, with the `+ Δ/2` added via
//!   wrapping — safe because the final right-shift discards exactly the
//!   bits any overflow would have carried into.
//! - `center_lift`/`to_canonical` are inverses of each other on `[0, p)`:
//!   centering never changes a cell's residue class mod `p`, only which
//!   integer represents it (`x` vs `x − p`), which is why `recover`'s
//!   correctness does not depend on which representation `Database`
//!   chose (only the *noise margin* does — see Appendix C).
//!
//! These are ported from IKPIR's `backend/{frodo,simple}/arith.rs` (the
//! two were byte-identical there; `center_lift`/`to_canonical` are new).
//!
//! # Related files
//!
//! `matrix.rs` (`Database::from_zp` calls `center_lift`; `Database::
//! zp_cell`/`into_zp` call `to_canonical`), `pir.rs` (`query`/
//! `query_prepared` call `lift_p_to_q`; every `recover*` calls
//! `round_q_to_p`).

use crate::params::Centering;

/// Lift `x ∈ Z_p` into `Z_q` (`q = 2^32`): `x · Δ` where
/// `Δ = q/p = 2^(32 − plaintext_bits)`.
///
/// # Arguments
///
/// - `x`              — value to lift; must satisfy `x < 2^plaintext_bits`.
/// - `plaintext_bits` — `κ`; in `1..=31` (this crate never selects `κ`
///   outside `1..=16`, but the shift itself is valid up to `31`).
///
/// # Complexity
///
/// `O(1)` — one shift.
#[inline]
pub(crate) fn lift_p_to_q(x: u32, plaintext_bits: u32) -> u32 {
    debug_assert!((1..=31).contains(&plaintext_bits));
    debug_assert!(x < (1u32 << plaintext_bits), "x exceeds plaintext range");
    x << (32 - plaintext_bits)
}

/// Round `y ∈ Z_q` to the nearest multiple of `Δ = q/p`, then divide by
/// `Δ`: the decode-time inverse of [`lift_p_to_q`].
///
/// # Arguments
///
/// - `y`              — ciphertext-side scalar.
/// - `plaintext_bits` — `κ`; in `1..=31`.
///
/// # Returns
///
/// `⌊(y + Δ/2) / Δ⌋ mod p`, always in `[0, p)`: a `u32` right-shifted by
/// `32 − plaintext_bits ≥ 1` bits has at most `plaintext_bits` significant
/// bits left, so the result is canonical by construction regardless of
/// how the database cells that produced `y` were represented (centered
/// or canonical, Appendix C).
///
/// # Complexity
///
/// `O(1)` — one wrapping add, one shift.
#[inline]
pub(crate) fn round_q_to_p(y: u32, plaintext_bits: u32) -> u32 {
    debug_assert!((1..=31).contains(&plaintext_bits));
    let shift = 32 - plaintext_bits;
    // Add Δ/2 with wrapping: the carry-out bits are exactly the ones the
    // shift below discards, so wrapping is exact, not merely tolerated.
    y.wrapping_add(1u32 << (shift - 1)) >> shift
}

/// Move a canonical cell `x ∈ [0, p)` to its centered representative in
/// `[−p/2, p/2)`, encoded as a `u32` via two's-complement wraparound
/// (`x ≥ p/2 ↦ x − p`).
///
/// # Arguments
///
/// - `x`              — canonical value; must satisfy `x < 2^plaintext_bits`.
/// - `plaintext_bits` — `κ`; in `1..=31`.
///
/// # Complexity
///
/// `O(1)`.
#[inline]
pub(crate) fn center_lift(x: u32, plaintext_bits: u32) -> u32 {
    debug_assert!((1..=31).contains(&plaintext_bits));
    debug_assert!(x < (1u32 << plaintext_bits), "x exceeds plaintext range");
    let p = 1u32 << plaintext_bits;
    if x >= p / 2 { x.wrapping_sub(p) } else { x }
}

/// Move a stored database cell back to its canonical representative in
/// `[0, p)`, undoing [`center_lift`] when `centering` is
/// [`Centering::Centered`] (a no-op for [`Centering::Canonical`]).
///
/// # Complexity
///
/// `O(1)`.
#[inline]
pub(crate) fn to_canonical(x: u32, plaintext_bits: u32, centering: Centering) -> u32 {
    match centering {
        Centering::Canonical => x,
        Centering::Centered => {
            debug_assert!((1..=31).contains(&plaintext_bits));
            // A centered cell's u32 encoding is exactly its two's-complement
            // signed value; a negative one is `x < 0`, i.e. the top bit set
            // relative to the plaintext width, which for a value produced by
            // `center_lift` always fits in an `i32` sign check.
            if (x as i32) < 0 {
                x.wrapping_add(1u32 << plaintext_bits)
            } else {
                x
            }
        }
    }
}

#[cfg(test)]
mod tests {
    //! Round-trip and rounding-direction tests ported from IKPIR, plus
    //! `center_lift_is_congruent_mod_p` (new: pins that centering never
    //! changes a cell's residue class, which is what makes `recover`'s
    //! correctness centering-independent).

    use super::*;

    #[test]
    fn round_trip_identity() {
        for &bits in &[1u32, 8, 9, 10, 16, 31] {
            let p = 1u32 << bits;
            let candidates: &[u32] = &[0, 1, p / 2, p.saturating_sub(2), p - 1];
            for &x in candidates {
                if x < p {
                    let lifted = lift_p_to_q(x, bits);
                    let recovered = round_q_to_p(lifted, bits);
                    assert_eq!(
                        recovered, x,
                        "round-trip failed for x={x}, plaintext_bits={bits}"
                    );
                }
            }
        }
    }

    #[test]
    fn rounding_toward_nearest() {
        let bits = 8u32;
        let delta = 1u32 << (32 - bits); // 2^24

        let k: u32 = 5;
        let y_low = delta.wrapping_mul(k).wrapping_add(delta / 2 - 1);
        assert_eq!(round_q_to_p(y_low, bits), k);

        let y_high = delta.wrapping_mul(k).wrapping_add(delta / 2);
        assert_eq!(round_q_to_p(y_high, bits), k + 1);
    }

    /// Every `x < p` centers to a value congruent to `x` mod `p`, for
    /// every `κ` this workspace's LA-PIR shapes use (`1`, the paper's
    /// `9`, and the crate ceiling `16`).
    #[test]
    fn center_lift_is_congruent_mod_p() {
        for &bits in &[1u32, 9, 16] {
            let p = 1i64 << bits;
            for x in 0..p {
                let centered = center_lift(x as u32, bits);
                let signed = i64::from(centered as i32);
                assert_eq!(
                    signed.rem_euclid(p),
                    x,
                    "x={x} bits={bits} centered={centered} signed={signed}"
                );
            }
        }
    }

    /// `center_lift` values land in `[−p/2, p/2)`.
    #[test]
    fn center_lift_stays_in_range() {
        for &bits in &[1u32, 9, 16] {
            let p = 1i64 << bits;
            for x in 0..p {
                let centered = center_lift(x as u32, bits);
                let signed = i64::from(centered as i32);
                assert!(signed >= -p / 2 && signed < p / 2, "x={x} bits={bits}");
            }
        }
    }

    /// `to_canonical` undoes `center_lift` exactly, and is a no-op under
    /// `Canonical`.
    #[test]
    fn to_canonical_undoes_center_lift() {
        for &bits in &[1u32, 9, 16] {
            let p = 1u32 << bits;
            for x in 0..p {
                let centered = center_lift(x, bits);
                assert_eq!(to_canonical(centered, bits, Centering::Centered), x);
                assert_eq!(to_canonical(x, bits, Centering::Canonical), x);
            }
        }
    }
}

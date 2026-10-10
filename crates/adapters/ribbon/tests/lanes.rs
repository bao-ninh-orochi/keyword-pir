// PORTED-FROM: LanePIR crates/lanepir-ribbon/tests/lanes.rs @ 13b6a5a4cc3f17970893baf998638be9bd0509ad (Apache-2.0)
// Changed: `Lane::try_insert` is infallible and returns core's `Insertion`; the lane keeps no key list or statistics, so the checks on `keys()` and `LaneStats` become bitwise-equality checks of the lane (D80 (4), law T1); `rand` 0.9 calls become `rand_core` 0.10 calls.

//! Band-word algebra and single-lane elimination properties. `walk` itself is `pub(crate)`, so
//! every check goes through the public `Band` and `Lane` API, exactly what an external consumer
//! of this crate sees.
use keyword_pir_core::lane::Insertion;
use keyword_pir_core::rand_core::{Rng, SeedableRng};
use keyword_pir_ribbon::band::Band;
use keyword_pir_ribbon::error::RibbonError;
use keyword_pir_ribbon::lane::Lane;
use keyword_pir_ribbon::word::{BandWord, U256};
use rand_chacha::ChaCha20Rng;
use std::collections::HashMap;

/// A literal Rust port of the reference Python prototype's `insert` routine (the on-the-fly
/// elimination this crate's `walk` implements): the independent oracle the lane is checked against.
///
/// ```text
/// def insert(piv, s, c):
///     while c:
///         tz = (c & -c).bit_length() - 1
///         s += tz; c >>= tz
///         p = piv.get(s)
///         if p is None:
///             piv[s] = c
///             return True
///         c ^= p
///     return False
/// ```
fn oracle_insert<W: BandWord>(piv: &mut HashMap<u32, W>, mut s: u32, mut c: W) -> bool {
    while !c.is_zero() {
        let tz = c.trailing_zeros();
        s += tz;
        c = c.shr(tz);
        match piv.get(&s) {
            None => {
                piv.insert(s, c);
                return true;
            }
            Some(&p) => c = c.xor(p),
        }
    }
    false
}

/// A fresh valid band start/coefficient pair, drawn like the Python studies:
/// `s0 = randrange(0, rho - beta + 1); c0 = getrandbits(beta) | 1`.
fn random_band<W: BandWord>(rng: &mut impl Rng, rho: u32) -> (u32, W) {
    let beta = W::BITS;
    let range = u64::from(rho - beta) + 1;
    let start = u32::try_from(rng.next_u64() % range).unwrap();
    let mut bytes = vec![0u8; (beta / 8) as usize];
    rng.fill_bytes(&mut bytes);
    bytes[0] |= 1;
    (start, W::from_le_bytes(&bytes))
}

fn check_walk_matches_oracle<W: BandWord>(rho: u32, num_keys: u32, seed: u64) {
    let mut rng = ChaCha20Rng::seed_from_u64(seed);
    let mut oracle: HashMap<u32, W> = HashMap::new();
    let mut lane = Lane::<W>::new(rho).unwrap();
    let (mut oracle_accepts, mut lane_accepts) = (0u32, 0u32);

    for key in 0..num_keys {
        let (s, c) = random_band::<W>(&mut rng, rho);
        let oracle_ok = oracle_insert(&mut oracle, s, c);
        let band = Band::new(s, c, rho).unwrap();
        let lane_ok = matches!(lane.try_insert(&band), Insertion::Accepted { .. });
        assert_eq!(
            oracle_ok,
            lane_ok,
            "decision diverged at key {key} (W::BITS = {})",
            W::BITS
        );
        oracle_accepts += u32::from(oracle_ok);
        lane_accepts += u32::from(lane_ok);
    }

    // Reachability: both accepted and rejected offers must have occurred.
    assert!(oracle_accepts > 0, "no offer accepted (BITS = {})", W::BITS);
    assert!(
        oracle_accepts < num_keys,
        "no offer rejected (BITS = {})",
        W::BITS
    );
    assert_eq!(oracle_accepts, lane_accepts);
    assert_eq!(lane.pivot_count(), lane_accepts);

    for row in 0..rho {
        assert_eq!(
            oracle.get(&row).copied(),
            lane.pivot(row),
            "pivot mismatch at row {row} (BITS = {})",
            W::BITS
        );
    }
}

#[test]
fn walk_matches_python_oracle_beta_32() {
    check_walk_matches_oracle::<u32>(256, 600, 1);
    check_walk_matches_oracle::<u32>(256, 600, 2);
}

#[test]
fn walk_matches_python_oracle_beta_64() {
    check_walk_matches_oracle::<u64>(512, 900, 1);
}

#[test]
fn walk_matches_python_oracle_beta_128() {
    check_walk_matches_oracle::<u128>(1024, 1500, 1);
}

#[test]
fn walk_matches_python_oracle_beta_256() {
    check_walk_matches_oracle::<U256>(2048, 3000, 1);
}

#[test]
fn rejection_leaves_lane_unchanged() {
    // Two bands sharing a start: their XOR (renormalized to have bit 0 set again) is already in
    // the span of {a(k1), a(k2)}, so offering it must be rejected.
    let rho = 64u32;
    let s = 10u32;
    let c1 = 0b0011_0011u32;
    let c2 = 0b0101_0101u32;
    assert_ne!(c1, c2);

    let mut lane = Lane::<u32>::new(rho).unwrap();
    assert!(matches!(
        lane.try_insert(&Band::new(s, c1, rho).unwrap()),
        Insertion::Accepted { .. }
    ));
    assert!(matches!(
        lane.try_insert(&Band::new(s, c2, rho).unwrap()),
        Insertion::Accepted { .. }
    ));
    assert_eq!(lane.pivot_count(), 2);

    let xor = c1 ^ c2;
    assert_ne!(xor, 0);
    let tz = xor.trailing_zeros();
    let b3 = Band::new(s + tz, xor >> tz, rho).unwrap();

    let before = lane.clone();
    let insertion = lane.try_insert(&b3);
    assert!(
        matches!(insertion, Insertion::Rejected { .. }),
        "band(k1) xor band(k2) must be dependent"
    );
    assert_eq!(
        lane, before,
        "a rejected walk must leave the lane bitwise equal"
    );
}

#[test]
fn empty_lane_accepts_any_band() {
    // c0 = 1 is Band::new's own invariant, so a pivot-free lane accepts any start-in-range,
    // bit0-set coefficient word at zero steps.
    let rho = 64u32;
    for coeffs in [1u32, 0b11, 0b1010_0001, 0xFFFF_FFFF] {
        for start in [0u32, 16, 32] {
            let mut lane = Lane::<u32>::new(rho).unwrap();
            let band = Band::new(start, coeffs, rho).unwrap();
            assert_eq!(lane.try_insert(&band), Insertion::Accepted { steps: 0 });
            assert_eq!(lane.pivot(start), Some(coeffs));
        }
    }
}

#[test]
fn band_rejects_bit0_unset_and_out_of_range_start() {
    assert_eq!(
        Band::<u32>::new(0, 0b10, 64).unwrap_err(),
        RibbonError::Bit0Unset
    );
    assert_eq!(
        Band::<u32>::new(33, 1, 64).unwrap_err(),
        RibbonError::InvalidBand {
            start: 33,
            rho: 64,
            beta: 32
        }
    );
    // The boundary itself (start + beta == rho) is accepted.
    assert!(Band::<u32>::new(32, 1, 64).is_ok());
    assert_eq!(
        Band::<u32>::from_le_bytes(0, &[0, 0, 0], 64).unwrap_err(),
        RibbonError::ShapeMismatch {
            what: "band coefficient byte length must equal beta / 8"
        }
    );
    assert_eq!(Lane::<u32>::new(0).unwrap_err(), RibbonError::ZeroRows);
    assert_eq!(
        Lane::<u32>::new(31).unwrap_err(),
        RibbonError::RowsBelowBeta { rho: 31, beta: 32 }
    );
}

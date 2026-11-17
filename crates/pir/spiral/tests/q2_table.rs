//! The response modulus table `Q2_VALUES` at ring degree 4096 (P14, finding 3 of the Spiral parameter study).
//!
//! `Client::init` builds NTT tables over `q2` at the ring degree, which needs a primitive `2d`-th root of unity: a
//! prime `q2 = 1 mod 8192`. Upstream's table has four entries (12289, 12289, 61441 and 520193, for 14, 15, 16 and 19
//! bits) that are `4097 mod 8192`, so `Client::init` panicked for those `q2_bits` at `d = 4096`; its entries of 31 bits
//! and more cannot run in the vendored `u32` NTT. The rule of the table: **the largest prime below `2^bits` that is
//! `1 mod 8192`**. This file recomputes every entry by that rule, and runs key generation, a query, an answer and a
//! decode for every `q2_bits` that `SpiralConfig::validate` accepts.

mod common;

use common::{decode, finalize, keygen, partial, query, records};
use keyword_pir_core::rand_core::SeedableRng;
use keyword_pir_spiral::db::SpiralDb;
use keyword_pir_spiral::params::{LATTICE, SpiralConfig, SpiralParams};
use keyword_pir_spiral::spiral::client::Client;
use keyword_pir_spiral::spiral::params::{MAX_Q2_BITS, MIN_Q2_BITS, Q2_VALUES};
use keyword_pir_testkit::Tier;
use rand::RngExt;
use rand_chacha::ChaCha20Rng;

const TWO_D: u64 = 2 * LATTICE.ring_degree as u64;

fn mul_mod(a: u64, b: u64, m: u64) -> u64 {
    (u128::from(a) * u128::from(b) % u128::from(m)) as u64
}

fn pow_mod(mut b: u64, mut e: u64, m: u64) -> u64 {
    let mut r = 1u64;
    b %= m;
    while e > 0 {
        if e & 1 == 1 {
            r = mul_mod(r, b, m);
        }
        b = mul_mod(b, b, m);
        e >>= 1;
    }
    r
}

/// Deterministic Miller-Rabin for `u64` (the first twelve primes as bases decide every `n < 3.3e24`).
fn is_prime(n: u64) -> bool {
    const BASES: [u64; 12] = [2, 3, 5, 7, 11, 13, 17, 19, 23, 29, 31, 37];
    if n < 2 {
        return false;
    }
    for p in BASES {
        if n % p == 0 {
            return n == p;
        }
    }
    let (mut d, mut s) = (n - 1, 0);
    while d % 2 == 0 {
        d /= 2;
        s += 1;
    }
    'bases: for a in BASES {
        let mut x = pow_mod(a, d, n);
        if x == 1 || x == n - 1 {
            continue;
        }
        for _ in 1..s {
            x = mul_mod(x, x, n);
            if x == n - 1 {
                continue 'bases;
            }
        }
        return false;
    }
    true
}

/// The rule of the table: the largest prime below `2^bits` that is `1 mod 2d`; `0` if there is none.
fn largest_ntt_prime_below(bits: u32) -> u64 {
    let mut candidate = ((1u64 << bits) - 2) / TWO_D * TWO_D + 1;
    while candidate > 1 {
        if is_prime(candidate) {
            return candidate;
        }
        candidate -= TWO_D;
    }
    0
}

#[test]
fn the_miller_rabin_helper_is_right() {
    let primes: Vec<u64> = (0..60).filter(|&n| is_prime(n)).collect();
    assert_eq!(
        primes,
        [
            2, 3, 5, 7, 11, 13, 17, 19, 23, 29, 31, 37, 41, 43, 47, 53, 59
        ]
    );
    // The two moduli of `q`, a Carmichael number and a strong pseudoprime to base 2.
    assert!(is_prime(268_369_921) && is_prime(249_561_089));
    assert!(!is_prime(561) && !is_prime(2047));
}

#[test]
fn the_table_is_the_largest_prime_one_modulo_2d_below_two_to_the_bits() {
    assert_eq!(Q2_VALUES.len() as u64, MAX_Q2_BITS + 1);
    for bits in 0..=MAX_Q2_BITS as u32 {
        let want = largest_ntt_prime_below(bits.max(1));
        let got = Q2_VALUES[bits as usize];
        assert_eq!(got, want, "bits = {bits}");
        if got != 0 {
            assert!(is_prime(got), "{got} is not prime");
            assert_eq!(got % TWO_D, 1, "{got} is not 1 mod {TWO_D}");
            assert!(got < 1 << bits && got > 1 << (bits - 1), "size of {got}");
        }
    }
}

/// The smallest size with an entry is `MIN_Q2_BITS`: there is no prime `1 mod 8192` below `2^16`.
#[test]
fn there_is_no_entry_below_the_minimum_and_the_minimum_has_one() {
    assert_eq!(MIN_Q2_BITS, 16);
    assert!((1..MIN_Q2_BITS as u32).all(|b| Q2_VALUES[b as usize] == 0));
    assert_eq!(Q2_VALUES[MIN_Q2_BITS as usize], 40_961);
    assert!((MIN_Q2_BITS..=MAX_Q2_BITS).all(|b| Q2_VALUES[b as usize] != 0));
}

/// The four upstream entries that broke `Client::init` at `d = 4096`.
#[test]
fn the_upstream_entries_that_were_wrong_are_not_in_the_table() {
    for bad in [12_289u64, 61_441, 520_193] {
        assert_eq!(bad % TWO_D, TWO_D / 2 + 1, "{bad}");
        assert!(!Q2_VALUES.contains(&bad));
    }
}

/// `SpiralConfig::validate` accepts exactly the sizes of the table.
#[test]
fn validate_accepts_exactly_the_sizes_with_an_entry() {
    let cfg = |q2_bits| SpiralConfig {
        n: 1,
        kappa: 8,
        dim0: 2,
        nu2: 1,
        t_gsw: 8,
        t_conv: 4,
        t_exp_left: 8,
        t_exp_right: 28,
        q2_bits,
    };
    for bits in 0..64u32 {
        let in_table = (bits as usize) < Q2_VALUES.len() && Q2_VALUES[bits as usize] != 0;
        assert_eq!(cfg(bits).validate().is_ok(), in_table, "q2_bits = {bits}");
    }
}

/// Finding 3: `Client::init` (the decode tables over `q2`) must not panic for any size `validate` accepts, and
/// the whole path must decode: keys, a query for every item, the answer, the decode.
#[test]
fn every_accepted_q2_size_initialises_and_round_trips() {
    // Every size at the Small and Heavy tiers (`KWPIR_TESTKIT_PROFILE`); by default the two ends of the range and 19
    // bits (with 16, one of the entries upstream got wrong), each with its own seed (`bits`), so the cases are the
    // same as in the full run. The table itself is recomputed for every size in
    // `the_table_is_the_largest_prime_one_modulo_2d_below_two_to_the_bits`.
    let all = MIN_Q2_BITS as u32..=MAX_Q2_BITS as u32;
    let sizes: Vec<u32> = match Tier::from_env() {
        Tier::Tiny => all
            .filter(|b| [MIN_Q2_BITS as u32, 19, MAX_Q2_BITS as u32].contains(b))
            .collect(),
        Tier::Small | Tier::Heavy => all.collect(),
    };
    for bits in sizes {
        let cfg = SpiralConfig {
            n: 1,
            kappa: 8,
            dim0: 2,
            nu2: 1,
            t_gsw: 8,
            t_conv: 4,
            t_exp_left: 8,
            t_exp_right: 28,
            q2_bits: bits,
        };
        let params = SpiralParams::new(cfg).unwrap();
        // `Client::init` alone, as `SpiralPir::setup` runs it.
        let _ = Client::init(params.vendored());

        let (rows, width) = (4u32, 4096u32);
        let mut rng = ChaCha20Rng::seed_from_u64(u64::from(bits));
        let cells: Vec<u16> = (0..rows * width)
            .map(|_| rng.random_range(0..256u32) as u16)
            .collect();
        let db = SpiralDb::from_records(&params, &records(8, rows, width, cells.clone()).unwrap())
            .unwrap();
        let (key, pp) = keygen(&params, &mut rng);
        for row in 0..rows {
            let q = query(&params, &key, row, &mut rng).unwrap();
            let part = partial(&params, &pp, &db, &q).unwrap();
            let answer = finalize(&params, &pp, &part).unwrap();
            let got = decode(&params, &key, width, &answer).unwrap();
            let lo = (row * width) as usize;
            let want: Vec<u32> = cells[lo..lo + width as usize]
                .iter()
                .map(|&c| u32::from(c))
                .collect();
            assert_eq!(got, want, "q2_bits = {bits}, row {row}");
        }
    }
}

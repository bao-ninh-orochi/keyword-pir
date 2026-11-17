//! P7 (lead ruling): the RLWE/GSW secret is uniform over the integers of `[-B, B]`, `B = 7`
//! (the paper's U[-7, 7], Sec. 4.1: 15 values). The vendored source sampled `[-B, B)`, that is
//! `[-7, 6]` (an upstream off-by-one that `interleaved-bff-pir` kept): this crate does not.

mod common;

use common::L256_D3;
use keyword_pir_core::rand_core::SeedableRng;
use keyword_pir_respire::respire;
use keyword_pir_respire::respire::math::int_mod_cyclo::IntModCyclo;
use keyword_pir_respire::respire::scheme::{Respire, RespireParamsExpanded};
use rand_chacha::ChaCha20Rng;

const PARAMS: RespireParamsExpanded = L256_D3.params(24, 3);
type Toy = respire!(PARAMS);

/// The signed coefficients of an encoding secret.
fn coefficients(secret: &<Toy as Respire>::EncodingSecret) -> Vec<i64> {
    let coeff: <Toy as Respire>::RingQ1 = IntModCyclo::from(secret);
    coeff.coeff.iter().map(|&c| i64::from(c)).collect()
}

#[test]
fn the_secret_is_uniform_over_minus_seven_to_seven() {
    assert_eq!(PARAMS.SECRET_BOUND, 7);
    let mut rng = ChaCha20Rng::seed_from_u64(0x7a7a);
    let mut count = [0u64; 15];
    let draws = 40;
    for _ in 0..draws {
        for c in coefficients(&Toy::encode_setup(&mut rng)) {
            assert!((-7..=7).contains(&c), "coefficient {c} outside [-7, 7]");
            count[(c + 7) as usize] += 1;
        }
    }
    // Both ends are reached: -7 and +7 each, and the value the source could never draw.
    assert!(count[0] > 0 && count[14] > 0, "{count:?}");
    // Uniform: 40 * 2048 = 81920 draws, 5461.3 per value, sd about 71; tolerance 6 sd.
    for (v, &n) in count.iter().enumerate() {
        assert!(
            (n as f64 - 81920.0 / 15.0).abs() < 430.0,
            "value {}: {n} draws ({count:?})",
            v as i64 - 7
        );
    }
}

#[test]
fn the_key_of_setup_draws_its_secret_the_same_way() {
    let mut rng = ChaCha20Rng::seed_from_u64(0x7a7b);
    let (qk, _pp) = Toy::setup(&mut rng);
    let s = coefficients(&qk.0);
    assert_eq!(s.len(), 2048);
    assert!(s.iter().all(|c| (-7..=7).contains(c)));
    // 2048 draws over 15 values: the extremes appear with overwhelming probability
    // (each is missed with probability (14/15)^2048 < 1e-61).
    assert!(s.contains(&-7) && s.contains(&7));
}

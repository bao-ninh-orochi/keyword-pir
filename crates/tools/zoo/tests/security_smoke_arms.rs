//! These are sanity checks, not security proofs.
//!
//! Construction-level smoke tests for the typed zoo arms other than Sigma_lane (which `security_smoke.rs` covers):
//! one Sigma_gen arm (`GenericReduction` over `HashBins`, the shape of `kpir-hash-f`), one Sigma_part arm
//! (`PartiteReduction` over `Interleave<Bff>`, `ibff-f`) and one Sigma_hom arm (`HomomorphicReduction` over
//! `Interleave<Bff>`, `ibff-hom-f`), each over the real Frodo LWE at the toy parameters (n = 64, kappa = 8) on a dev
//! store of 300 pairs, with the real adapters. For each: a statistic does not separate the queries of two present
//! keys, nor those of a present and an absent key; every message has one length whatever the key and whether it is
//! present; the client's first LWE secret is in neither `Public` nor `Query`; and mutated `Public`s and `Answer`s go
//! through the client path (`client_init`, `query`, `recover`) without a panic and without a failure that depends on
//! the key (#113). The distinguisher is rated on the same arms over `MockPir`, which sends its selector in the
//! clear and must be flagged. Statistics are fixed-seed, alpha = 1e-6 (`keyword_pir_testkit::smoke`).
mod common;

use common::{absent, key, store};
use keyword_pir_bff::Bff;
use keyword_pir_bins::HashBins;
use keyword_pir_compose::{GenericReduction, HomomorphicReduction, Interleave, PartiteReduction};
use keyword_pir_core::*;
use keyword_pir_lwe::{Frodo, FrodoPir, LweScheme};
use keyword_pir_testkit::data::rng;
use keyword_pir_testkit::smoke::*;
use keyword_pir_testkit::{MockPir, Tier};
use std::hint::black_box;

const M: usize = 300;
const VALUE_BYTES: usize = 8;
/// Mutations of `Public` and of `Answer` per arm: 400 at the Small and Heavy tiers, 100 by default (each mutated
/// `Public` runs `client_init` and up to four queries, which is most of the cost of a Sigma_part or Sigma_hom arm).
fn rounds() -> u32 {
    Tier::from_env().pick(100, 400, 400)
}

fn built<K: KeywordPir>(k: &K) -> KeywordSetup<K> {
    let mut ctx = BuildCtx::new(Seed::from_u64(1));
    k.setup(&store(M, VALUE_BYTES), &mut ctx, &mut rng(2))
        .expect("setup")
}

fn words_of(bytes: &[u8]) -> Vec<u32> {
    bytes
        .chunks_exact(4)
        .map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]]))
        .collect()
}

/// Rounds and sample size of the distinguisher on the real LWE arms. The default tier runs a small game, so the
/// property is checked on every pull request in a second or two; the Small and Heavy tiers (`KWPIR_TESTKIT_PROFILE`)
/// run the full one (6 rounds of 1500 samples, about 8 s per arm in the test profile). The seeds are the same: the
/// small game draws a prefix of the large one's samples, and the assertion (no rejection at alpha = 1e-6) is the same.
fn real_game() -> (u32, usize) {
    Tier::from_env().pick((3, 300), (6, 1500), (6, 1500))
}

/// The same game with the full configuration, for the control over `MockPir` (its selector in the clear is flagged
/// at any size; the control keeps the full one so its margin does not shrink).
const FULL_GAME: (u32, usize) = (6, 1500);

/// The queries of the key `which` (0 or 1) of `keys`, as words without the leading count word.
fn game<K: KeywordPir>(k: &K, keys: &[Vec<u8>; 2], (trials, n): (u32, usize)) -> Advantage {
    let mut s = built(k);
    advantage(trials, n, &mut |which, tag| {
        let (q, _) = k
            .query(&s.public, &mut s.client, &keys[which], &mut rng(tag))
            .expect("query");
        words_of(&q.to_bytes())[1..].to_vec()
    })
}

fn indistinguishable<K: KeywordPir>(name: &str, k: &K) {
    for (what, keys) in [
        ("two present keys", [key(3), key(211)]),
        ("a present and an absent key", [key(3), absent(0)]),
    ] {
        let adv = game(k, &keys, real_game());
        assert_eq!(
            (adv.alt_rejects, adv.null_rejects),
            (0, 0),
            "{name}: a statistic separates the queries of {what}: {adv:?}"
        );
    }
}

fn shape_independent<K: KeywordPir>(name: &str, k: &K) {
    let mut s = built(k);
    let mut shapes = std::collections::BTreeSet::new();
    for i in 0..24usize {
        let present = i % 2 == 0;
        let kk = if present { key(i) } else { absent(i) };
        let (q, st) = k
            .query(&s.public, &mut s.client, &kk, &mut rng(i as u64))
            .expect("query");
        let a = k.answer(&s.public, &s.server, &q).expect("answer");
        let got = k
            .recover(&s.public, &mut s.client, st, &a)
            .expect("recover");
        if present {
            assert_eq!(
                got.as_deref(),
                Some(&common::value(i, VALUE_BYTES)[..]),
                "{name}: present key {i}"
            );
        } else {
            assert!(got.is_none(), "{name}: absent key {i} decoded");
        }
        shapes.insert((
            q.encoded_len(),
            q.payload_len(),
            a.encoded_len(),
            a.payload_len(),
        ));
    }
    assert_eq!(
        shapes.len(),
        1,
        "{name}: message lengths depend on the key or on its presence: {shapes:?}"
    );
}

/// The first draw of the client rng is the first instance's Frodo secret (`engine::query`).
fn no_secret_in_public<K: KeywordPir>(name: &str, k: &K, n: usize) {
    let mut s = built(k);
    let public = s.public.to_bytes();
    for tag in [21u64, 22] {
        let mut secret = vec![0u32; n];
        Frodo::sample_secret(&mut rng(tag), &mut secret);
        let neg: Vec<u32> = secret.iter().map(|x| x.wrapping_neg()).collect();
        let (q, _) = k
            .query(&s.public, &mut s.client, &key(7), &mut rng(tag))
            .expect("query");
        let qb = q.to_bytes();
        let mut planted = public.clone();
        planted.extend(secret.iter().flat_map(|x| x.to_le_bytes()));
        assert!(contains_window(&planted, &secret, 8), "search control");
        for (what, hay) in [("Public", &public), ("Query", &qb)] {
            assert!(
                !contains_window(hay, &secret, 8),
                "{name}: the secret occurs in the {what}"
            );
            assert!(
                !contains_window(hay, &neg, 8),
                "{name}: the negated secret occurs in the {what}"
            );
        }
    }
}

/// A server controls `pp` and the answer: mutated `Public`s go through `client_init`, `query` and `recover` for
/// present and absent keys, mutated answers through `recover`. Nothing may panic, and a `Public` that
/// `client_init` accepts must not make `query` succeed for some keys only (#113). A wrong value is not asserted: a
/// malicious `pp` can claim any value.
fn client_path_hardening<K: KeywordPir>(name: &str, k: &K) {
    let mut s = built(k);
    let keys = [key(3), key(40), absent(1), absent(2)];
    let honest: Vec<K::Answer> = keys
        .iter()
        .map(|kk| {
            let (q, _) = k.query(&s.public, &mut s.client, kk, &mut rng(5)).unwrap();
            k.answer(&s.public, &s.server, &q).unwrap()
        })
        .collect();
    let h =
        wire_hardening::<K::Public, _>(name, &mut rng(20), &s.public.to_bytes(), rounds(), |pp| {
            black_box(k.cost(pp).ok());
            black_box(k.bounds(pp).ok());
            if k.client_init(pp).is_err() {
                return;
            }
            let mut outcomes = std::collections::BTreeSet::new();
            for (kk, a) in keys.iter().zip(&honest) {
                let Ok(mut client) = k.client_init(pp) else {
                    return;
                };
                let r = k.query(pp, &mut client, kk, &mut rng(5));
                outcomes.insert(r.is_ok());
                if let Ok((_, st)) = r {
                    black_box(k.recover(pp, &mut client, st, a).ok());
                }
            }
            assert!(
                outcomes.len() == 1,
                "{name}: a Public that client_init accepts lets query succeed for some keys only"
            );
        });
    assert!(h.rejected > 0, "{name}: {h:?}");
    wire_hardening::<K::Answer, _>(name, &mut rng(21), &honest[0].to_bytes(), rounds(), |a| {
        let mut client = k.client_init(&s.public).unwrap();
        let (_, st) = k
            .query(&s.public, &mut client, &keys[0], &mut rng(5))
            .unwrap();
        black_box(k.recover(&s.public, &mut client, st, a).ok());
    });
}

fn lwe() -> keyword_pir_lwe::LwePir<Frodo> {
    FrodoPir::tiny()
}

fn bins() -> HashBins {
    HashBins::new(8.0, 32).expect("bins")
}

fn bff() -> Interleave<Bff> {
    Interleave::new(Bff::new(3, 32).expect("bff"))
}

/// The LWE dimension of the toy PIR, for the secret.
fn n() -> usize {
    64
}

#[test]
fn smoke_sigma_gen_arm() {
    let k = GenericReduction::new(lwe(), bins());
    indistinguishable("Sigma_gen", &k);
    shape_independent("Sigma_gen", &k);
    no_secret_in_public("Sigma_gen", &k, n());
    client_path_hardening("Sigma_gen", &k);
}

#[test]
fn smoke_sigma_part_arm() {
    let k = PartiteReduction::new(lwe(), bff());
    indistinguishable("Sigma_part", &k);
    shape_independent("Sigma_part", &k);
    no_secret_in_public("Sigma_part", &k, n());
    client_path_hardening("Sigma_part", &k);
}

#[test]
fn smoke_sigma_hom_arm() {
    let k = HomomorphicReduction::new(lwe(), bff()).expect("hom");
    indistinguishable("Sigma_hom", &k);
    shape_independent("Sigma_hom", &k);
    no_secret_in_public("Sigma_hom", &k, n());
    client_path_hardening("Sigma_hom", &k);
}

/// Negative control: over `MockPir`, which sends its selector in the clear, the same game flags every arm.
#[test]
fn the_distinguisher_flags_the_arms_over_mockpir() {
    for (name, adv) in [
        (
            "Sigma_gen",
            game(
                &GenericReduction::new(MockPir::new(8), bins()),
                &[key(3), key(211)],
                FULL_GAME,
            ),
        ),
        (
            "Sigma_part",
            game(
                &PartiteReduction::new(MockPir::new(8), bff()),
                &[key(3), key(211)],
                FULL_GAME,
            ),
        ),
        (
            "Sigma_hom",
            game(
                &HomomorphicReduction::new(MockPir::new(8), bff()).expect("hom"),
                &[key(3), key(211)],
                FULL_GAME,
            ),
        ),
    ] {
        assert!(
            adv.value() > 0.99,
            "{name}: MockPir arm not flagged: {adv:?}"
        );
    }
}

//! These are sanity checks, not security proofs.
//!
//! Smoke tests for the typed Sigma_lane arm of the zoo, `LinearReduction<LwePir<Frodo>, LanePlacement<RibbonLanes<u128>>>`
//! at the toy LWE parameters (n = 64, kappa = 8) on a dev store of 300 pairs. The distinguisher is rated by the same arm
//! over `MockPir`, which sends its selector in the clear and must be flagged with advantage above 0.99 (the zero-error
//! `LeakyLwe` control is in `keyword-pir-lwe`'s smoke tests). Statistics are fixed-seed, alpha = 1e-6
//! (`keyword_pir_testkit::smoke`).
mod common;

use common::{absent, key, store};
use keyword_pir_compose::{LanePlacement, LinearReduction};
use keyword_pir_core::lane::RhoPolicy;
use keyword_pir_core::rand_core::SeedableRng;
use keyword_pir_core::*;
use keyword_pir_lwe::{Frodo, FrodoPir, LwePir, LweScheme};
use keyword_pir_ribbon::RibbonLanes;
use keyword_pir_testkit::MockPir;
use keyword_pir_testkit::smoke::*;
use keyword_pir_testkit::stats::ALPHA;
use rand_chacha::ChaCha20Rng;

const M: usize = 300;
const VALUE_BYTES: usize = 8;

type Adapter = LanePlacement<RibbonLanes<u128>>;

fn rng(seed: u64) -> ChaCha20Rng {
    ChaCha20Rng::seed_from_u64(seed)
}

fn adapter() -> Adapter {
    LanePlacement::any_lane(
        RibbonLanes::<u128>::new(),
        4,
        0,
        RhoPolicy::FitSquare { fill: 0.99 },
    )
    .expect("adapter")
}

fn lwe() -> LwePir<Frodo> {
    FrodoPir::tiny()
}

fn red<P: LinearAnswerPir>(pir: P) -> LinearReduction<P, Adapter> {
    LinearReduction::new(pir, adapter()).expect("reduction")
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

fn game<K: KeywordPir>(k: &K) -> Advantage {
    let mut s = built(k);
    advantage(6, 2000, &mut |which, tag| {
        let (q, _) = k
            .query(&s.public, &mut s.client, &key(which), &mut rng(tag))
            .expect("query");
        words_of(&q.to_bytes())[1..].to_vec() // drop the leaf count: constant framing
    })
}

#[test]
fn smoke_query_indistinguishable() {
    let k = red(lwe());
    let adv = game(&k);
    assert_eq!(
        (adv.alt_rejects, adv.null_rejects),
        (0, 0),
        "a statistic separates the queries of two keys: {adv:?}"
    );
    // The query is uniform bytes.
    let mut s = built(&k);
    let words: Vec<u32> = (0..2000u64)
        .flat_map(|t| {
            let (q, _) = k
                .query(
                    &s.public,
                    &mut s.client,
                    &key(usize::try_from(t).unwrap() % M),
                    &mut rng(900_000 + t),
                )
                .expect("query");
            q.as_slice().to_vec()
        })
        .collect();
    let p = chi2_uniform_p(&byte_hist(&words));
    assert!(p >= ALPHA, "query bytes are not uniform, p = {p:e}");
    // Negative control: the same arm over MockPir.
    let adv = game(&red(MockPir::new(8)));
    assert!(adv.value() > 0.99, "MockPir arm not flagged: {adv:?}");
}

#[test]
fn smoke_shape_independent() {
    let k = red(lwe());
    let mut s = built(&k);
    let mut shapes = std::collections::BTreeSet::new();
    for i in 0..40usize {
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
            assert_eq!(got.as_deref(), Some(&common::value(i, VALUE_BYTES)[..]));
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
        "message lengths depend on the key: {shapes:?}"
    );
    // Answer runs once on one matrix whatever the key: its length is that of the built cost.
    let cost = k.cost(&s.public).expect("cost");
    assert_eq!((cost.queries, cost.answers), (1, 1));
}

#[test]
fn smoke_no_secret_in_public() {
    let k = red(lwe());
    let mut s = built(&k);
    let public = s.public.to_bytes();
    let n = usize::try_from(s.public.pir.lwe_dim()).expect("n");
    let mut queries = Vec::new();
    for tag in [21u64, 22] {
        // The Frodo secret is the first draw of the client rng (`engine::query`).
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
                "the secret occurs in the {what}"
            );
            assert!(
                !contains_window(hay, &neg, 8),
                "the negated secret occurs in the {what}"
            );
        }
        queries.push(q);
    }
    let same = queries[0]
        .as_slice()
        .iter()
        .zip(queries[1].as_slice())
        .filter(|(a, b)| a == b)
        .count();
    assert_eq!(
        same, 0,
        "{same} words repeat across two queries for one key"
    );
}

#[test]
fn smoke_wire_hardening() {
    let k = red(lwe());
    let mut s = built(&k);
    let (q, st) = k
        .query(&s.public, &mut s.client, &key(3), &mut rng(1))
        .expect("query");
    let a = k.answer(&s.public, &s.server, &q).expect("answer");
    drop(st);
    type Pp = <LinearReduction<LwePir<Frodo>, Adapter> as KeywordPir>::Public;
    let h = wire_hardening::<Pp, _>(
        "LinearPublic",
        &mut rng(10),
        &s.public.to_bytes(),
        10_000,
        |pp| {
            let _ = k.cost(pp);
            let _ = k.bounds(pp);
        },
    );
    assert!(h.rejected > 0, "{h:?}");
    wire_hardening::<keyword_pir_lwe::LweQuery, _>(
        "LweQuery",
        &mut rng(11),
        &q.to_bytes(),
        10_000,
        |q| {
            let _ = k.answer(&s.public, &s.server, q);
        },
    );
    wire_hardening::<keyword_pir_lwe::LweAnswer, _>(
        "LweAnswer",
        &mut rng(12),
        &a.to_bytes(),
        10_000,
        |_| {},
    );
}

//! These are sanity checks, not security proofs.
//!
//! Smoke tests for `SpiralPir` at its conformance set (`n = 1`, `kappa = 8`). They can catch gross leaks (a
//! query whose bytes depend visibly on the index, a key copied into a public value or a query, a decoder that
//! trusts a count); they say nothing about the hardness of RLWE or about the parameters. Statistics are
//! fixed-seed, at alpha = 1e-6 (`keyword_pir_testkit::smoke`).
//!
//! The negative control keeps the distinguisher honest: `MockPir` sends the row selector in the clear and must be
//! flagged with advantage above 0.99.
use keyword_pir_core::{BuildCtx, IndexPir, PirSetup, Seed, Wire};
use keyword_pir_spiral::{SpiralAnswer, SpiralPir, SpiralPublic, SpiralQuery};
use keyword_pir_testkit::data::{random_cells, rng};
use keyword_pir_testkit::smoke::*;
use keyword_pir_testkit::{MockPir, Tier};

/// Cells of the database: two items of 682 cells of 3 elements (indices 0 and `N - 1` are in different items).
const N: u64 = 683;
/// The full game of the distinguisher: 6 rounds of 400 queries per index (about 12 s for the real PIR in the test
/// profile).
const FULL_GAME: (u32, usize) = (6, 400);
/// Rounds and queries per index and round of the game against the real PIR. The default tier runs a small game
/// (3 rounds of 100, about 1 s); the Small and Heavy tiers (`KWPIR_TESTKIT_PROFILE`) run the full one. The seeds
/// are the same and the assertion (no rejection at alpha = 1e-6) is the same; the negative control over `MockPir`
/// keeps the full game in every tier.
fn real_game() -> (u32, usize) {
    Tier::from_env().pick((3, 100), FULL_GAME, FULL_GAME)
}

/// Coefficients of the query body the distinguisher reads (as `u32` words, after the 32-byte seed).
const WINDOW_WORDS: usize = 64;

fn build<P: IndexPir>(pir: &P, seed: u64, client: u64) -> PirSetup<P> {
    let mut r = rng(seed);
    let db = random_cells(pir.plain_space(), 3, N, &mut r).expect("cells");
    pir.setup(
        db,
        &mut BuildCtx::new(Seed::from_u64(seed)),
        &mut rng(client),
    )
    .expect("setup")
}

fn words_of(bytes: &[u8]) -> Vec<u32> {
    bytes
        .chunks_exact(4)
        .map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]]))
        .collect()
}

fn game<P: IndexPir>(
    pir: &P,
    (trials, queries): (u32, usize),
    words: impl Fn(&P::Query) -> Vec<u32>,
) -> Advantage {
    let mut s = build(pir, 1, 1);
    let last = N - 1;
    advantage(trials, queries, &mut |which, tag| {
        let idx = if which == 0 { 0 } else { last };
        let (q, _) = pir
            .query(&s.public, &mut s.client, idx, &mut rng(tag))
            .expect("query");
        words(&q)
    })
}

fn body_window(q: &SpiralQuery) -> Vec<u32> {
    // 8 seed words, then the coefficients.
    words_of(&q.to_bytes())[8..8 + WINDOW_WORDS].to_vec()
}

#[test]
fn smoke_query_indistinguishable() {
    let pir = SpiralPir::tiny();
    let adv = game(&pir, real_game(), body_window);
    assert_eq!(
        (adv.alt_rejects, adv.null_rejects),
        (0, 0),
        "a statistic separates the queries of two indices: {adv:?}"
    );
    // Negative control: the mock sends the selector in the clear.
    let mock = MockPir::new(8);
    let adv = game(&mock, FULL_GAME, |q| words_of(&q.to_bytes()));
    assert!(adv.value() > 0.99, "MockPir not flagged: {adv:?}");
}

#[test]
fn smoke_shape_independent() {
    let pir = SpiralPir::tiny();
    let mut s = build(&pir, 3, 3);
    let mut shapes = std::collections::BTreeSet::new();
    for idx in [0, 1, 300, 681, 682] {
        let (q, st) = pir
            .query(&s.public, &mut s.client, idx, &mut rng(idx))
            .expect("query");
        let a = pir.answer(&s.public, &s.server, &q).expect("answer");
        shapes.insert((
            q.encoded_len(),
            q.payload_len(),
            a.encoded_len(),
            a.payload_len(),
        ));
        let cell = pir
            .recover(&s.public, &mut s.client, st, &a)
            .expect("recover");
        assert_eq!(cell.len(), 3);
    }
    assert_eq!(
        shapes.len(),
        1,
        "message lengths depend on the index: {shapes:?}"
    );
    let plan = pir.plan_for(&s.public).expect("plan");
    let (_, qp, ae, ap) = *shapes.iter().next().expect("one shape");
    assert_eq!(qp as u64, plan.sizes.query);
    assert_eq!(ap as u64, plan.sizes.answer);
    assert_eq!(ae, ap + 4);
}

#[test]
fn smoke_fresh_randomness_per_query() {
    let pir = SpiralPir::tiny();
    let mut s = build(&pir, 4, 4);
    let query = |s: &mut PirSetup<SpiralPir>, tag: u64| {
        pir.query(&s.public, &mut s.client, 5, &mut rng(tag))
            .expect("query")
            .0
    };
    let (a, b, a2) = (query(&mut s, 11), query(&mut s, 12), query(&mut s, 11));
    assert_eq!(a, a2, "the same rng must give the same query");
    // Two queries for one index under different rngs differ in the seed and in (almost) every coefficient.
    let (wa, wb) = (words_of(&a.to_bytes()), words_of(&b.to_bytes()));
    assert!(wa[..8].iter().zip(&wb[..8]).all(|(x, y)| x != y));
    let same = wa[8..].iter().zip(&wb[8..]).filter(|(x, y)| x == y).count();
    // The 4096 high halves are below 2^24, so a few equal words by chance are fine; hundreds are not.
    assert!(same < 8, "{same} words repeat across two queries");
}

#[test]
fn smoke_no_key_in_public_or_query() {
    let pir = SpiralPir::tiny();
    let mut s = build(&pir, 5, 5);
    let upload = s.server.upload_bytes();
    // The evaluation keys of this client; the first 512 words after the seed (the search is quadratic).
    let needle = words_of(&upload[32..32 + 4 * 512]);
    let pp = s.public.to_bytes();
    let (q, _) = pir
        .query(&s.public, &mut s.client, 7, &mut rng(9))
        .expect("query");
    let qb = q.to_bytes();
    // The search has power: it finds the key once it is planted.
    let mut planted = qb.clone();
    planted.extend(needle.iter().flat_map(|x| x.to_le_bytes()));
    assert!(contains_window(&planted, &needle, 8), "search control");
    for (what, hay) in [("Public", &pp), ("Query", &qb)] {
        assert!(
            !contains_window(hay, &needle, 8),
            "evaluation keys occur in the {what}"
        );
    }
    // The key seed (the first 32 bytes of the upload) does not occur either.
    let seed = words_of(&upload[..32]);
    for (what, hay) in [("Public", &pp), ("Query", &qb)] {
        assert!(
            !contains_window(hay, &seed, 4),
            "the key seed occurs in the {what}"
        );
    }
    // Two clients with the same database and seed have the same `Public` and different keys.
    let t = build(&pir, 5, 6);
    assert_eq!(s.public.to_bytes(), t.public.to_bytes());
    assert_ne!(upload, t.server.upload_bytes());
}

#[test]
fn smoke_wire_hardening() {
    // `Public` is cheap to check; a query and an answer cost one run of `answer` or `recover` each.
    const ROUNDS: u32 = 1500;
    const HEAVY_ROUNDS: u32 = 300;
    let pir = SpiralPir::tiny();
    let mut s = build(&pir, 6, 6);
    let (q, _) = pir
        .query(&s.public, &mut s.client, 3, &mut rng(1))
        .expect("query");
    let a = pir.answer(&s.public, &s.server, &q).expect("answer");
    let (pp_bytes, q_bytes, a_bytes) = (s.public.to_bytes(), q.to_bytes(), a.to_bytes());

    let h =
        wire_hardening::<SpiralPublic, _>("SpiralPublic", &mut rng(10), &pp_bytes, ROUNDS, |pp| {
            let _ = pir.plan_for(pp);
            let _ = pir.sizes(pp);
        });
    assert!(h.rejected > 0, "{h:?}");
    let h = wire_hardening::<SpiralQuery, _>(
        "SpiralQuery",
        &mut rng(11),
        &q_bytes,
        HEAVY_ROUNDS,
        |q| {
            let _ = pir.answer(&s.public, &s.server, q);
        },
    );
    assert!(h.rejected > 0 && h.accepted > 0, "{h:?}");
    let h = wire_hardening::<SpiralAnswer, _>(
        "SpiralAnswer",
        &mut rng(12),
        &a_bytes,
        HEAVY_ROUNDS,
        |a| {
            let (_, st) = pir
                .query(&s.public, &mut s.client, 3, &mut rng(2))
                .expect("query");
            let _ = pir.recover(&s.public, &mut s.client, st, a);
        },
    );
    assert!(h.rejected > 0, "{h:?}");
}

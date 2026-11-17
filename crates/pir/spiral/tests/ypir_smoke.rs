//! These are sanity checks, not security proofs.
//!
//! Smoke tests for `YpirSp` at its conformance set (`kappa = 9`, ring degree 128). They can catch gross leaks (a
//! query whose bytes depend visibly on the index, a decoder that trusts a count); they say nothing about the
//! hardness of RLWE or about the parameters. Statistics are fixed-seed, at alpha = 1e-6 (`keyword_pir_testkit::smoke`).
//!
//! The negative control keeps the distinguisher honest: `MockPir` sends the row selector in the clear and must be
//! flagged with advantage above 0.99.
use keyword_pir_core::{BuildCtx, IndexPir, PirSetup, Seed, Wire};
use keyword_pir_spiral::{YpirSp, YpirSpAnswer, YpirSpPublic, YpirSpQuery};
use keyword_pir_testkit::MockPir;
use keyword_pir_testkit::data::{random_cells, rng};
use keyword_pir_testkit::smoke::*;

/// Cells of the database: 683 cells of 3 elements fill ten rows of 66 cells (indices 0 and `N - 1` are in different rows).
const N: u64 = 683;
/// Queries per index and trial.
const QUERIES: usize = 200;
/// Rounds of the distinguisher game.
const TRIALS: u32 = 6;
/// Words of the query body the distinguisher reads (as `u32` words, after the 8-byte header).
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

fn game<P: IndexPir>(pir: &P, words: impl Fn(&P::Query) -> Vec<u32>) -> Advantage {
    let mut s = build(pir, 1, 1);
    let last = N - 1;
    advantage(TRIALS, QUERIES, &mut |which, tag| {
        let idx = if which == 0 { 0 } else { last };
        let (q, _) = pir
            .query(&s.public, &mut s.client, idx, &mut rng(tag))
            .expect("query");
        words(&q)
    })
}

fn body_window(q: &YpirSpQuery) -> Vec<u32> {
    // 2 header words, then the 7-byte words
    words_of(&q.to_bytes())[2..2 + WINDOW_WORDS].to_vec()
}

#[test]
fn smoke_query_indistinguishable() {
    let pir = YpirSp::tiny();
    let adv = game(&pir, body_window);
    assert_eq!(
        (adv.alt_rejects, adv.null_rejects),
        (0, 0),
        "a statistic separates the queries of two indices: {adv:?}"
    );
    // Negative control: the mock sends the selector in the clear.
    let mock = MockPir::new(8);
    let adv = game(&mock, |q| words_of(&q.to_bytes()));
    assert!(adv.value() > 0.99, "MockPir not flagged: {adv:?}");
}

#[test]
fn smoke_shape_independent() {
    let pir = YpirSp::tiny();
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
    let pir = YpirSp::tiny();
    let mut s = build(&pir, 4, 4);
    let query = |s: &mut PirSetup<YpirSp>, tag: u64| {
        pir.query(&s.public, &mut s.client, 5, &mut rng(tag))
            .expect("query")
            .0
    };
    let (a, b, a2) = (query(&mut s, 11), query(&mut s, 12), query(&mut s, 11));
    assert_eq!(a, a2, "the same rng must give the same query");
    // Two queries for one index under different rngs differ in (almost) every word, keys included.
    let (wa, wb) = (words_of(&a.to_bytes()), words_of(&b.to_bytes()));
    let same = wa[2..].iter().zip(&wb[2..]).filter(|(x, y)| x == y).count();
    assert!(same < 8, "{same} words repeat across two queries");
}

#[test]
fn smoke_wire_hardening() {
    // `Public` is cheap to check; a query and an answer cost one run of `answer` or `recover` each.
    const ROUNDS: u32 = 1500;
    const HEAVY_ROUNDS: u32 = 300;
    let pir = YpirSp::tiny();
    let mut s = build(&pir, 6, 6);
    let (q, _) = pir
        .query(&s.public, &mut s.client, 3, &mut rng(1))
        .expect("query");
    let a = pir.answer(&s.public, &s.server, &q).expect("answer");
    let (pp_bytes, q_bytes, a_bytes) = (s.public.to_bytes(), q.to_bytes(), a.to_bytes());

    let h =
        wire_hardening::<YpirSpPublic, _>("YpirSpPublic", &mut rng(10), &pp_bytes, ROUNDS, |pp| {
            let _ = pir.plan_for(pp);
            let _ = pir.sizes(pp);
        });
    assert!(h.rejected > 0, "{h:?}");
    let h = wire_hardening::<YpirSpQuery, _>(
        "YpirSpQuery",
        &mut rng(11),
        &q_bytes,
        HEAVY_ROUNDS,
        |q| {
            let _ = pir.answer(&s.public, &s.server, q);
        },
    );
    assert!(h.rejected > 0 && h.accepted > 0, "{h:?}");
    let h = wire_hardening::<YpirSpAnswer, _>(
        "YpirSpAnswer",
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

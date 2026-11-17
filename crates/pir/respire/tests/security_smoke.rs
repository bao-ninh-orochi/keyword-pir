//! These are sanity checks, not security proofs.
//!
//! Smoke tests for `RespirePir` at the toy shape of its conformance suite (ring dimension 2048 as in the paper
//! sets, but 64 records). They can catch gross leaks (a query whose bytes depend visibly on the index, key
//! material copied into a public value, a decoder that trusts a length); they say nothing about the hardness of
//! RLWE, and the parameters themselves are provisional (the security ruling is pending). Statistics are
//! fixed-seed, at alpha = 1e-6 (`keyword_pir_testkit::smoke`).
//!
//! The negative control keeps the distinguisher honest: `MockPir` sends the row selector in the clear and must be
//! flagged with advantage above 0.99.
use keyword_pir_core::rand_core::Rng;
use keyword_pir_core::{BuildCtx, IndexPir, PirSetup, Seed, Wire};
use keyword_pir_respire::RespirePir;
use keyword_pir_respire::presets::ToyShape;
use keyword_pir_testkit::MockPir;
use keyword_pir_testkit::data::{random_cells, rng};
use keyword_pir_testkit::smoke::*;

type Toy = RespirePir<ToyShape>;

/// Cells of the toy database (its capacity).
const N: u64 = 64;
/// Queries per set and trials of the distinguisher game.
const QUERIES: usize = 250;
const TRIALS: u32 = 4;

fn words_of(bytes: &[u8]) -> Vec<u32> {
    bytes
        .chunks(4)
        .map(|c| {
            let mut w = [0u8; 4];
            w[..c.len()].copy_from_slice(c);
            u32::from_le_bytes(w)
        })
        .collect()
}

fn build<P: IndexPir>(pir: &P, seed: u64, client_rng: u64) -> PirSetup<P> {
    let mut r = rng(seed);
    let db = random_cells(pir.plain_space(), 2, N, &mut r).expect("cells");
    let mut ctx = BuildCtx::new(Seed::from_u64(seed));
    pir.setup(db, &mut ctx, &mut rng(client_rng))
        .expect("setup")
}

fn game<P: IndexPir>(pir: &P, mut s: PirSetup<P>) -> Advantage {
    advantage(TRIALS, QUERIES, &mut |which, tag| {
        let idx = if which == 0 { 0 } else { N - 1 };
        let (q, _) = pir
            .query(&s.public, &mut s.client, idx, &mut rng(tag))
            .expect("query");
        words_of(&q.to_bytes())
    })
}

#[test]
fn smoke_query_indistinguishable() {
    let pir = Toy::tiny();
    let adv = game(&pir, build(&pir, 1, 1));
    assert_eq!(
        (adv.alt_rejects, adv.null_rejects),
        (0, 0),
        "a statistic separates the queries of two indices: {adv:?}"
    );
    // Negative control: MockPir sends the selector in the clear.
    let mock = MockPir::new(8);
    let adv = game(&mock, build(&mock, 1, 1));
    assert!(adv.value() > 0.99, "MockPir not flagged: {adv:?}");
}

#[test]
fn smoke_shape_independent() {
    let pir = Toy::tiny();
    let mut s = build(&pir, 3, 3);
    let plan = pir.plan_for(&s.public).expect("plan");
    let mut shapes = std::collections::BTreeSet::new();
    for idx in [0, 1, 7, 8, 31, 63] {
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
        assert_eq!(cell.len(), 2);
    }
    assert_eq!(
        shapes.len(),
        1,
        "message lengths depend on the index: {shapes:?}"
    );
    let (qe, qp, ae, ap) = *shapes.iter().next().expect("one shape");
    assert_eq!(
        (qe, qp),
        (plan.sizes.query as usize, plan.sizes.query as usize)
    );
    assert_eq!(
        (ae, ap),
        (plan.sizes.answer as usize, plan.sizes.answer as usize)
    );
}

/// The client key is drawn from the caller's rng in blocks of 32 bytes (`derive_rng`): none of the first draws of the
/// setup rng occurs in `Public`, in a query or in an answer. (The evaluation keys are uploaded, so they are not
/// searched: they are functions of the key, not copies.)
#[test]
fn smoke_no_key_seed_in_the_messages() {
    const WINDOW: usize = 8;
    let pir = Toy::tiny();
    let client_tag = 5u64;
    let mut s = build(&pir, 4, client_tag);
    let mut replay = rng(client_tag);
    let seeds: Vec<Vec<u32>> = (0..8)
        .map(|_| {
            let mut b = [0u8; 32];
            replay.fill_bytes(&mut b);
            words_of(&b)
        })
        .collect();
    let (q, st) = pir
        .query(&s.public, &mut s.client, 5, &mut rng(6))
        .expect("query");
    let a = pir.answer(&s.public, &s.server, &q).expect("answer");
    let _ = pir.recover(&s.public, &mut s.client, st, &a);
    let planted: Vec<u8> = [
        s.public.to_bytes(),
        seeds[0].iter().flat_map(|w| w.to_le_bytes()).collect(),
    ]
    .concat();
    assert!(
        contains_window(&planted, &seeds[0], WINDOW),
        "search control"
    );
    for (what, hay) in [
        ("Public", s.public.to_bytes()),
        ("Query", q.to_bytes()),
        ("Answer", a.to_bytes()),
    ] {
        for (i, seed) in seeds.iter().enumerate() {
            assert!(
                !contains_window(&hay, seed, WINDOW),
                "draw {i} of the setup rng occurs in the {what}"
            );
        }
    }
    // Two queries for one index differ (a fresh encryption each time): not one 32-byte seed repeats.
    let (qa, _) = pir
        .query(&s.public, &mut s.client, 5, &mut rng(11))
        .expect("q");
    let (qb, _) = pir
        .query(&s.public, &mut s.client, 5, &mut rng(12))
        .expect("q");
    let (ba, bb) = (qa.to_bytes(), qb.to_bytes());
    assert_ne!(ba, bb);
    assert_ne!(
        ba[..32],
        bb[..32],
        "the first query seed repeats across queries"
    );
}

#[test]
fn smoke_wire_hardening() {
    const ROUNDS: u32 = 3000;
    // Mutations of a query that still parse are answered: each costs a run of `Answer`, so few rounds.
    const QUERY_ROUNDS: u32 = 40;
    let pir = Toy::tiny();
    let mut s = build(&pir, 5, 5);
    let (q, _) = pir
        .query(&s.public, &mut s.client, 3, &mut rng(1))
        .expect("query");
    let a = pir.answer(&s.public, &s.server, &q).expect("answer");
    let (pp_bytes, q_bytes, a_bytes) = (s.public.to_bytes(), q.to_bytes(), a.to_bytes());

    let h = wire_hardening::<<Toy as IndexPir>::Public, _>(
        "RespirePublic",
        &mut rng(10),
        &pp_bytes,
        ROUNDS,
        |pp| {
            let _ = pir.plan_for(pp);
            let _ = pir.sizes(pp);
            let _ = pir.log2_correctness(pp);
        },
    );
    assert!(h.rejected > 0, "{h:?}");
    let h = wire_hardening::<<Toy as IndexPir>::Query, _>(
        "RespireQuery",
        &mut rng(11),
        &q_bytes,
        QUERY_ROUNDS,
        |q| {
            let _ = pir.answer(&s.public, &s.server, q);
        },
    );
    assert!(h.accepted > 0 && h.rejected > 0, "{h:?}");
    let h = wire_hardening::<<Toy as IndexPir>::Answer, _>(
        "RespireAnswer",
        &mut rng(12),
        &a_bytes,
        ROUNDS,
        |a| {
            let (_, st) = pir
                .query(&s.public, &mut s.client, 3, &mut rng(2))
                .expect("query");
            let _ = pir.recover(&s.public, &mut s.client, st, a);
        },
    );
    assert!(h.rejected > 0, "{h:?}");
}

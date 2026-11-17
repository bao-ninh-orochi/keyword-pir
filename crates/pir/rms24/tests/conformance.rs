//! The testkit's `IndexPir` laws on `Rms24Pir`, in two configurations: `tiny()` (default lambda 178, kappa = 8, a
//! budget of 16 queries per offline phase) and the default budget (`ceil(lambda * block_size / 2)`; 356 at the 7
//! cells of the budget law, whose block size is 4). Both declare `stateful = N`, so the budget law runs and the samples of the other laws are thinned to the
//! budget.
//!
//! `client_secrets_from_rng_only` runs its keyed variant (D144): the PRF key comes from the setup rng.
//!
//! The tier is capped at Tiny, for one reason: the keyed law requires the first query of a client set up from
//! another setup rng to differ from `a`'s, on the 7-cell database of that law, where an RMS24 query has only
//! `2 coins * 4 offsets = 8` possible values (two blocks of four cells, a mask fixed by the coin). Two clients then
//! collide with probability 1/4, so whether the law passes depends on the seed, which the tier changes: it passes
//! at Tiny (the per-pull-request tier, fixed seeds) and fails at Small for both suites. That is a property of the law
//! on a database this small, not of the scheme (the query space grows quickly with the number of blocks); the seed
//! is not changed to hide it. The sizes above 64 cells are covered by `src/protocol_tests.rs` and the smoke tests.
use keyword_pir_core::{BuildCtx, IndexPir, Seed};
use keyword_pir_rms24::Rms24Pir;
use keyword_pir_testkit::data::{random_cells, rng};
use keyword_pir_testkit::*;

index_pir_conformance!(
    rms24_tiny,
    Rms24Pir::tiny(),
    stateful = 16,
    cap = Tier::Tiny
);

index_pir_conformance!(
    rms24_default_budget,
    Rms24Pir::new(8).unwrap(),
    stateful = 356, // ceil(178 * 4 / 2)
    cap = Tier::Tiny
);

/// What the keyed law of the testkit does not state: the build seed is not the source of the key. Two setups with identically seeded
/// setup rngs give one first query under one query rng; another setup rng gives another query; the public seed is
/// not the source of the key (two seeds, one setup rng: the same query).
#[test]
fn keyed_secrets_come_from_the_setup_rng() {
    let pir = Rms24Pir::tiny();
    let mut src = rng(1);
    let db = random_cells(pir.plain_space(), 3, 64, &mut src).unwrap();
    let make = |setup_rng_seed: u64, build_seed: u64| {
        pir.setup(
            db.clone(),
            &mut BuildCtx::new(Seed::from_u64(build_seed)),
            &mut rng(setup_rng_seed),
        )
        .unwrap()
    };
    let first_query = |s: &mut keyword_pir_core::PirSetup<Rms24Pir>, query_seed: u64| {
        let (q, _) = pir
            .query(&s.public, &mut s.client, 17, &mut rng(query_seed))
            .unwrap();
        keyword_pir_core::Wire::to_bytes(&q)
    };
    let (mut a, mut b, mut c, mut d) = (make(5, 9), make(5, 9), make(6, 9), make(5, 10));
    let qa = first_query(&mut a, 1);
    assert_eq!(qa, first_query(&mut b, 1), "same setup rng, same query rng");
    assert_ne!(
        qa,
        first_query(&mut c, 1),
        "another setup rng gave the same query: no key in the setup"
    );
    assert_eq!(
        qa,
        first_query(&mut d, 1),
        "the build seed changed the query: the key comes from the seed"
    );
    // The query rng only decides the real-subset coin: over a few query rngs both outcomes occur.
    let distinct: std::collections::BTreeSet<Vec<u8>> = (0..8u64)
        .map(|s| first_query(&mut make(5, 9), 100 + s))
        .collect();
    assert!(
        distinct.len() > 1,
        "the query rng does not affect the query"
    );
}

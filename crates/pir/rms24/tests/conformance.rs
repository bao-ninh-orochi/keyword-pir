//! The testkit's `IndexPir` laws on `Rms24Pir`, in two configurations: `tiny()` (lambda = 128, kappa = 8, a budget of
//! 16 queries per offline phase) and the default budget (`lambda * block_size`; 512 at the 7 cells of the budget
//! law). Both declare `stateful = N`, so the budget law runs and the samples of the other laws are thinned to the
//! budget.
//!
//! One law is skipped, with its reason: `client_secrets_from_rng_only` sets up clients `a` and `b` from one
//! advancing rng and requires their first queries under one query rng to be identical. The RMS24 client draws its PRF
//! key (and the extra indices of its hints) from the setup rng, as the author's ruling P8 requires, so two setups
//! of one rng stream give two different keys, hence different hints and different queries. The keyed variant of that
//! law (two setup rngs seeded alike give one query; another setup rng gives another) is
//! `keyed_secrets_come_from_the_setup_rng` below.
//!
//! The tier is capped at Small: at the Heavy tier N = 65536 means 2^16 hints of 256 blocks each per setup, minutes
//! per database in a test profile.
use keyword_pir_core::{BuildCtx, IndexPir, Seed};
use keyword_pir_rms24::Rms24Pir;
use keyword_pir_testkit::data::{random_cells, rng};
use keyword_pir_testkit::*;

const SKIP_S2: &str = "the PRF key comes from the setup rng (ruling P8), so clients of one rng stream differ; see keyed_secrets_come_from_the_setup_rng";

index_pir_conformance!(
    rms24_tiny,
    Rms24Pir::tiny(),
    stateful = 16,
    cap = Tier::Small,
    skip = [("client_secrets_from_rng_only", SKIP_S2)]
);

index_pir_conformance!(
    rms24_default_budget,
    Rms24Pir::new(8).unwrap(),
    stateful = 512,
    cap = Tier::Small,
    skip = [("client_secrets_from_rng_only", SKIP_S2)]
);

/// The keyed form of law S2, for a client whose secret key is drawn in setup: two setups with identically seeded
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

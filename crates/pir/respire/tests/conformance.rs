//! The testkit's `IndexPir` laws on the toy shape (8, 1). `Caps::CLIENT_KEYS` switches on the keyed variants of
//! S1 and S2 and the law `upload_matches_caps`. The tier is capped at Tiny: the shape holds 64 records, exactly the
//! largest size of the Tiny tier and fewer than the cells of the Small tier.
//!
//! `edge_errors` answers about 300 mutants of a valid query (one run of `Answer`, about 0.1 s, each), which is 30 s
//! of the file in the test profile. The default tier skips the testkit's check and runs
//! `edge_errors_with_fewer_mutants` instead, the same law (an index past the arrangement, `N = 0`, another
//! plaintext space and malformed queries are errors, never panics) with 40 random mutants; the Small and Heavy
//! tiers (`KWPIR_TESTKIT_PROFILE`) run the testkit's check.
use keyword_pir_core::{BuildCtx, CellArray, IndexPir, PlainSpace, Seed, Wire};
use keyword_pir_respire::RespirePir;
use keyword_pir_respire::presets::ToyShape;
use keyword_pir_testkit::data::{no_panic, random_cells, rng};
use keyword_pir_testkit::smoke::mutate;
use keyword_pir_testkit::*;

fn pir() -> RespirePir<ToyShape> {
    RespirePir::<ToyShape>::tiny()
}

index_pir_conformance!(
    respire_toy,
    pir(),
    cap = Tier::Tiny,
    skip = Tier::from_env().pick(
        vec![(
            "edge_errors",
            "runs as edge_errors_with_fewer_mutants (30 s with the testkit's 300 mutants)"
        )],
        vec![],
        vec![]
    )
);

/// Elements per cell, as in the testkit's check.
const W: u32 = 3;

fn setup(
    p: &RespirePir<ToyShape>,
    src: CellArray,
    seed: u64,
    r: &mut impl keyword_pir_core::rand_core::CryptoRng,
) -> keyword_pir_core::Result<keyword_pir_core::PirSetup<RespirePir<ToyShape>>> {
    p.setup(src, &mut BuildCtx::new(Seed::from_u64(seed)), r)
}

#[test]
fn edge_errors_with_fewer_mutants() {
    if Tier::from_env() != Tier::Tiny {
        return; // the conformance suite runs the full check
    }
    let p = pir();
    let space = p.plain_space();
    let mut r = rng(1);
    let src = random_cells(space, W, 7, &mut r).expect("cells");
    let mut s = setup(&p, src, 1, &mut r).expect("setup");
    let cells = p.plan_for(&s.public).expect("plan").arrangement.cells();
    for bad in [cells, cells + 1, u64::MAX] {
        match no_panic(|| p.query(&s.public, &mut s.client, bad, &mut r).map(|_| ())) {
            None => panic!("query({bad}) panicked"),
            Some(Ok(())) => panic!("query({bad}) was accepted"),
            Some(Err(_)) => {}
        }
    }
    // N = 0 and a foreign plaintext space.
    let empty = CellArray::zeros(space, W, 0).expect("empty");
    match no_panic(|| setup(&p, empty, 1, &mut r).map(|_| ())) {
        None => panic!("setup of N = 0 panicked"),
        Some(Ok(())) => panic!("setup of N = 0 succeeded"),
        Some(Err(_)) => {}
    }
    let other = PlainSpace::pow2(if space.kappa() == 1 { 2 } else { 1 }).expect("space");
    let foreign = random_cells(other, W, 4, &mut r).expect("cells");
    match no_panic(|| setup(&p, foreign, 1, &mut r).map(|_| ())) {
        None => panic!("setup in another space panicked"),
        Some(Ok(())) => panic!("setup in another space succeeded"),
        Some(Err(_)) => {}
    }
    // Malformed queries must not panic `Answer`: well-formed queries of other instances (other numbers of
    // rows), and byte-level mutants of a valid query.
    let mut malformed = Vec::new();
    for n in [1u64, 64] {
        let foreign = random_cells(space, W, n, &mut r).expect("cells");
        let mut o = setup(&p, foreign, 7, &mut r).expect("setup");
        let (q, _) = p.query(&o.public, &mut o.client, 0, &mut r).expect("query");
        malformed.push((format!("a query of another instance (N = {n})"), q));
    }
    let (valid, _) = p.query(&s.public, &mut s.client, 0, &mut r).expect("query");
    let bytes = valid.to_bytes();
    let mut reached = 0;
    for i in 0..40 {
        let mut m = rng(100 + i);
        if let Ok(q) =
            <RespirePir<ToyShape> as IndexPir>::Query::from_bytes(&mutate(&mut m, &bytes))
        {
            reached += 1;
            malformed.push((format!("mutant {i} of a valid query"), q));
        }
    }
    assert!(
        reached > 0,
        "no mutant of a valid query parsed, so the malformed-query half never reached Answer"
    );
    for (what, q) in &malformed {
        assert!(
            no_panic(|| p.answer(&s.public, &s.server, q).map(|_| ())).is_some(),
            "answer on {what} panicked"
        );
    }
}

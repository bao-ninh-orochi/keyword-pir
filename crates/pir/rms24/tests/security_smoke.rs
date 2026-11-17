//! These are sanity checks, not security proofs.
//!
//! Smoke tests for `Rms24Pir`. They can catch gross leaks (a query whose mask or offsets depend visibly on the
//! index, a decoder that trusts a count, an unbalanced subset); they say nothing about the PRF or about the RMS24
//! proof. Statistics are fixed-seed, at alpha = 1e-6 (`keyword_pir_testkit::smoke`).
//!
//! What the server sees of a query is a mask and an array of offsets. RMS24's privacy argument (Lemma 2 of the
//! paper) is that the mask is uniform over the masks with `num_blocks / 2` bits set, whatever the index, and the
//! offsets are PRF outputs (or the uniform offset of the extra index). The tests check exactly those marginals on the
//! implementation, with the distinguisher of the other crates, and with negative controls that must be flagged: a
//! `MockPir` that sends the index in the clear and a mask whose real-subset coin is fixed.
//!
//! The PRF key never appearing in a message is checked inside the crate (`protocol_tests::smoke_no_key_in_wire`),
//! which can read the key.
use keyword_pir_core::{BuildCtx, IndexPir, PirSetup, Seed, Wire};
use keyword_pir_rms24::{Rms24Answer, Rms24Pir, Rms24Public, Rms24Query};
use keyword_pir_testkit::data::{random_cells, rng};
use keyword_pir_testkit::smoke::{advantage, chi2_sf, mutate, wire_hardening};
use keyword_pir_testkit::stats::ALPHA;
use keyword_pir_testkit::{MockPir, Tier};

/// Queries one client serves before the sampler builds a new one. A client's hints that contain a given index are
/// consumed one per query, so 25 queries stay well below the roughly 80 hints that contain it at N = 64.
const PER_CLIENT: usize = 25;

fn build(pir: &Rms24Pir, n: u64, seed: u64) -> PirSetup<Rms24Pir> {
    let mut r = rng(seed);
    let db = random_cells(pir.plain_space(), 1, n, &mut r).expect("cells");
    pir.setup(db, &mut BuildCtx::new(Seed::from_u64(seed)), &mut r)
        .expect("setup")
}

/// A source of queries for one index that sets up a fresh client every `PER_CLIENT` queries.
struct Source {
    pir: Rms24Pir,
    n: u64,
    clients: [Option<(PirSetup<Rms24Pir>, usize)>; 2],
}

impl Source {
    fn new(n: u64) -> Self {
        Source {
            pir: Rms24Pir::new(8).expect("kappa"),
            n,
            clients: [None, None],
        }
    }

    /// One query for index `idx(which)` from the current client of `which`, with query rng seeded by `tag`.
    fn query(&mut self, which: usize, index: u64, tag: u64) -> Rms24Query {
        let fresh = !matches!(&self.clients[which], Some((_, used)) if *used < PER_CLIENT);
        if fresh {
            self.clients[which] = Some((build(&self.pir, self.n, 1_000_000 + tag), 0));
        }
        let (s, used) = self.clients[which].as_mut().expect("client");
        *used += 1;
        self.pir
            .query(&s.public, &mut s.client, index, &mut rng(tag))
            .expect("query")
            .0
    }
}

/// The words of a query: one per mask byte, one per offset.
fn words(q: &Rms24Query) -> Vec<u32> {
    q.mask()
        .iter()
        .map(|&b| u32::from(b))
        .chain(q.offsets().iter().map(|&o| u32::from(o)))
        .collect()
}

const N: u64 = 64;
/// Rounds and queries per set of the full distinguisher game (about 3.5 s per game over the real PIR in the test
/// profile: a client is set up every `PER_CLIENT` queries).
const FULL_GAME: (u32, usize) = (4, 600);
/// The game against the real PIR: the default tier plays a small one (2 rounds of 200 queries, about 0.5 s); the
/// Small and Heavy tiers (`KWPIR_TESTKIT_PROFILE`) play the full one. The seeds and the assertion (no rejection at
/// alpha = 1e-6) are the same, and the negative controls keep the full game in every tier.
fn real_game() -> (u32, usize) {
    Tier::from_env().pick((2, 200), FULL_GAME, FULL_GAME)
}

#[test]
fn smoke_query_indistinguishable() {
    // Blocks of 8 entries: index 0 is in block 0 at offset 0, index 63 in block 7 at offset 7.
    let (trials, queries) = real_game();
    let mut src = Source::new(N);
    let adv = advantage(trials, queries, &mut |which, tag| {
        let index = if which == 0 { 0 } else { N - 1 };
        words(&src.query(which, index, tag))
    });
    assert_eq!(
        (adv.alt_rejects, adv.null_rejects),
        (0, 0),
        "a statistic separates the queries of two indices: {adv:?}"
    );

    // Negative control 1: MockPir sends the index in the clear.
    let mock = MockPir::new(8);
    let mut s = {
        let mut r = rng(1);
        let db = random_cells(mock.plain_space(), 1, N, &mut r).expect("cells");
        mock.setup(db, &mut BuildCtx::new(Seed::from_u64(1)), &mut r)
            .expect("setup")
    };
    let adv = advantage(FULL_GAME.0, FULL_GAME.1, &mut |which, tag| {
        let index = if which == 0 { 0 } else { N - 1 };
        let (q, _) = mock
            .query(&s.public, &mut s.client, index, &mut rng(tag))
            .expect("query");
        q.to_bytes().iter().map(|&b| u32::from(b)).collect()
    });
    assert!(adv.value() > 0.99, "MockPir not flagged: {adv:?}");

    // Negative control 2: the real-subset coin is fixed, so the bit of the queried block is always 0 (the leak a
    // missing coin would cause): complement the mask whenever that bit is 1.
    let mut src = Source::new(N);
    let adv = advantage(FULL_GAME.0, FULL_GAME.1, &mut |which, tag| {
        let index = if which == 0 { 0 } else { N - 1 };
        let q = src.query(which, index, tag);
        let block = usize::try_from(index / 8).expect("block");
        let flip = (q.mask()[block / 8] >> (block % 8)) & 1 == 1;
        let mut w = words(&q);
        if flip {
            w[0] = !w[0] & 0xFF; // nb = 8: one mask byte
        }
        w
    });
    assert!(adv.value() > 0.99, "fixed-coin mask not flagged: {adv:?}");
}

/// Lemma 2 of the paper on the implementation: at `num_blocks = 4` the mask is uniform over the six masks of weight
/// 2 and the two offsets are uniform over the 16 pairs, whatever the index (the first and the last block, offset 0
/// and offset 3). Chi-square at alpha = 1e-6.
#[test]
fn smoke_mask_and_offsets_uniform_for_every_index() {
    const NB4: u64 = 16; // block size 4, four blocks
    const QUERIES4: usize = 3000;
    let mut src = Source::new(NB4);
    for (k, index) in [0u64, 5, 15].into_iter().enumerate() {
        let mut masks = [0u64; 16];
        let mut pairs = [0u64; 16];
        for t in 0..QUERIES4 {
            let q = src.query(k % 2, index, 7_000 + (k * QUERIES4 + t) as u64);
            assert_eq!(q.mask().len(), 1);
            assert_eq!(q.mask()[0].count_ones(), 2, "mask weight");
            assert!(q.mask()[0] < 16, "bits beyond num_blocks");
            masks[usize::from(q.mask()[0])] += 1;
            let o = q.offsets();
            assert_eq!(o.len(), 2);
            assert!(o.iter().all(|&x| x < 4), "offset out of range");
            pairs[usize::from(o[0]) * 4 + usize::from(o[1])] += 1;
        }
        let chi2 = |counts: &[u64], cells: &[usize]| {
            let e = QUERIES4 as f64 / cells.len() as f64;
            let stat: f64 = cells
                .iter()
                .map(|&c| (counts[c] as f64 - e).powi(2) / e)
                .sum();
            chi2_sf(stat, (cells.len() - 1) as f64)
        };
        let weight2: Vec<usize> = (0..16).filter(|m: &usize| m.count_ones() == 2).collect();
        let all: Vec<usize> = (0..16).collect();
        let (pm, po) = (chi2(&masks, &weight2), chi2(&pairs, &all));
        assert!(pm >= ALPHA, "index {index}: mask not uniform (p = {pm:e})");
        assert!(
            po >= ALPHA,
            "index {index}: offsets not uniform (p = {po:e})"
        );
    }
}

#[test]
fn smoke_shape_independent() {
    let pir = Rms24Pir::new(8).expect("kappa");
    let mut s = build(&pir, N, 3);
    let plan = pir.plan_for(&s.public).expect("plan");
    let mut shapes = std::collections::BTreeSet::new();
    for idx in 0..N {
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
        assert_eq!(cell.len(), 1);
    }
    assert_eq!(
        shapes.len(),
        1,
        "message lengths depend on the index: {shapes:?}"
    );
    let (_, q_pay, _, a_pay) = *shapes.iter().next().expect("one shape");
    assert_eq!(
        (q_pay as u64, a_pay as u64),
        (plan.sizes.query, plan.sizes.answer)
    );
}

/// The server's whole view of a query is `(mask, offsets)`: the queried index is not a field of it, and the public
/// parameters are the same bytes whatever is queried.
#[test]
fn smoke_server_view_is_mask_and_offsets_only() {
    let pir = Rms24Pir::new(8).expect("kappa");
    let mut s = build(&pir, N, 4);
    let pp_before = s.public.to_bytes();
    let (q, _) = pir
        .query(&s.public, &mut s.client, 40, &mut rng(1))
        .expect("query");
    let nb = 8usize;
    assert_eq!(
        q.encoded_len(),
        8 + nb.div_ceil(8) + 8 + 2 * (nb / 2),
        "a query is two length-prefixed vectors and nothing else"
    );
    assert_eq!(s.public.to_bytes(), pp_before);
}

#[test]
fn smoke_wire_hardening() {
    const ROUNDS: u32 = 5_000;
    let pir = Rms24Pir::new(8).expect("kappa");
    let mut s = build(&pir, N, 5);
    let (q, _) = pir
        .query(&s.public, &mut s.client, 3, &mut rng(1))
        .expect("query");
    let a = pir.answer(&s.public, &s.server, &q).expect("answer");
    let (pp_bytes, q_bytes, a_bytes) = (s.public.to_bytes(), q.to_bytes(), a.to_bytes());

    let h =
        wire_hardening::<Rms24Public, _>("Rms24Public", &mut rng(10), &pp_bytes, ROUNDS, |pp| {
            let _ = pir.plan_for(pp);
            let _ = pir.sizes(pp);
            let _ = pir.log2_correctness(pp);
            let _ = pir.client_init(pp);
        });
    assert!(h.rejected > 0, "{h:?}");
    let h = wire_hardening::<Rms24Query, _>("Rms24Query", &mut rng(11), &q_bytes, ROUNDS, |q| {
        let _ = pir.answer(&s.public, &s.server, q);
    });
    assert!(h.accepted > 0 && h.rejected > 0, "{h:?}");
    wire_hardening::<Rms24Answer, _>("Rms24Answer", &mut rng(12), &a_bytes, ROUNDS, |a| {
        let mut c = build(&pir, N, 5);
        let (_, st) = pir
            .query(&c.public, &mut c.client, 3, &mut rng(2))
            .expect("query");
        let _ = pir.recover(&c.public, &mut c.client, st, a);
    });
    // Mutated query bytes never panic the server, whatever decodes.
    let mut r = rng(13);
    for _ in 0..ROUNDS {
        if let Ok(m) = Rms24Query::from_bytes(&mutate(&mut r, &q_bytes)) {
            let _ = pir.answer(&s.public, &s.server, &m);
        }
    }
}

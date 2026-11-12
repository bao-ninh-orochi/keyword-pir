//! These are sanity checks, not security proofs.
//!
//! Smoke tests for `LwePir` (both flavors) at the toy parameters of its conformance suite (n = 64, kappa = 8). They
//! can catch gross leaks (a query whose bytes depend visibly on the index, a secret copied into a public value, a
//! decoder that trusts a count); they say nothing about the hardness of LWE. Statistics are fixed-seed, at
//! alpha = 1e-6 (`keyword_pir_testkit::smoke`).
//!
//! The negative controls keep the distinguisher honest. `MockPir` sends the row selector in the clear, and
//! `LeakyLwe` is an LWE whose secret and error are both zero, so `qu = Delta * u_row`. Both must be flagged with
//! advantage above 0.99. A zero error alone is not visible to marginal statistics (`A s` is uniform whatever the
//! error), so the control also zeroes the secret; detecting a bare `e = 0` needs the public matrix and `rho > n`.
use keyword_pir_core::rand_core::SeedableRng;
use keyword_pir_core::*;
use keyword_pir_erased::erase;
use keyword_pir_lwe::{
    Centering, ErrorDist, Frodo, FrodoPir, LweAnswer, LwePir, LwePublic, LweQuery, LweScheme,
    ShapePolicy, Simple, SimplePir,
};
use keyword_pir_testkit::MockPir;
use keyword_pir_testkit::data::random_cells;
use keyword_pir_testkit::smoke::*;
use keyword_pir_testkit::stats::ALPHA;
use rand_chacha::ChaCha20Rng;

/// Cells of the toy database.
const N: u64 = 64;
/// Queries per index and trial.
const QUERIES: usize = 2000;
/// Rounds of the distinguisher game.
const TRIALS: u32 = 6;

fn rng(seed: u64) -> ChaCha20Rng {
    ChaCha20Rng::seed_from_u64(seed)
}

fn words_of(bytes: &[u8]) -> Vec<u32> {
    bytes
        .chunks_exact(4)
        .map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]]))
        .collect()
}

/// The zero-secret, zero-error LWE: the same shape as `frodo` (its own wire id), and `qu = Delta * u_row` in the clear.
#[derive(Clone, Copy, Debug, Default)]
struct LeakyLwe;

impl LweScheme for LeakyLwe {
    const NAME: &'static str = "frodo";
    const WIRE_ID: u8 = 0x80;
    const DEFAULT_LWE_DIM: u32 = 64;
    const DEFAULT_CENTERING: Centering = Frodo::DEFAULT_CENTERING;
    const ERROR: ErrorDist = ErrorDist::Ternary;
    fn sample_secret<R: rand_core::CryptoRng + ?Sized>(_: &mut R, out: &mut [u32]) {
        out.fill(0);
    }
    fn sample_error<R: rand_core::CryptoRng + ?Sized>(_: &mut R, out: &mut [u32]) {
        out.fill(0);
    }
}

thread_local! {
    static SPIED: std::cell::RefCell<Vec<u32>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Frodo that records the secret it samples, to validate `replay_secret` against the engine.
#[derive(Clone, Copy, Debug, Default)]
struct SpyFrodo;

impl LweScheme for SpyFrodo {
    const NAME: &'static str = "frodo";
    const WIRE_ID: u8 = 0x81;
    const DEFAULT_LWE_DIM: u32 = 64;
    const DEFAULT_CENTERING: Centering = Frodo::DEFAULT_CENTERING;
    const ERROR: ErrorDist = ErrorDist::Ternary;
    fn sample_secret<R: rand_core::CryptoRng + ?Sized>(rng: &mut R, out: &mut [u32]) {
        Frodo::sample_secret(rng, out);
        SPIED.with(|s| s.borrow_mut().clone_from(&out.to_vec()));
    }
    fn sample_error<R: rand_core::CryptoRng + ?Sized>(rng: &mut R, out: &mut [u32]) {
        Frodo::sample_error(rng, out);
    }
}

fn build<P: IndexPir>(pir: &P, seed: u64) -> PirSetup<P> {
    let mut r = rng(seed);
    let db = random_cells(pir.plain_space(), 1, N, &mut r).expect("cells");
    let mut ctx = BuildCtx::new(Seed::from_u64(seed));
    pir.setup(db, &mut ctx, &mut r).expect("setup")
}

/// Run the distinguisher game on indices `0` and `N - 1`, with `words` turning a query into its words.
fn game<P: IndexPir>(pir: &P, words: impl Fn(&P::Query) -> Vec<u32>) -> Advantage {
    let mut s = build(pir, 1);
    let last = N - 1;
    advantage(TRIALS, QUERIES, &mut |which, tag| {
        let idx = if which == 0 { 0 } else { last };
        let (q, _) = pir
            .query(&s.public, &mut s.client, idx, &mut rng(tag))
            .expect("query");
        words(&q)
    })
}

fn lwe_words(q: &LweQuery) -> Vec<u32> {
    q.as_slice().to_vec()
}

fn secure<S: LweScheme>(pir: LwePir<S>) {
    let adv = game(&pir, lwe_words);
    assert_eq!(
        (adv.alt_rejects, adv.null_rejects),
        (0, 0),
        "{}: a statistic separates the queries of two indices: {adv:?}",
        S::NAME
    );
    // The queries are uniform bytes (`A s + e` with a uniform `A`).
    let mut s = build(&pir, 2);
    let words: Vec<u32> = (0..QUERIES as u64)
        .flat_map(|t| {
            let (q, _) = pir
                .query(&s.public, &mut s.client, t % N, &mut rng(900_000 + t))
                .expect("query");
            q.as_slice().to_vec()
        })
        .collect();
    let p = chi2_uniform_p(&byte_hist(&words));
    assert!(
        p >= ALPHA,
        "{}: query bytes are not uniform (p = {p:e})",
        S::NAME
    );
}

#[test]
fn smoke_query_indistinguishable() {
    secure(FrodoPir::tiny());
    secure(SimplePir::tiny());
    // Negative control 1: MockPir sends the selector in the clear.
    let mock = MockPir::new(8);
    let adv = game(&mock, |q| words_of(&q.to_bytes()));
    assert!(adv.value() > 0.99, "MockPir not flagged: {adv:?}");
    // Negative control 2: LeakyLwe, zero secret and zero error.
    let leaky = LwePir::<LeakyLwe>::new(PlainSpace::pow2(8).expect("kappa"))
        .expect("leaky")
        .with_lwe_dim(64);
    let adv = game(&leaky, lwe_words);
    assert!(adv.value() > 0.99, "LeakyLwe not flagged: {adv:?}");
}

#[test]
fn smoke_shape_independent() {
    fn run<S: LweScheme>(pir: LwePir<S>) {
        let mut s = build(&pir, 3);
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
            "{}: message lengths depend on the index: {shapes:?}",
            S::NAME
        );
        // `answer` is one run on the same database whatever the query: its length is that of `plan`.
        let plan = pir.plan_for(&s.public).expect("plan");
        let (_, _, a_enc, a_pay) = *shapes.iter().next().expect("one shape");
        assert_eq!(a_pay as u64, plan.sizes.answer);
        assert_eq!(a_enc, a_pay + 4);
    }
    run(FrodoPir::tiny());
    run(SimplePir::tiny());
}

/// Replay the first draw of the client rng: the engine samples the secret first (`engine::query`).
fn replay_secret<S: LweScheme>(tag: u64, n: usize) -> Vec<u32> {
    let mut out = vec![0u32; n];
    S::sample_secret(&mut rng(tag), &mut out);
    out
}

#[test]
fn smoke_no_secret_in_public() {
    // The replay of the first rng draw is the engine's secret (checked on a recording scheme).
    let spy = LwePir::<SpyFrodo>::new(PlainSpace::pow2(8).expect("kappa"))
        .expect("spy")
        .with_lwe_dim(64);
    let mut s = build(&spy, 6);
    spy.query(&s.public, &mut s.client, 1, &mut rng(31))
        .expect("query");
    let recorded = SPIED.with(|c| c.borrow().clone());
    assert_eq!(
        recorded,
        replay_secret::<Frodo>(31, 64),
        "replay does not match the engine"
    );

    const WINDOW: usize = 8;
    fn run<S: LweScheme>(pir: LwePir<S>) {
        let mut s = build(&pir, 4);
        let pp_bytes = s.public.to_bytes();
        let n = usize::try_from(s.public.lwe_dim()).expect("n");
        let (mut qa, mut qb) = (None, None);
        for (k, tag) in [11u64, 12].into_iter().enumerate() {
            let secret = replay_secret::<S>(tag, n);
            let neg: Vec<u32> = secret.iter().map(|x| x.wrapping_neg()).collect();
            let (q, _) = pir
                .query(&s.public, &mut s.client, 5, &mut rng(tag))
                .expect("query");
            let qb_bytes = q.to_bytes();
            // The search has power: it finds the secret once it is planted.
            let mut planted = qb_bytes.clone();
            planted.extend(secret.iter().flat_map(|x| x.to_le_bytes()));
            assert!(contains_window(&planted, &secret, WINDOW), "search control");
            for (what, hay) in [("Public", &pp_bytes), ("Query", &qb_bytes)] {
                for (name, v) in [("secret", &secret), ("negated secret", &neg)] {
                    assert!(
                        !contains_window(hay, v, WINDOW),
                        "{}: the {name} occurs in the {what}",
                        S::NAME
                    );
                }
            }
            if k == 0 {
                qa = Some(q);
            } else {
                qb = Some(q);
            }
        }
        // Two queries for one index differ in every word (a fresh secret per query).
        let (qa, qb) = (qa.expect("q"), qb.expect("q"));
        let same = qa
            .as_slice()
            .iter()
            .zip(qb.as_slice())
            .filter(|(a, b)| a == b)
            .count();
        assert_eq!(
            same,
            0,
            "{}: {same} words repeat across two queries",
            S::NAME
        );
        assert_ne!(replay_secret::<S>(11, n), replay_secret::<S>(12, n));
    }
    run(FrodoPir::tiny());
    run(SimplePir::tiny().with_shape(ShapePolicy::OnePerRow));
    // Silence "unused" for the marker types the generic helper names.
    let _ = (Frodo, Simple);
}

#[test]
fn smoke_wire_hardening() {
    const ROUNDS: u32 = 10_000;
    let pir = FrodoPir::tiny();
    let mut s = build(&pir, 5);
    let (q, st) = pir
        .query(&s.public, &mut s.client, 3, &mut rng(1))
        .expect("query");
    let a = pir.answer(&s.public, &s.server, &q).expect("answer");
    let (pp_bytes, q_bytes, a_bytes) = (s.public.to_bytes(), q.to_bytes(), a.to_bytes());
    drop(st);

    let h = wire_hardening::<LwePublic, _>("LwePublic", &mut rng(10), &pp_bytes, ROUNDS, |pp| {
        let _ = pir.plan_for(pp);
        let _ = pir.client_init(pp);
    });
    assert!(h.rejected > 0, "{h:?}");
    wire_hardening::<LweQuery, _>("LweQuery", &mut rng(11), &q_bytes, ROUNDS, |q| {
        let _ = pir.answer(&s.public, &s.server, q);
    });
    wire_hardening::<LweAnswer, _>("LweAnswer", &mut rng(12), &a_bytes, ROUNDS, |a| {
        let mut c = pir.client_init(&s.public).expect("client");
        let (_, st) = pir.query(&s.public, &mut c, 3, &mut rng(2)).expect("query");
        let _ = pir.recover(&s.public, &mut c, st, a);
    });

    // The erased boundary (P4): a corrupt `Public` is `Err` at `bind_public`, never a panic.
    let dynamic = erase(FrodoPir::tiny()).additive().linear().finish();
    assert!(dynamic.bind_public(&pp_bytes).is_ok());
    for cut in 0..pp_bytes.len() {
        assert!(
            dynamic.bind_public(&pp_bytes[..cut]).is_err(),
            "prefix of {cut} bytes accepted"
        );
    }
    let mut r = rng(13);
    for i in 0..ROUNDS {
        let m = mutate(&mut r, &pp_bytes);
        let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _ = dynamic.bind_public(&m);
        }));
        assert!(res.is_ok(), "bind_public panicked on mutation #{i}");
    }
}

/// A server-supplied `Public` with another LWE dimension or centering than the client's configuration is refused
/// by every client entry; the realistic route to such a `Public` is tampered wire bytes.
#[test]
fn smoke_client_checks_public_params() {
    const N_AT: usize = 4;
    const CENTERING_AT: usize = 2;
    const COUNT_AT: usize = 4 + 16 + 32;
    let pir = FrodoPir::tiny();
    let mut s = build(&pir, 6);
    let (q, st) = pir
        .query(&s.public, &mut s.client, 3, &mut rng(3))
        .expect("control query");
    let a = pir.answer(&s.public, &s.server, &q).expect("answer");
    pir.recover(&s.public, &mut s.client, st, &a)
        .expect("control recover");
    let good = s.public.to_bytes();
    let omega = (s.public.lanes() * s.public.width()) as usize;

    // n = 1: the hint keeps its first row, so the header stays self-consistent and decodes.
    let mut small_n = good[..COUNT_AT + 4 + 4 * omega].to_vec();
    small_n[N_AT..N_AT + 4].copy_from_slice(&1u32.to_le_bytes());
    small_n[COUNT_AT..COUNT_AT + 4].copy_from_slice(&u32::try_from(omega).unwrap().to_le_bytes());
    // The other centering, everything else untouched: Frodo's default is centered (byte 1, D116), so the
    // tampered `Public` claims canonical cells (byte 0).
    assert_eq!(pir.config().centering, Centering::Centered);
    assert_eq!(good[CENTERING_AT], 1);
    let mut other = good.clone();
    other[CENTERING_AT] ^= 1;
    assert_eq!(other[CENTERING_AT], 0);

    for (name, bytes) in [("lwe_dim", small_n), ("centering", other)] {
        let bad = LwePublic::from_bytes(&bytes).expect("tampered bytes still decode");
        let c = &mut s.client;
        let err = pir.query(&bad, c, 3, &mut rng(4)).expect_err(name).kind();
        assert_eq!(err, ErrorKind::Mismatch, "query accepted a tampered {name}");
        let (_, st2) = pir
            .query(&s.public, c, 3, &mut rng(5))
            .expect("honest query");
        let err = pir.recover(&bad, c, st2, &a).expect_err(name).kind();
        assert_eq!(
            err,
            ErrorKind::Mismatch,
            "recover accepted a tampered {name}"
        );
    }
}

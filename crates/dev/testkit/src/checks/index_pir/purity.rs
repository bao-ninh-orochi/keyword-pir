//! Purity of Setup, Query and Answer, and the independence of the query shape.

use super::*;
use crate::data::hex;
use crate::{kp_ensure, kp_try};
use keyword_pir_core::rand_core::SeedableRng;

/// Query rngs per comparison of [`client_secrets_from_rng_only`]: a "must differ" check passes if one of this many
/// queries differs, so a PIR with few possible queries on the law's 7-cell database is not failed by chance.
const QUERY_RNGS: u64 = 16;

/// True iff the two batches differ in at least one query (compared by wire bytes).
fn differs_somewhere<T: Wire>(a: &[T], b: &[T]) -> bool {
    a.iter().zip(b).any(|(x, y)| bytes_differ(x, y))
}

/// PIR-I3 and RULE-S1: setup is a pure function of `(config, db, seed)` for every `threads` and any client
/// randomness; another seed gives another `Public`.
///
/// A client-keyed PIR (`Caps::CLIENT_KEYS`, D144) keeps keys of the setup rng in `DB~`, so an answer to the query
/// of client `a` is only meaningful on a server built with the same client rng. The keyed variant therefore
/// compares `Public` across two setup rngs as before, and the answers across two setups with the same rng seed and
/// threads 1 and 4: server-side processing is still a pure function of `(config, db, seed, client keys)`.
pub fn setup_is_pure<P: IndexPir>(p: &P, k: &Knobs) -> Check {
    const PROP: &str = "setup_is_pure";
    let space = p.plain_space();
    let keyed = p.info().caps.contains(Caps::CLIENT_KEYS);
    for (case, n) in [7u64, 64].into_iter().enumerate() {
        let case = u32::try_from(case).unwrap_or(0);
        if !k.case_on(case) {
            continue;
        }
        let mut rng = k.rng(PROP, case);
        let src = kp_try!(
            k,
            PROP,
            FailureKind::SetupImpure,
            case,
            random_cells(space, W, n, &mut rng)
        );
        let seed = k.seed_u64(PROP, case);
        let mut r1 = ChaCha20Rng::seed_from_u64(1);
        let mut r2 = ChaCha20Rng::seed_from_u64(2);
        let mut a = kp_try!(
            k,
            PROP,
            FailureKind::SetupImpure,
            case,
            setup_inst(p, src.clone(), seed, 1, &mut r1)
        );
        // Unkeyed: `b` is set up with another rng and serves both halves. Keyed: `b` gets the rng of `a` (same
        // client keys) for the answers, and a further setup `other` gets the other rng for `Public`.
        let b = kp_try!(
            k,
            PROP,
            FailureKind::SetupImpure,
            case,
            setup_inst(
                p,
                src.clone(),
                seed,
                4,
                &mut ChaCha20Rng::seed_from_u64(if keyed { 1 } else { 2 })
            )
        );
        let other = if keyed {
            Some(kp_try!(
                k,
                PROP,
                FailureKind::SetupImpure,
                case,
                setup_inst(p, src.clone(), seed, 4, &mut r2)
            ))
        } else {
            None
        };
        let pub_b = other.as_ref().unwrap_or(&b);
        kp_ensure!(
            k,
            PROP,
            FailureKind::SetupImpure,
            case,
            !bytes_differ(&a.pp, &pub_b.pp),
            "Public differs for the same (config, db, seed): {} vs {}",
            hex(&a.pp.to_bytes()[..a.pp.to_bytes().len().min(24)]),
            hex(&pub_b.pp.to_bytes()[..pub_b.pp.to_bytes().len().min(24)])
        );
        let cells = kp_try!(k, PROP, FailureKind::SetupImpure, case, p.plan_for(&a.pp))
            .arrangement
            .cells();
        for i in [0, n / 2, n - 1] {
            let i = i.min(cells - 1);
            let mut qr = ChaCha20Rng::seed_from_u64(77);
            let (q, _) = kp_try!(
                k,
                PROP,
                FailureKind::SetupImpure,
                case,
                p.query(&a.pp, &mut a.cp, i, &mut qr)
            );
            let ans_a = kp_try!(
                k,
                PROP,
                FailureKind::SetupImpure,
                case,
                p.answer(&a.pp, &a.db, &q)
            );
            let ans_b = kp_try!(
                k,
                PROP,
                FailureKind::SetupImpure,
                case,
                p.answer(&b.pp, &b.db, &q)
            );
            kp_ensure!(
                k,
                PROP,
                FailureKind::SetupImpure,
                case,
                !bytes_differ(&ans_a, &ans_b),
                "answers differ for the same (config, db, seed) at index {i}"
            );
        }
        let c = kp_try!(
            k,
            PROP,
            FailureKind::SetupImpure,
            case,
            setup_inst(p, src, seed.wrapping_add(1), 1, &mut r1)
        );
        kp_ensure!(
            k,
            PROP,
            FailureKind::SetupImpure,
            case,
            bytes_differ(&a.pp, &c.pp),
            "another seed gave the same Public"
        );
    }
    PASS
}

/// RULE-S2: with the same setup, the query is a function of the client `rng` alone. Three fresh setups with one
/// seed give three clients: the first query of clients `a` and `b` with the same rng must be byte-identical, the
/// first query of client `c` with another rng must differ, and a second query of client `a` with the replayed
/// rng must repeat the first (unless the PIR is declared `stateful`, whose client state moves with every query).
/// A PIR that derives its query secret from public data and a per-client counter is caught by the `c` query
/// (the counter is 0 on every fresh client, so the rng cannot be what differs) and by the replay.
///
/// A PIR that draws client secrets in `setup` (a client-keyed one, `Caps::CLIENT_KEYS`, or a client-preprocessing
/// one, `Caps::STATEFUL_CLIENT`, whether or not it uploads anything; D144) has fresh clients of one advancing rng
/// with different secrets and different first queries under one query rng. The keyed variant sets up `a` and `b`
/// from two identically seeded setup rngs and `c` from another one, then requires: (i) the first queries of `a` and
/// `b` under one query rng are identical; (ii) the query of `c` under that same query rng differs (the secrets come
/// from the setup rng, not from the public seed); (iii) the first query of a fourth client `d`, set up like `a`,
/// under another query rng differs from the first one (fresh query randomness). The replay half is unchanged.
///
/// Every comparison is over a batch of `QUERY_RNGS` (16) rounds: "identical" means identical in all of them,
/// "differs" means different in at least one, so a PIR with few possible queries on the 7-cell database (RMS24: 8)
/// is not failed by chance. The keyed variant varies the setup rngs too (`s1 + j`, `s2 + j`), with fresh clients for
/// every round after the first.
pub fn client_secrets_from_rng_only<P: IndexPir>(p: &P, k: &Knobs) -> Check {
    const PROP: &str = "client_secrets_from_rng_only";
    let caps = p.info().caps;
    if caps.contains(Caps::CLIENT_KEYS) || caps.contains(Caps::STATEFUL_CLIENT) {
        return keyed_client_secrets(p, k);
    }
    let space = p.plain_space();
    let mut rng = k.rng(PROP, 0);
    let src = kp_try!(
        k,
        PROP,
        FailureKind::SecretFromSeed,
        0,
        random_cells(space, W, 7, &mut rng)
    );
    let seed = k.seed_u64(PROP, 0);
    let mut a = kp_try!(
        k,
        PROP,
        FailureKind::SecretFromSeed,
        0,
        setup_inst(p, src.clone(), seed, 1, &mut rng)
    );
    let mut b = kp_try!(
        k,
        PROP,
        FailureKind::SecretFromSeed,
        0,
        setup_inst(p, src.clone(), seed, 1, &mut rng)
    );
    let mut c = kp_try!(
        k,
        PROP,
        FailureKind::SecretFromSeed,
        0,
        setup_inst(p, src, seed, 1, &mut rng)
    );
    kp_ensure!(
        k,
        PROP,
        FailureKind::SecretFromSeed,
        0,
        !bytes_differ(&a.pp, &b.pp) && !bytes_differ(&a.pp, &c.pp),
        "Public differs between setups with one seed"
    );
    let seeded = |s: u64| ChaCha20Rng::seed_from_u64(s);
    // Each comparison runs over a batch of `QUERY_RNGS` query rngs, so that a PIR whose query has little entropy
    // on this 7-cell database cannot fail a "must differ" check by chance. The query rngs are `11 + j`; the
    // "other" rngs of the `c` check are `11 + QUERY_RNGS + j`.
    let (mut batch_a, mut batch_b, mut batch_c) = (Vec::new(), Vec::new(), Vec::new());
    for j in 0..QUERY_RNGS {
        let (qa, _) = kp_try!(
            k,
            PROP,
            FailureKind::SecretFromSeed,
            1,
            p.query(&a.pp, &mut a.cp, 3, &mut seeded(11 + j))
        );
        let (qc, _) = kp_try!(
            k,
            PROP,
            FailureKind::SecretFromSeed,
            1,
            p.query(&c.pp, &mut c.cp, 3, &mut seeded(11 + QUERY_RNGS + j))
        );
        let (qb, _) = kp_try!(
            k,
            PROP,
            FailureKind::SecretFromSeed,
            2,
            p.query(&b.pp, &mut b.cp, 3, &mut seeded(11 + j))
        );
        batch_a.push(qa);
        batch_b.push(qb);
        batch_c.push(qc);
    }
    kp_ensure!(
        k,
        PROP,
        FailureKind::SecretFromSeed,
        1,
        differs_somewhere(&batch_a, &batch_c),
        "two fresh clients with different rngs gave identical query bytes: the query is not drawn from the rng"
    );
    kp_ensure!(
        k,
        PROP,
        FailureKind::SecretFromSeed,
        2,
        !differs_somewhere(&batch_a, &batch_b),
        "the same rng gave different query bytes on two fresh clients"
    );
    let q1 = &batch_a[0];
    if k.stateful.is_none() {
        let (q4, _) = kp_try!(
            k,
            PROP,
            FailureKind::SecretFromSeed,
            3,
            p.query(&a.pp, &mut a.cp, 3, &mut seeded(11))
        );
        kp_ensure!(
            k,
            PROP,
            FailureKind::SecretFromSeed,
            3,
            !bytes_differ(q1, &q4),
            "a second query of one client with a replayed rng differs from its first: the query depends on \
             client state, not on the rng alone (declare the PIR `stateful` if that is intended)"
        );
    } else {
        k.note_skip(PROP, "replay half: the PIR is stateful");
    }
    PASS
}

/// The keyed variant of [`client_secrets_from_rng_only`] (D144).
fn keyed_client_secrets<P: IndexPir>(p: &P, k: &Knobs) -> Check {
    const PROP: &str = "client_secrets_from_rng_only";
    const KIND: FailureKind = FailureKind::SecretFromSeed;
    let space = p.plain_space();
    let mut rng = k.rng(PROP, 0);
    let src = kp_try!(k, PROP, KIND, 0, random_cells(space, W, 7, &mut rng));
    let seed = k.seed_u64(PROP, 0);
    let (s1, s2) = (k.seed_u64(PROP, 10), k.seed_u64(PROP, 11));
    let seeded = |s: u64| ChaCha20Rng::seed_from_u64(s);
    let mut a = kp_try!(
        k,
        PROP,
        KIND,
        0,
        setup_inst(p, src.clone(), seed, 1, &mut seeded(s1))
    );
    let mut b = kp_try!(
        k,
        PROP,
        KIND,
        0,
        setup_inst(p, src.clone(), seed, 1, &mut seeded(s1))
    );
    let mut c = kp_try!(
        k,
        PROP,
        KIND,
        0,
        setup_inst(p, src.clone(), seed, 1, &mut seeded(s2))
    );
    let mut d = kp_try!(
        k,
        PROP,
        KIND,
        0,
        setup_inst(p, src.clone(), seed, 1, &mut seeded(s1))
    );
    kp_ensure!(
        k,
        PROP,
        KIND,
        0,
        !bytes_differ(&a.pp, &b.pp) && !bytes_differ(&a.pp, &c.pp),
        "Public differs between setups with one seed"
    );
    // Each comparison runs over a batch of `QUERY_RNGS` rounds, so that a PIR whose query has little entropy on this
    // 7-cell database cannot fail a "must differ" check by chance. Round `j` uses the query rng `11 + j` (the "other"
    // rngs of the `d` check are `11 + QUERY_RNGS + j`) and the setup rngs `s1 + j` (clients `a`, `b`, `d`) and
    // `s2 + j` (client `c`): a client's query depends on its keys, so the setup rng must vary too, or the batch would
    // only repeat one key. Round 0 comes from `a`, `b`, `c` and `d` themselves (so `a` is the client of the replay
    // half below); every other round uses fresh clients set up alike, because a stateful client moves with every
    // query and this law is about the FIRST query of a client.
    let (mut batch_a, mut batch_b, mut batch_c, mut batch_d) =
        (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for j in 0..QUERY_RNGS {
        let (qa, qb, qc, qd) = if j == 0 {
            (
                kp_try!(
                    k,
                    PROP,
                    KIND,
                    1,
                    p.query(&a.pp, &mut a.cp, 3, &mut seeded(11))
                )
                .0,
                kp_try!(
                    k,
                    PROP,
                    KIND,
                    1,
                    p.query(&b.pp, &mut b.cp, 3, &mut seeded(11))
                )
                .0,
                kp_try!(
                    k,
                    PROP,
                    KIND,
                    2,
                    p.query(&c.pp, &mut c.cp, 3, &mut seeded(11))
                )
                .0,
                kp_try!(
                    k,
                    PROP,
                    KIND,
                    3,
                    p.query(&d.pp, &mut d.cp, 3, &mut seeded(11 + QUERY_RNGS))
                )
                .0,
            )
        } else {
            let first = |setup_seed: u64, query_seed: u64, case: u32| {
                let mut x = kp_try!(
                    k,
                    PROP,
                    KIND,
                    case,
                    setup_inst(p, src.clone(), seed, 1, &mut seeded(setup_seed))
                );
                Ok::<_, Failure>(
                    kp_try!(
                        k,
                        PROP,
                        KIND,
                        case,
                        p.query(&x.pp, &mut x.cp, 3, &mut seeded(query_seed))
                    )
                    .0,
                )
            };
            (
                first(s1.wrapping_add(j), 11 + j, 1)?,
                first(s1.wrapping_add(j), 11 + j, 1)?,
                first(s2.wrapping_add(j), 11 + j, 2)?,
                first(s1.wrapping_add(j), 11 + QUERY_RNGS + j, 3)?,
            )
        };
        batch_a.push(qa);
        batch_b.push(qb);
        batch_c.push(qc);
        batch_d.push(qd);
    }
    kp_ensure!(
        k,
        PROP,
        KIND,
        1,
        !differs_somewhere(&batch_a, &batch_b),
        "two clients set up from one rng seed gave different query bytes under one query rng"
    );
    kp_ensure!(
        k,
        PROP,
        KIND,
        2,
        differs_somewhere(&batch_a, &batch_c),
        "a client set up from another rng seed gave the same query bytes under one query rng: the client keys do \
         not come from the setup rng"
    );
    kp_ensure!(
        k,
        PROP,
        KIND,
        3,
        differs_somewhere(&batch_a, &batch_d),
        "a query under another query rng gave the same bytes: the query is not drawn from the rng"
    );
    let q1 = &batch_a[0];
    if k.stateful.is_none() {
        let (q5, _) = kp_try!(
            k,
            PROP,
            KIND,
            4,
            p.query(&a.pp, &mut a.cp, 3, &mut seeded(11))
        );
        kp_ensure!(
            k,
            PROP,
            KIND,
            4,
            !bytes_differ(q1, &q5),
            "a second query of one client with a replayed rng differs from its first: the query depends on \
             client state, not on the rng alone (declare the PIR `stateful` if that is intended)"
        );
    } else {
        k.note_skip(PROP, "replay half: the PIR is stateful");
    }
    PASS
}

/// PIR-I3: `answer` is a function of `(pp, db, query)`.
pub fn server_pure<P: IndexPir>(p: &P, k: &Knobs) -> Check {
    const PROP: &str = "server_pure";
    let space = p.plain_space();
    let mut rng = k.rng(PROP, 0);
    let src = kp_try!(
        k,
        PROP,
        FailureKind::ServerImpure,
        0,
        random_cells(space, W, 9, &mut rng)
    );
    let mut inst = kp_try!(
        k,
        PROP,
        FailureKind::ServerImpure,
        0,
        setup_inst(p, src, k.seed_u64(PROP, 0), 1, &mut rng)
    );
    let (q, _) = kp_try!(
        k,
        PROP,
        FailureKind::ServerImpure,
        0,
        p.query(&inst.pp, &mut inst.cp, 4, &mut rng)
    );
    let a1 = kp_try!(
        k,
        PROP,
        FailureKind::ServerImpure,
        0,
        p.answer(&inst.pp, &inst.db, &q)
    );
    let a2 = kp_try!(
        k,
        PROP,
        FailureKind::ServerImpure,
        0,
        p.answer(&inst.pp, &inst.db, &q)
    );
    kp_ensure!(
        k,
        PROP,
        FailureKind::ServerImpure,
        0,
        !bytes_differ(&a1, &a2),
        "two answers to one query differ"
    );
    PASS
}

/// PIR-I7: `|Query(i)|` is the same for every index.
pub fn query_shape_independent<P: IndexPir>(p: &P, k: &Knobs) -> Check {
    const PROP: &str = "query_shape_independent";
    let space = p.plain_space();
    let mut rng = k.rng(PROP, 0);
    let src = kp_try!(
        k,
        PROP,
        FailureKind::QueryShape,
        0,
        random_cells(space, W, 64, &mut rng)
    );
    let mut inst = kp_try!(
        k,
        PROP,
        FailureKind::QueryShape,
        0,
        setup_inst(p, src, k.seed_u64(PROP, 0), 1, &mut rng)
    );
    let mut lens = Vec::new();
    for i in sample_indices(k, 64, 1, &mut rng) {
        let (q, _) = kp_try!(
            k,
            PROP,
            FailureKind::QueryShape,
            0,
            p.query(&inst.pp, &mut inst.cp, i, &mut rng)
        );
        lens.push((q.payload_len(), q.encoded_len()));
    }
    kp_ensure!(
        k,
        PROP,
        FailureKind::QueryShape,
        0,
        lens.windows(2).all(|w| w[0] == w[1]),
        "query lengths depend on the index: {lens:?}"
    );
    PASS
}

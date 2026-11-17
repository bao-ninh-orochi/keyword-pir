//! `keyword_pir_conformance!`: the laws KW1-KW9 of a keyword PIR (any of the four reductions), prefixed `KW-` in
//! comments because `K1` already names the pick-decode law. The checks are generic over `K: KeywordPir`; the
//! compose crate invokes them with its reductions as parameters (D84 (2)).
use super::*;
use crate::kv::SyntheticKv;
use crate::stats::claim_not_refuted;
use crate::wrappers::Counters;
use crate::{kp_ensure, kp_try};
use keyword_pir_core::rand_core::SeedableRng;
use std::sync::Arc;

const VALUE: usize = 16;

/// A built keyword PIR and its store.
pub struct KwInst<K: KeywordPir> {
    /// The store.
    pub kv: SyntheticKv,
    /// `pp`.
    pub pp: K::Public,
    /// `cpriv`.
    pub cp: K::ClientPriv,
    /// `DB~`.
    pub db: K::ServerDb,
    /// The setup report.
    pub report: SetupReport,
}

/// Prints the store and the report; `pp`, `cpriv` and `DB~` are not printed.
impl<K: KeywordPir> std::fmt::Debug for KwInst<K> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("KwInst")
            .field("kv", &self.kv)
            .field("report", &self.report)
            .finish_non_exhaustive()
    }
}

/// `Setup` on a synthetic store of `m` pairs with a fixed build seed and setup rng.
pub fn setup<K: KeywordPir>(kp: &K, tag: &str, m: usize, seed: u64) -> Result<KwInst<K>> {
    setup_with(kp, tag, m, seed, seed, 1)
}

/// `Setup` with the build `seed`, a setup rng seeded from `rng_seed`, and `threads` workers: the three inputs
/// that S1 and S2 keep apart.
fn setup_with<K: KeywordPir>(
    kp: &K,
    tag: &str,
    m: usize,
    seed: u64,
    rng_seed: u64,
    threads: usize,
) -> Result<KwInst<K>> {
    let kv = SyntheticKv::new(m, VALUE, tag);
    let mut rng = ChaCha20Rng::seed_from_u64(rng_seed);
    let mut ctx = BuildCtx::new(Seed::from_u64(seed)).with_threads(threads);
    let s = kp.setup(&kv, &mut ctx, &mut rng)?;
    Ok(KwInst {
        kv,
        pp: s.public,
        cp: s.client,
        db: s.server,
        report: s.report,
    })
}

fn round<K: KeywordPir>(
    kp: &K,
    inst: &mut KwInst<K>,
    key: &[u8],
    rng: &mut ChaCha20Rng,
) -> Result<(Option<Vec<u8>>, usize, usize)> {
    let (q, st) = kp.query(&inst.pp, &mut inst.cp, key, rng)?;
    let a = kp.answer(&inst.pp, &inst.db, &q)?;
    let sizes = (q.payload_len(), a.payload_len());
    let got = kp.recover(&inst.pp, &mut inst.cp, st, &a)?;
    Ok((got, sizes.0, sizes.1))
}

/// KW1: 64 present keys give their value and 64 absent keys give `None`, over the wire (every message and
/// `Public` is serialised and parsed on the way).
pub fn e2e<K: KeywordPir>(kp: &K, k: &Knobs) -> Check {
    const PROP: &str = "e2e";
    let m = k.store_m();
    let mut inst = kp_try!(
        k,
        PROP,
        FailureKind::KwE2e,
        0,
        setup(kp, &k.suite, m, k.seed_u64(PROP, 0))
    );
    let mut rng = k.rng(PROP, 0);
    let pp_client = kp_try!(
        k,
        PROP,
        FailureKind::KwE2e,
        0,
        K::Public::from_bytes(&inst.pp.to_bytes())
    );
    for i in 0..64usize {
        for (key, want) in [
            (SyntheticKv::key(i * (m / 64).max(1) % m), true),
            (SyntheticKv::absent_key(i as u64), false),
        ] {
            let (q, st) = kp_try!(
                k,
                PROP,
                FailureKind::KwE2e,
                0,
                kp.query(&pp_client, &mut inst.cp, &key, &mut rng)
            );
            let q = kp_try!(
                k,
                PROP,
                FailureKind::KwE2e,
                0,
                K::Query::from_bytes(&q.to_bytes())
            );
            let a = kp_try!(
                k,
                PROP,
                FailureKind::KwE2e,
                0,
                kp.answer(&inst.pp, &inst.db, &q)
            );
            let a = kp_try!(
                k,
                PROP,
                FailureKind::KwE2e,
                0,
                K::Answer::from_bytes(&a.to_bytes())
            );
            let got = kp_try!(
                k,
                PROP,
                FailureKind::KwE2e,
                0,
                kp.recover(&pp_client, &mut inst.cp, st, &a)
            );
            if want {
                let idx = i * (m / 64).max(1) % m;
                kp_ensure!(
                    k,
                    PROP,
                    FailureKind::KwE2e,
                    0,
                    got.as_deref() == Some(&inst.kv.value(idx)[..]),
                    "present key {idx} gave {got:?}"
                );
            } else {
                kp_ensure!(
                    k,
                    PROP,
                    FailureKind::KwE2e,
                    0,
                    got.is_none(),
                    "absent key {i} gave a value"
                );
            }
        }
    }
    PASS
}

/// KW2: `CostReport` columns equal the measured payload lengths, and (with a `Counting` PIR)
/// the number of queries, answers and `Answer` runs, and the cells those runs declare in the PIR's plan
/// (`answer_cells` is built from the same plan field, so that comparison checks the run multiplicity and which
/// instance's plan each run used, not the work itself). A `Counting` PIR with a cell probe
/// (`Counting::with_cell_probe`) also compares the cells the runs actually processed with `answer_cells`.
/// "Answer runs k times, each on a database of N cells" is the wording of D31.
pub fn costs_match_wire<K: KeywordPir>(
    kp: &K,
    k: &Knobs,
    counters: Option<Arc<Counters>>,
) -> Check {
    const PROP: &str = "costs_match_wire";
    let mut inst = kp_try!(
        k,
        PROP,
        FailureKind::KwCosts,
        0,
        setup(kp, &k.suite, k.store_m(), k.seed_u64(PROP, 0))
    );
    let cost = kp_try!(k, PROP, FailureKind::KwCosts, 0, kp.cost(&inst.pp));
    let mut rng = k.rng(PROP, 0);
    if let Some(c) = &counters {
        c.reset();
    }
    let key = SyntheticKv::key(3);
    let (q, st) = kp_try!(
        k,
        PROP,
        FailureKind::KwCosts,
        0,
        kp.query(&inst.pp, &mut inst.cp, &key, &mut rng)
    );
    let a = kp_try!(
        k,
        PROP,
        FailureKind::KwCosts,
        0,
        kp.answer(&inst.pp, &inst.db, &q)
    );
    let _ = kp.recover(&inst.pp, &mut inst.cp, st, &a);
    kp_ensure!(
        k,
        PROP,
        FailureKind::KwCosts,
        0,
        q.payload_len() as u64 == cost.query_bytes,
        "query bytes: wire {} != cost {}",
        q.payload_len(),
        cost.query_bytes
    );
    kp_ensure!(
        k,
        PROP,
        FailureKind::KwCosts,
        0,
        a.payload_len() as u64 == cost.answer_bytes,
        "answer bytes: wire {} != cost {}",
        a.payload_len(),
        cost.answer_bytes
    );
    let public =
        cost.hint_bytes + cost.pir_public_bytes + cost.adapter_seed_bytes + cost.client_map_bytes;
    kp_ensure!(
        k,
        PROP,
        FailureKind::KwCosts,
        0,
        inst.pp.payload_len() as u64 == public,
        "Public bytes: wire {} != hint + pir + seed + map = {public}",
        inst.pp.payload_len()
    );
    kp_ensure!(
        k,
        PROP,
        FailureKind::KwCosts,
        0,
        q.encoded_len() >= q.payload_len() && a.encoded_len() >= a.payload_len(),
        "framing is negative"
    );
    kp_ensure!(
        k,
        PROP,
        FailureKind::KwCosts,
        0,
        cost.origin == CostOrigin::Built,
        "a cost of a built pp must be marked Built"
    );
    if let Some(c) = counters {
        let got = (
            Counters::get(&c.queries),
            Counters::get(&c.answers_sent),
            Counters::get(&c.answer_runs),
            c.cells_per_run().iter().sum::<u64>(),
        );
        let want = (
            u64::from(cost.queries),
            u64::from(cost.answers),
            u64::from(cost.queries),
            cost.answer_cells,
        );
        kp_ensure!(
            k,
            PROP,
            FailureKind::KwCosts,
            0,
            got == want,
            "(queries, answers, runs, declared cells): counted {got:?} != cost {want:?}"
        );
        let measured = c.measured_cells_per_run();
        if measured.is_empty() {
            k.note_skip(
                PROP,
                "no cell probe: only the cells declared in the PIR's plan are counted",
            );
        } else {
            kp_ensure!(
                k,
                PROP,
                FailureKind::KwCosts,
                0,
                measured.iter().sum::<u64>() == cost.answer_cells,
                "cells actually processed {measured:?} != cost answer_cells {}",
                cost.answer_cells
            );
        }
    }
    PASS
}

/// D30: the plan before setup and the cost after it agree on every column of class `Exact` (payload bytes), and
/// the planned and built bounds describe the same theorem.
pub fn plan_vs_built<K: KeywordPir>(kp: &K, k: &Knobs) -> Check {
    const PROP: &str = "plan_vs_built";
    let m = k.store_m();
    let inst = kp_try!(
        k,
        PROP,
        FailureKind::KwCosts,
        0,
        setup(kp, &k.suite, m, k.seed_u64(PROP, 0))
    );
    let plan = kp_try!(
        k,
        PROP,
        FailureKind::KwCosts,
        0,
        kp.plan(&StoreShape {
            m: m as u64,
            value_bytes: VALUE as u32
        })
    );
    let built = kp_try!(k, PROP, FailureKind::KwCosts, 0, kp.cost(&inst.pp));
    for d in plan.cost.drift(&built) {
        if d.class == DriftClass::Exact {
            // A modelled linear shape (lane placement) may drift within `plan_tolerance`; the byte columns
            // are exact once the built shape is substituted.
            kp_ensure!(
                k,
                PROP,
                FailureKind::KwCosts,
                0,
                d.rel <= k.tolerance_of(d.column),
                "column {}: planned {} != built {} (tolerance {})",
                d.column,
                d.planned,
                d.built,
                k.tolerance_of(d.column)
            );
        }
    }
    let b = kp_try!(k, PROP, FailureKind::KwBounds, 0, kp.bounds(&inst.pp));
    kp_ensure!(
        k,
        PROP,
        FailureKind::KwBounds,
        0,
        (
            plan.bounds.construction,
            plan.bounds.d,
            plan.bounds.instances,
            plan.bounds.theorem,
            plan.bounds.eps,
            plan.bounds.budget,
            plan.bounds.overhead
        ) == (
            b.construction,
            b.d,
            b.instances,
            b.theorem,
            b.eps,
            b.budget,
            b.overhead
        ),
        "planned and built bounds describe different instances"
    );
    PASS
}

/// KW3 (generic half): the structural factors of Theorems 1-4 for the construction kind: `eps` factors
/// `d, d, d, 1`; the Q-budget clauses (`d (Q+1) - 1 <= Q_Pi` for Theorem 1, `Q <= Q_Pi` for Theorems 2-4);
/// the overhead counts (`Encode` 1, `Locate` `Q+2`, `Pi.Setup` and `Pi.Query` `d-1` for Theorems 2 and 3).
/// The numeric re-derivation of the failure terms from component values is compose's `bounds_formula.rs`.
pub fn bounds_formula<K: KeywordPir>(kp: &K, k: &Knobs) -> Check {
    const PROP: &str = "bounds_formula";
    let inst = kp_try!(
        k,
        PROP,
        FailureKind::KwBounds,
        0,
        setup(kp, &k.suite, k.store_m(), k.seed_u64(PROP, 0))
    );
    let b = kp_try!(k, PROP, FailureKind::KwBounds, 0, kp.bounds(&inst.pp));
    let d = b.d;
    let (eps, instances, hybrid) = match kp.kind() {
        ConstructionKind::Generic => (d, d, false),
        ConstructionKind::Partite | ConstructionKind::Homomorphic => (d, d, true),
        _ => (1, 1, false),
    };
    kp_ensure!(
        k,
        PROP,
        FailureKind::KwBounds,
        0,
        b.construction == kp.kind(),
        "bounds report {:?} for a {:?} construction",
        b.construction,
        kp.kind()
    );
    kp_ensure!(
        k,
        PROP,
        FailureKind::KwBounds,
        0,
        b.eps.instances == eps,
        "eps factor {} != {eps}",
        b.eps.instances
    );
    kp_ensure!(
        k,
        PROP,
        FailureKind::KwBounds,
        0,
        kp.kind() == ConstructionKind::Generic || b.instances == instances,
        "instances {} != {instances}",
        b.instances
    );
    for q in [0u64, 1, 2, 10, 1000] {
        let want = if kp.kind() == ConstructionKind::Generic {
            u64::from(d) * (q + 1) - 1
        } else {
            q
        };
        kp_ensure!(
            k,
            PROP,
            FailureKind::KwBounds,
            0,
            b.q_pi_required(q) == want,
            "Q_Pi for Q = {q}: {} != {want}",
            b.q_pi_required(q)
        );
    }
    let o = b.overhead;
    let want_setup = if hybrid { d - 1 } else { 0 };
    kp_ensure!(
        k,
        PROP,
        FailureKind::KwBounds,
        0,
        (
            o.encode,
            o.locate_extra,
            o.pi_setup,
            o.pi_query_per_q_plus_one
        ) == (1, 2, want_setup, want_setup),
        "overhead counts {o:?}"
    );
    PASS
}

/// KW-S1 (CLAUDE.md section 4): `Setup` is a pure function of `(config, store, seed)`. Two setups with the same
/// build `Seed` but different setup rngs and `threads` 1 and 4 give byte-identical `Public`, and the servers
/// answer one fixed query (made by the first client) with identical bytes, for a present and an absent key. A
/// reduction that draws a part seed, an adapter seed or any `Public` data from the client rng fails here: it
/// would also leak client randomness into public data.
///
/// Over a client-keyed index PIR (`Caps::CLIENT_KEYS` in [`KeywordPir::index_caps`], D144) the keys of the setup rng
/// live in `DB~`, so the servers are compared across two setups with the same setup rng and threads 1 and 4, and
/// `Public` is compared across another setup rng as before.
pub fn setup_is_pure<K: KeywordPir>(kp: &K, k: &Knobs) -> Check {
    const PROP: &str = "setup_is_pure";
    let keyed = kp.index_caps().contains(Caps::CLIENT_KEYS);
    let seed = k.seed_u64(PROP, 0);
    let mut a = kp_try!(
        k,
        PROP,
        FailureKind::SetupImpure,
        0,
        setup_with(kp, &k.suite, 100, seed, 1, 1)
    );
    // Unkeyed: `b` has another setup rng and serves both halves. Keyed: `b` has the rng of `a` for the answers and
    // `other` has another rng for `Public`.
    let b = kp_try!(
        k,
        PROP,
        FailureKind::SetupImpure,
        0,
        setup_with(kp, &k.suite, 100, seed, if keyed { 1 } else { 2 }, 4)
    );
    let other = if keyed {
        Some(kp_try!(
            k,
            PROP,
            FailureKind::SetupImpure,
            0,
            setup_with(kp, &k.suite, 100, seed, 2, 4)
        ))
    } else {
        None
    };
    let pub_b = other.as_ref().unwrap_or(&b);
    kp_ensure!(
        k,
        PROP,
        FailureKind::SetupImpure,
        0,
        a.pp.to_bytes() == pub_b.pp.to_bytes(),
        "Public differs for the same (config, store, seed) under another setup rng and threads 4"
    );
    for (case, key) in [SyntheticKv::key(3), SyntheticKv::absent_key(3)]
        .into_iter()
        .enumerate()
    {
        let case = u32::try_from(case + 1).unwrap_or(1);
        let mut qr = ChaCha20Rng::seed_from_u64(77);
        let (q, _) = kp_try!(
            k,
            PROP,
            FailureKind::SetupImpure,
            case,
            kp.query(&a.pp, &mut a.cp, &key, &mut qr)
        );
        let ans_a = kp_try!(
            k,
            PROP,
            FailureKind::SetupImpure,
            case,
            kp.answer(&a.pp, &a.db, &q)
        );
        let ans_b = kp_try!(
            k,
            PROP,
            FailureKind::SetupImpure,
            case,
            kp.answer(&b.pp, &b.db, &q)
        );
        kp_ensure!(
            k,
            PROP,
            FailureKind::SetupImpure,
            case,
            ans_a.to_bytes() == ans_b.to_bytes(),
            "answers differ for the same (config, store, seed) under another setup rng and threads 4"
        );
    }
    PASS
}

/// KW4: with a fixed setup seed and client rng the whole transcript is identical.
pub fn transcript_deterministic<K: KeywordPir>(kp: &K, k: &Knobs) -> Check {
    const PROP: &str = "transcript_deterministic";
    let run = || -> Result<Vec<Vec<u8>>> {
        let mut inst = setup(kp, &k.suite, 100, k.seed_u64(PROP, 0))?;
        let mut rng = ChaCha20Rng::seed_from_u64(42);
        let mut out = vec![inst.pp.to_bytes()];
        for key in [
            SyntheticKv::key(1),
            SyntheticKv::absent_key(1),
            SyntheticKv::key(7),
        ] {
            let (q, st) = kp.query(&inst.pp, &mut inst.cp, &key, &mut rng)?;
            let a = kp.answer(&inst.pp, &inst.db, &q)?;
            out.push(q.to_bytes());
            out.push(a.to_bytes());
            let _ = kp.recover(&inst.pp, &mut inst.cp, st, &a)?;
        }
        Ok(out)
    };
    let a = kp_try!(k, PROP, FailureKind::KwDeterminism, 0, run());
    let b = kp_try!(k, PROP, FailureKind::KwDeterminism, 0, run());
    kp_ensure!(
        k,
        PROP,
        FailureKind::KwDeterminism,
        0,
        a == b,
        "two runs with the same seeds produced different transcripts"
    );
    PASS
}

/// KW6: message sizes are the same for present and absent keys.
pub fn query_shape_independent<K: KeywordPir>(kp: &K, k: &Knobs) -> Check {
    const PROP: &str = "query_shape_independent";
    let mut inst = kp_try!(
        k,
        PROP,
        FailureKind::KwShape,
        0,
        setup(kp, &k.suite, 100, k.seed_u64(PROP, 0))
    );
    let mut rng = k.rng(PROP, 0);
    let mut sizes = Vec::new();
    for key in [
        SyntheticKv::key(1),
        SyntheticKv::absent_key(1),
        SyntheticKv::key(50),
        SyntheticKv::absent_key(77),
    ] {
        let (_, q, a) = kp_try!(
            k,
            PROP,
            FailureKind::KwShape,
            0,
            round(kp, &mut inst, &key, &mut rng)
        );
        sizes.push((q, a));
    }
    kp_ensure!(
        k,
        PROP,
        FailureKind::KwShape,
        0,
        sizes.windows(2).all(|w| w[0] == w[1]),
        "message sizes depend on the key: {sizes:?}"
    );
    PASS
}

/// KW7: a client built from the serialised `Public` alone (`client_init`) recovers (when supported).
pub fn client_from_bytes<K: KeywordPir>(kp: &K, k: &Knobs) -> Check {
    const PROP: &str = "client_from_bytes";
    let inst = kp_try!(
        k,
        PROP,
        FailureKind::KwClient,
        0,
        setup(kp, &k.suite, 100, k.seed_u64(PROP, 0))
    );
    let pp2 = kp_try!(
        k,
        PROP,
        FailureKind::KwClient,
        0,
        K::Public::from_bytes(&inst.pp.to_bytes())
    );
    let mut cp2 = match kp.client_init(&pp2) {
        Ok(c) => c,
        Err(e) if e.kind() == ErrorKind::Unsupported => {
            k.note_skip(PROP, "client_init is unsupported by this keyword PIR");
            return PASS;
        }
        Err(e) => return Err(k.fail(FailureKind::KwClient, PROP, 0, format!("client_init: {e}"))),
    };
    let mut rng = k.rng(PROP, 0);
    for i in [2usize, 40] {
        let key = SyntheticKv::key(i);
        let (q, st) = kp_try!(
            k,
            PROP,
            FailureKind::KwClient,
            0,
            kp.query(&pp2, &mut cp2, &key, &mut rng)
        );
        let a = kp_try!(
            k,
            PROP,
            FailureKind::KwClient,
            0,
            kp.answer(&inst.pp, &inst.db, &q)
        );
        let got = kp_try!(
            k,
            PROP,
            FailureKind::KwClient,
            0,
            kp.recover(&pp2, &mut cp2, st, &a)
        );
        kp_ensure!(
            k,
            PROP,
            FailureKind::KwClient,
            0,
            got.as_deref() == Some(&inst.kv.value(i)[..]),
            "a client from client_init returned {got:?} for key {i}"
        );
    }
    PASS
}

/// KW8: absent keys never panic and are accepted at a rate that does not refute `xi` of the bounds.
pub fn absent_never_panics<K: KeywordPir>(kp: &K, k: &Knobs) -> Check {
    const PROP: &str = "absent_never_panics";
    let mut inst = kp_try!(
        k,
        PROP,
        FailureKind::KwAbsent,
        0,
        setup(kp, &k.suite, 100, k.seed_u64(PROP, 0))
    );
    let mut rng = k.rng(PROP, 0);
    let n = 1000u64;
    let mut hits = 0u64;
    for i in 0..n {
        let key = SyntheticKv::absent_key(i);
        match no_panic(|| round(kp, &mut inst, &key, &mut rng)) {
            None => {
                return Err(k.fail(
                    FailureKind::KwAbsent,
                    PROP,
                    0,
                    format!("absent key {i} panicked"),
                ));
            }
            Some(Ok((Some(_), ..))) => hits += 1,
            Some(Ok(_)) => {}
            Some(Err(e)) => {
                return Err(k.fail(
                    FailureKind::KwAbsent,
                    PROP,
                    0,
                    format!("absent key {i}: {e}"),
                ));
            }
        }
    }
    let xi = kp_try!(k, PROP, FailureKind::KwAbsent, 0, kp.bounds(&inst.pp))
        .xi
        .total
        .log2()
        .exp2();
    claim_not_refuted("kw_absent_accepted", hits, n, xi)
        .map_err(|f| k.stamp(FailureKind::KwAbsent, PROP, 0, f))?;
    PASS
}

/// Apply `f` to `t`: lets the conformance macros pass a closure whose parameter type is inferred from `t`.
pub fn apply<T, R>(t: &T, f: impl FnOnce(&T) -> R) -> R {
    f(t)
}

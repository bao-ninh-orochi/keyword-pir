//! These are sanity checks, not security proofs.
//!
//! Smoke tests for the compose reductions over `MockPir`: Sigma_lane (`LinearReduction` over the toy any-lane
//! Ribbon) and Sigma_part (`PartiteReduction<MockPir, Interleave<ToyBff>>`). `MockPir` is insecure by design, so the
//! query-indistinguishability test here is a negative control: the distinguisher of `keyword_pir_testkit::smoke` must
//! flag both reductions with advantage above 0.99, or it is declared too weak. The real LWE subjects live in
//! `keyword-pir-lwe` and `keyword-pir-zoo`. What compose adds is checkable on the mock: the probe positions of Sigma_part
//! are uniform, message and work shapes do not depend on the key, no client nonce reaches `Public`, and the construction
//! `Public` decoders survive random mutations. The mutated `Public`s of all four reductions also go through
//! `client_init`, `query` and `recover` (so the adapters' `locate` and `decode` read them), mutated answers go through
//! `recover`, the compiler `Public`s are mutated, the instances of Sigma_part and Sigma_hom have distinct seeds, and
//! present and absent keys probe alike.
//!
//! Not observable here: the cell-access counts of `decode` (a plain `&[u16]` cannot count reads); the answer runs
//! and the cells they process are counted instead.
mod support;
use keyword_pir_compose::*;
use keyword_pir_core::lane::RhoPolicy;
use keyword_pir_core::wire::get_u32s;
use keyword_pir_core::*;
use keyword_pir_testkit::MockPir;
use keyword_pir_testkit::data::naive_product;
use keyword_pir_testkit::mock::MockPublic;
use keyword_pir_testkit::smoke::*;
use keyword_pir_testkit::stats::ALPHA;
use keyword_pir_testkit::toys::*;
use keyword_pir_testkit::wrappers::{Counters, Counting};
use keyword_pir_testkit::*;
use std::hint::black_box;
use support::*;

type Lane = LinearReduction<MockPir, LanePlacement<ToyRibbonLane>>;
type Part = PartiteReduction<MockPir, Interleave<ToyBff>>;

fn lane<P: LinearAnswerPir>(pir: P) -> LinearReduction<P, LanePlacement<ToyRibbonLane>> {
    let a = LanePlacement::any_lane(ToyRibbonLane::new(), 2, 0, RhoPolicy::Explicit(48)).unwrap();
    LinearReduction::new(pir, a).unwrap()
}

fn part<P: IndexPir>(pir: P) -> PartiteReduction<P, Interleave<ToyBff>> {
    PartiteReduction::new(pir, Interleave::new(ToyBff::new(3, 32)))
}

fn words_of(bytes: &[u8]) -> Vec<u32> {
    bytes
        .chunks_exact(4)
        .map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]]))
        .collect()
}

/// Advantage of the distinguisher between the keyword queries of keys 0 and 1.
fn game<K: KeywordPir>(k: &K) -> Advantage {
    let (_, mut s) = setup(k, 100, 1);
    advantage(6, 2000, &mut |which, tag| {
        let key = SyntheticKv::key(which);
        let (q, _) = k
            .query(&s.public, &mut s.client, &key, &mut rng(tag))
            .unwrap();
        words_of(&q.to_bytes())
    })
}

#[test]
fn smoke_query_indistinguishable() {
    // MockPir sends the row selector in the clear: both reductions must be flagged.
    let adv = game(&lane(MockPir::new(8)));
    assert!(
        adv.value() > 0.99,
        "Sigma_lane over MockPir not flagged: {adv:?}"
    );
    let adv = game(&part(MockPir::new(8)));
    assert!(
        adv.value() > 0.99,
        "Sigma_part over MockPir not flagged: {adv:?}"
    );
}

/// The probed row of a mock query (its one-hot selector), from the wire form `nonce | x | pad`.
fn probed_row(q: &<MockPir as IndexPir>::Query) -> usize {
    let bytes = q.to_bytes();
    let x = get_u32s(&mut &bytes[8..]).unwrap();
    assert_eq!(x.iter().filter(|&&v| v != 0).count(), 1, "one-hot selector");
    x.iter().position(|&v| v != 0).unwrap()
}

#[test]
fn smoke_probe_distribution() {
    const KEYS: usize = 6000;
    let red = part(MockPir::new(8));
    let (_, mut s) = setup(&red, 150, 1);
    let rows: Vec<usize> = s
        .public
        .pirs
        .iter()
        .map(|p| red.pir().plan_for(p).unwrap().arrangement.rows as usize)
        .collect();
    let d = red.adapter().probes();
    assert_eq!(rows.len(), d);
    // Keys outside the store: the probes are the public hashes of the key.
    let mut hist: Vec<Vec<u64>> = rows.iter().map(|&r| vec![0; r]).collect();
    for i in 0..KEYS {
        let key = SyntheticKv::key(1_000_000 + i);
        let (q, _) = red
            .query(&s.public, &mut s.client, &key, &mut rng(i as u64))
            .unwrap();
        assert_eq!(q.len(), d, "d queries per keyword query");
        for (j, qj) in q.iter().enumerate() {
            hist[j][probed_row(qj)] += 1;
        }
    }
    // A windowed adapter probes segment s + j with s uniform over S - d + 1 segments, so the law of partition j is
    // flat on its interior and ramps over one segment (`tau` rows) at each end: public and key-independent, but not
    // uniform on the edges. The chi-square (alpha = 1e-6) therefore runs on the interior rows.
    let ramp = ToyBff::default().tau as usize;
    let p_of = |h: &[u64]| {
        let e = h.iter().sum::<u64>() as f64 / h.len() as f64;
        assert!(e >= 5.0, "expected count {e} too small for chi-square");
        let stat: f64 = h.iter().map(|&o| (o as f64 - e).powi(2) / e).sum();
        chi2_sf(stat, h.len() as f64 - 1.0)
    };
    for (j, h) in hist.iter().enumerate() {
        let inner = &h[ramp..h.len() - ramp];
        let p = p_of(inner);
        assert!(
            p >= ALPHA,
            "partition {j} ({} rows): interior positions not uniform, p = {p:e}",
            h.len()
        );
    }
    // The law does not depend on the key: two disjoint families of keys give homogeneous histograms.
    let mut other: Vec<Vec<u64>> = rows.iter().map(|&r| vec![0; r]).collect();
    for i in 0..KEYS {
        let key = SyntheticKv::key(2_000_000 + i);
        let (q, _) = red
            .query(&s.public, &mut s.client, &key, &mut rng(50_000 + i as u64))
            .unwrap();
        for (j, qj) in q.iter().enumerate() {
            other[j][probed_row(qj)] += 1;
        }
    }
    for (j, (a, b)) in hist.iter().zip(&other).enumerate() {
        // Coarse bins (8 rows) keep every expected count above 5.
        let bin = |h: &[u64]| {
            let mut c = vec![0u64; h.len().div_ceil(8)];
            for (i, &v) in h.iter().enumerate() {
                c[i / 8] += v;
            }
            c
        };
        let p = chi2_homogeneity_p(&bin(a), &bin(b));
        assert!(
            p >= ALPHA,
            "partition {j}: the probe law depends on the key family, p = {p:e}"
        );
    }
    // Negative control: one key asked 6000 times probes one position, which the test must reject.
    let key = SyntheticKv::key(1_000_000);
    let mut fixed = vec![0u64; rows[0]];
    for i in 0..KEYS {
        let (q, _) = red
            .query(&s.public, &mut s.client, &key, &mut rng(77 + i as u64))
            .unwrap();
        fixed[probed_row(&q[0])] += 1;
    }
    assert!(
        p_of(&fixed) < ALPHA,
        "the uniformity test misses a constant probe"
    );
}

#[test]
fn smoke_shape_independent() {
    fn run<K: KeywordPir>(red: &K, c: &Counters, queries_per_ask: u64) {
        let (kv, mut s) = setup(red, 100, 1);
        let mut seen = std::collections::BTreeSet::new();
        for i in 0..20usize {
            // Half present, half absent.
            let key = if i % 2 == 0 {
                SyntheticKv::key(i)
            } else {
                SyntheticKv::key(5_000 + i)
            };
            c.reset();
            let (q, st) = red
                .query(&s.public, &mut s.client, &key, &mut rng(i as u64))
                .unwrap();
            let a = red.answer(&s.public, &s.server, &q).unwrap();
            let got = red.recover(&s.public, &mut s.client, st, &a).unwrap();
            if i % 2 == 0 {
                assert_eq!(got.as_deref(), Some(&kv.value(i)[..]));
            }
            seen.insert((
                q.encoded_len(),
                q.payload_len(),
                a.encoded_len(),
                a.payload_len(),
                Counters::get(&c.queries),
                Counters::get(&c.answer_runs),
                Counters::get(&c.answers_sent),
                c.cells_per_run(),
            ));
        }
        assert_eq!(seen.len(), 1, "shape depends on the key: {seen:?}");
        assert_eq!(seen.iter().next().unwrap().4, queries_per_ask);
    }
    let pir = Counting::new(MockPir::new(8));
    let c = pir.counters();
    run(&lane(pir), &c, 1);
    let pir = Counting::new(MockPir::new(8));
    let c = pir.counters();
    let d = Interleave::new(ToyBff::new(3, 32)).probes() as u64;
    run(&part(pir), &c, d);
}

#[test]
fn smoke_no_secret_in_public() {
    fn nonces<K: KeywordPir>(red: &K, pull: impl Fn(&K::Query) -> Vec<[u8; 8]>) {
        let (_, mut s) = setup(red, 100, 1);
        let public = s.public.to_bytes();
        let key = SyntheticKv::key(3);
        let mut all = Vec::new();
        for t in [1u64, 2] {
            let (q, _) = red
                .query(&s.public, &mut s.client, &key, &mut rng(t))
                .unwrap();
            all.push(pull(&q));
        }
        for n in all.iter().flatten() {
            assert!(
                !public.windows(8).any(|w| w == n),
                "a client nonce occurs in Public"
            );
            // The search has power: it finds the nonce once it is planted.
            let mut planted = public.clone();
            planted.extend_from_slice(n);
            assert!(planted.windows(8).any(|w| w == n), "search control");
        }
        // Fresh client randomness per keyword query: the nonces differ query to query.
        assert!(
            all[0].iter().zip(&all[1]).all(|(a, b)| a != b),
            "nonce reused across queries"
        );
    }
    nonces(&lane(MockPir::new(8)), |q| vec![*q.nonce()]);
    nonces(&part(MockPir::new(8)), |q| {
        q.iter().map(|m| *m.nonce()).collect()
    });
}

#[test]
fn smoke_wire_hardening() {
    const ROUNDS: u32 = 10_000;
    let red = lane(MockPir::new(8));
    let (_, mut s) = setup(&red, 100, 1);
    let (q, st) = red
        .query(&s.public, &mut s.client, &SyntheticKv::key(3), &mut rng(1))
        .unwrap();
    let a = red.answer(&s.public, &s.server, &q).unwrap();
    drop(st);
    // The construction Public: a mutated one decodes or fails, and `cost` / `bounds` on it never panic.
    let h = wire_hardening::<<Lane as KeywordPir>::Public, _>(
        "LinearPublic",
        &mut rng(10),
        &s.public.to_bytes(),
        ROUNDS,
        |pp| {
            let _ = red.cost(pp);
            let _ = red.bounds(pp);
        },
    );
    assert!(h.rejected > 0, "{h:?}");
    wire_hardening::<<MockPir as IndexPir>::Query, _>(
        "MockQuery",
        &mut rng(11),
        &q.to_bytes(),
        ROUNDS,
        |q| {
            let _ = red.answer(&s.public, &s.server, q);
        },
    );
    wire_hardening::<<MockPir as IndexPir>::Answer, _>(
        "MockAnswer",
        &mut rng(12),
        &a.to_bytes(),
        ROUNDS,
        |_| {},
    );
    let pr = part(MockPir::new(8));
    let (_, ps) = setup(&pr, 150, 1);
    wire_hardening::<<Part as KeywordPir>::Public, _>(
        "PartitePublic",
        &mut rng(13),
        &ps.public.to_bytes(),
        ROUNDS,
        |pp| {
            let _ = pr.cost(pp);
            let _ = pr.bounds(pp);
        },
    );
}

// ---- the client paths of every reduction (#36) ------------------------------------------------------------------

/// The keys of the client-path tests: present, then absent.
fn client_keys() -> Vec<Vec<u8>> {
    vec![
        SyntheticKv::key(3),
        SyntheticKv::key(40),
        SyntheticKv::absent_key(1),
        SyntheticKv::absent_key(2),
    ]
}

/// A server controls `pp` and the answer. Mutated construction `Public`s go through `client_init`, `query` (the
/// adapter's `locate`) and `recover` (its `decode`) for present and absent keys, and mutated answers go through
/// `recover` with a fresh state: nothing may panic, and a `Public` that `client_init` accepts must not make `query`
/// succeed for some keys and fail for others, since the failure would tell the server which keyword was asked (#113).
/// A wrong value is not asserted: a malicious `pp` can claim any value, and the model has no authentication.
fn client_path_hardening<K: KeywordPir>(name: &str, red: &K) {
    const ROUNDS: u32 = 3_000;
    let (_, mut s) = setup(red, 100, 1);
    let keys = client_keys();
    let honest: Vec<K::Answer> = keys
        .iter()
        .map(|k| {
            let (q, _) = red.query(&s.public, &mut s.client, k, &mut rng(5)).unwrap();
            red.answer(&s.public, &s.server, &q).unwrap()
        })
        .collect();
    let h =
        wire_hardening::<K::Public, _>(name, &mut rng(20), &s.public.to_bytes(), ROUNDS, |pp| {
            black_box(red.cost(pp).ok());
            black_box(red.bounds(pp).ok());
            if red.client_init(pp).is_err() {
                return;
            }
            let mut outcomes = std::collections::BTreeSet::new();
            for (key, a) in keys.iter().zip(&honest) {
                // A fresh client per key: a stateful PIR with a query budget would fail the later keys.
                let Ok(mut client) = red.client_init(pp) else {
                    return;
                };
                let r = red.query(pp, &mut client, key, &mut rng(5));
                outcomes.insert(r.is_ok());
                if let Ok((_, st)) = r {
                    black_box(red.recover(pp, &mut client, st, a).ok());
                }
            }
            assert!(
                outcomes.len() == 1,
                "{name}: a Public that client_init accepts lets query succeed for some keys only"
            );
        });
    assert!(h.rejected > 0 && h.accepted > 0, "{name}: {h:?}");
    wire_hardening::<K::Answer, _>(name, &mut rng(21), &honest[0].to_bytes(), ROUNDS, |a| {
        let mut client = red.client_init(&s.public).unwrap();
        let (_, st) = red
            .query(&s.public, &mut client, &keys[0], &mut rng(5))
            .unwrap();
        black_box(red.recover(&s.public, &mut client, st, a).ok());
    });
}

#[test]
fn smoke_client_paths_of_the_four_reductions() {
    client_path_hardening(
        "GenericPublic",
        &GenericReduction::new(MockPir::new(8), ToyBff::new(3, 32)),
    );
    client_path_hardening("PartitePublic", &part(MockPir::new(8)));
    client_path_hardening(
        "HomomorphicPublic",
        &HomomorphicReduction::new(MockPir::new(8), Interleave::new(ToyBff::new(3, 32))).unwrap(),
    );
    client_path_hardening("LinearPublic", &lane(MockPir::new(8)));
}

/// The `Public` of a compiler is read by `geometry`, `locate`, `bounds` and `decode`: a mutated one decodes or is
/// refused, and none of them panics on it.
fn adapter_public_hardening<A: Adapter>(name: &str, a: &A) {
    let kv = store(100, "36");
    let codec = PayloadCodec::new(32, 16, PlainSpace::pow2(8).unwrap()).unwrap();
    let e = a
        .encode(&kv, &codec, &mut BuildCtx::new(Seed::from_u64(1)))
        .unwrap();
    let keys = client_keys();
    let honest: Vec<Vec<Vec<u16>>> = keys
        .iter()
        .map(|k| {
            let mut probes = Vec::new();
            a.locate(&e.public, k, &mut probes);
            probes
                .iter()
                .map(|p| e.db.cell(p).map_or(vec![0u16; 4], <[u16]>::to_vec))
                .collect()
        })
        .collect();
    let h = wire_hardening::<A::Public, _>(name, &mut rng(30), &e.public.to_bytes(), 5_000, |pp| {
        black_box(a.geometry(pp));
        black_box(a.bounds(pp));
        black_box(a.codec(pp));
        let mut probes = Vec::new();
        for (k, cells) in keys.iter().zip(&honest) {
            a.locate(pp, k, &mut probes);
            let refs: Vec<&[u16]> = cells.iter().map(Vec::as_slice).collect();
            black_box(a.decode(pp, k, &refs));
        }
    });
    assert!(h.rejected > 0 && h.accepted > 0, "{name}: {h:?}");
}

#[test]
fn smoke_compiler_publics() {
    adapter_public_hardening("StackPublic", &Stack::new(ToyBff::new(3, 32)));
    adapter_public_hardening(
        "StackPublic<Interleave>",
        &Stack::new(Interleave::new(ToyBff::new(3, 32))),
    );
    adapter_public_hardening("InterleavePublic", &Interleave::new(ToyBff::new(3, 32)));
}

fn linear_public_hardening<L: LinearAdapter>(name: &str, l: &L) {
    let kv = store(100, "36");
    let codec = PayloadCodec::new(32, 16, PlainSpace::pow2(8).unwrap()).unwrap();
    let e = l
        .encode(&kv, &codec, &mut BuildCtx::new(Seed::from_u64(1)))
        .unwrap();
    let keys = client_keys();
    let honest: Vec<Vec<u16>> = keys
        .iter()
        .map(|k| naive_product(&l.locate(&e.public, k), &e.db))
        .collect();
    let h = wire_hardening::<L::Public, _>(name, &mut rng(31), &e.public.to_bytes(), 5_000, |pp| {
        black_box(l.geometry(pp));
        black_box(l.bounds(pp));
        black_box(l.codec(pp));
        for (k, y) in keys.iter().zip(&honest) {
            black_box(l.locate(pp, k));
            black_box(l.decode(pp, k, y));
        }
    });
    assert!(h.rejected > 0 && h.accepted > 0, "{name}: {h:?}");
}

#[test]
fn smoke_linear_compiler_publics() {
    linear_public_hardening("OneLanePublic", &OneLane::new(ToyBff::new(3, 32)));
    linear_public_hardening(
        "WholeRowsPublic",
        &WholeRows::new(ToyRibbon::new(32), RowShape::Kpir, 1).unwrap(),
    );
}

/// Sigma_part and Sigma_hom give each instance its own seed (`child_indexed`): a shared context would let one
/// instance's state recover another's answers (thm-partite step 1).
#[test]
fn smoke_instances_have_distinct_seeds() {
    fn distinct(salts: &[u64], what: &str) {
        let set: std::collections::BTreeSet<u64> = salts.iter().copied().collect();
        assert!(
            salts.len() > 1 && set.len() == salts.len(),
            "{what}: {salts:?}"
        );
    }
    let red = part(MockPir::new(8));
    let (_, s) = setup(&red, 100, 1);
    distinct(
        &s.public
            .pirs
            .iter()
            .map(MockPublic::salt)
            .collect::<Vec<_>>(),
        "Sigma_part",
    );
    let red =
        HomomorphicReduction::new(MockPir::new(8), Interleave::new(ToyBff::new(3, 32))).unwrap();
    let (_, s) = setup(&red, 100, 1);
    distinct(
        &s.public
            .pirs
            .iter()
            .map(MockPublic::salt)
            .collect::<Vec<_>>(),
        "Sigma_hom",
    );
}

/// Keys that are in the store and keys that are not probe the same law: both are hashed to positions. Two
/// independent samples of present and absent keys are compared by the distinguisher of the testkit. (Over the
/// insecure mock the query shows the row, so the test sees only the law of the positions, which is what the
/// adapter's hash fixes; the tests of the LWE crates cover what the PIR hides.)
#[test]
fn smoke_present_and_absent_keys_probe_alike() {
    const M: usize = 600;
    let red = part(MockPir::new(8));
    let (_, mut s) = setup(&red, M, 1);
    let adv = advantage(3, M, &mut |which, tag| {
        let key = if which == 0 {
            SyntheticKv::key((tag as usize) % M)
        } else {
            SyntheticKv::absent_key(tag)
        };
        let (q, _) = red
            .query(&s.public, &mut s.client, &key, &mut rng(tag))
            .unwrap();
        words_of(&q.to_bytes())
    });
    assert_eq!(
        adv.alt_rejects, 0,
        "present keys probe another law than absent ones: {adv:?}"
    );
}

//! Edge stores, the lite no-panic sweep and the config-mismatch check.

use super::*;
use crate::kv::{DupKv, LongValueKv, SyntheticKv};
use crate::{kp_ensure, kp_try};

struct Keys(Vec<(Vec<u8>, Vec<u8>)>, usize);

impl KvSource for Keys {
    fn len(&self) -> usize {
        self.0.len()
    }
    fn value_len(&self) -> usize {
        self.1
    }
    fn key_into(&self, i: usize, out: &mut Vec<u8>) -> Result<()> {
        out.clear();
        out.extend_from_slice(&self.0[i].0);
        Ok(())
    }
    fn value_into(&self, i: usize, out: &mut [u8]) -> Result<()> {
        out.copy_from_slice(&self.0[i].1);
        Ok(())
    }
}

/// ADP-A7: tiny stores, the empty store, duplicate keys, an empty key, a 4 KiB key and a wrong value length are
/// clean results (`Ok` or a typed `Err`), never panics; `encode_robust`: encoding succeeds for every store size
/// from `min_store` on and several seeds.
pub fn edge_stores<A: Adapter>(a: &A, k: &Knobs) -> Check {
    const PROP: &str = "edge_stores";
    let codec = kp_try!(
        k,
        PROP,
        FailureKind::EdgeStore,
        0,
        PayloadCodec::new(
            a.fingerprint_bits(),
            u32::try_from(k.value_len).unwrap_or(16),
            k.space()
        )
    );
    let enc = |kv: &dyn KvSource, seed: u64| {
        no_panic(|| {
            a.encode(kv, &codec, &mut BuildCtx::new(Seed::from_u64(seed)))
                .map(|e| e.public)
        })
    };
    for m in [1usize, 2] {
        let kv = SyntheticKv::new(m, k.value_len, "edge");
        if enc(&kv, 1).is_none() {
            return Err(k.fail(
                FailureKind::EdgeStore,
                PROP,
                0,
                format!("encode of m = {m} panicked"),
            ));
        }
    }
    match enc(&SyntheticKv::new(0, k.value_len, "edge"), 1) {
        None => {
            return Err(k.fail(
                FailureKind::EdgeStore,
                PROP,
                1,
                "encode of the empty store panicked",
            ));
        }
        Some(r) => kp_ensure!(
            k,
            PROP,
            FailureKind::EdgeStore,
            1,
            r.is_ok() == k.empty_store_ok,
            "the empty store gave {:?}, expected ok = {}",
            r.as_ref().err(),
            k.empty_store_ok
        ),
    }
    match enc(&DupKv(SyntheticKv::new(50, k.value_len, "edge")), 1) {
        None => {
            return Err(k.fail(
                FailureKind::EdgeStore,
                PROP,
                2,
                "encode with a duplicate key panicked",
            ));
        }
        Some(Ok(_)) => {
            return Err(k.fail(
                FailureKind::EdgeStore,
                PROP,
                2,
                "a duplicate key was accepted",
            ));
        }
        Some(Err(_)) => {}
    }
    match enc(
        &LongValueKv(SyntheticKv::new(50, k.value_len, "edge"), 3),
        1,
    ) {
        None => {
            return Err(k.fail(
                FailureKind::EdgeStore,
                PROP,
                3,
                "encode with a wrong value length panicked",
            ));
        }
        Some(Ok(_)) => {
            return Err(k.fail(
                FailureKind::EdgeStore,
                PROP,
                3,
                "a wrong value length was accepted",
            ));
        }
        Some(Err(_)) => {}
    }
    // An empty key and a 4 KiB key among ordinary keys.
    let mut pairs: Vec<(Vec<u8>, Vec<u8>)> = (0..60)
        .map(|i| (SyntheticKv::key(i), vec![i as u8; k.value_len]))
        .collect();
    pairs.push((Vec::new(), vec![7; k.value_len]));
    pairs.push((vec![0xAB; 4096], vec![9; k.value_len]));
    let kv = Keys(pairs, k.value_len);
    let mut ctx = BuildCtx::new(Seed::from_u64(k.seed_u64(PROP, 4)));
    match no_panic(|| a.encode(&kv, &codec, &mut ctx)) {
        None => {
            return Err(k.fail(
                FailureKind::EdgeStore,
                PROP,
                4,
                "encode with an empty or 4 KiB key panicked",
            ));
        }
        Some(Err(e)) => {
            return Err(k.fail(
                FailureKind::EdgeStore,
                PROP,
                4,
                format!("encode with an empty or 4 KiB key failed: {e}"),
            ));
        }
        Some(Ok(e)) => {
            for i in 60..62 {
                let (mut key, mut val) = (Vec::new(), vec![0u8; k.value_len]);
                let _ = kv.key_into(i, &mut key);
                let _ = kv.value_into(i, &mut val);
                kp_ensure!(
                    k,
                    PROP,
                    FailureKind::EdgeStore,
                    4,
                    lookup(a, &e.public, &e.db, &key).as_deref() == Some(&val[..]),
                    "the empty or 4 KiB key does not decode"
                );
            }
        }
    }
    // encode_robust
    let sizes: &[usize] = &[1, 2, 3, 5, 8, 13, 21, 34, 55, 89, 144, 233, 300];
    for &m in sizes.iter().filter(|&&m| m >= k.min_store.max(1)) {
        for s in 0..6u64 {
            let kv = SyntheticKv::new(m, k.value_len, "robust");
            let r = enc(&kv, k.seed_u64(PROP, 5) ^ (s << 8));
            kp_ensure!(
                k,
                PROP,
                FailureKind::EdgeStore,
                5,
                matches!(r, Some(Ok(_))),
                "encode failed for m = {m}, seed index {s}: {:?}",
                r.and_then(Result::err)
            );
        }
    }
    PASS
}

/// ADP-A7: random cells to `decode`, random keys to `locate`, hostile bytes to `Public::decode` never panic;
/// empty cells, cells one element short or too long and wrong cell counts never panic `decode`; a corrupt
/// `Public` never panics any method.
pub fn no_panic_lite<A: Adapter>(a: &A, k: &Knobs) -> Check {
    const PROP: &str = "no_panic_lite";
    let mut rng = k.rng(PROP, 0);
    let b = kp_try!(
        k,
        PROP,
        FailureKind::Panic,
        0,
        build(a, k, 100, k.seed_u64(PROP, 0), 1)
    );
    let pp = &b.enc.public;
    let w = a.geometry(pp).cell_width as usize;
    let d = a.probes();
    let p = u64::from(k.space().modulus());
    let mut probes = Vec::new();
    for case in 0..200u32 {
        let key: Vec<u8> = (0..below(&mut rng, 40))
            .map(|_| u8::try_from(below(&mut rng, 256)).unwrap_or(0))
            .collect();
        let cells: Vec<Vec<u16>> = (0..d)
            .map(|_| {
                (0..w)
                    .map(|_| u16::try_from(below(&mut rng, p)).unwrap_or(0))
                    .collect()
            })
            .collect();
        let refs: Vec<&[u16]> = cells.iter().map(Vec::as_slice).collect();
        let ok = no_panic(|| {
            a.locate(pp, &key, &mut probes);
            let _ = a.decode(pp, &key, &refs);
        });
        kp_ensure!(
            k,
            PROP,
            FailureKind::Panic,
            case,
            ok.is_some(),
            "locate/decode panicked on random input"
        );
    }
    // Empty and ragged cells (one element short and one too long), wrong cell counts.
    let empty: Vec<&[u16]> = vec![&[]; d];
    let short: Vec<&[u16]> = vec![&[]; d.saturating_sub(1)];
    let long: Vec<&[u16]> = vec![&[]; d + 1];
    let (under, over) = (vec![1u16; w.saturating_sub(1)], vec![1u16; w + 1]);
    let under: Vec<&[u16]> = vec![&under; d];
    let over: Vec<&[u16]> = vec![&over; d];
    for (what, cells) in [
        ("empty cells", &empty),
        ("cells one element short", &under),
        ("cells one element too long", &over),
        ("too few cells", &short),
        ("too many cells", &long),
        ("no cells", &Vec::new()),
    ] {
        let key = SyntheticKv::key(1);
        kp_ensure!(
            k,
            PROP,
            FailureKind::Panic,
            0,
            no_panic(|| {
                let _ = a.decode(pp, &key, cells);
            })
            .is_some(),
            "decode panicked on {what}"
        );
    }
    // Hostile and corrupt Public values.
    for junk in [vec![], vec![0xFF; 64], vec![0; 64]] {
        kp_ensure!(
            k,
            PROP,
            FailureKind::Panic,
            0,
            no_panic(|| {
                let _ = A::Public::from_bytes(&junk);
            })
            .is_some(),
            "Public::decode panicked"
        );
    }
    for (case, bad) in mutants(pp, 96, &mut rng).into_iter().enumerate() {
        let case = u32::try_from(case).unwrap_or(0);
        for i in 0..20usize {
            let key = SyntheticKv::key(i);
            a.locate(pp, &key, &mut probes);
            let Some(cells) = cells_of(&b.enc.db, &probes) else {
                continue;
            };
            let res = no_panic(|| {
                let mut p2 = Vec::new();
                a.locate(&bad, &key, &mut p2);
                let _ = (
                    a.geometry(&bad),
                    a.bounds(&bad),
                    a.codec(&bad),
                    a.part_len(&bad, 0),
                );
                a.decode(&bad, &key, &cells)
            });
            match res {
                None => {
                    return Err(k.fail(
                        FailureKind::Panic,
                        PROP,
                        case,
                        "an adapter method panicked on a corrupt Public",
                    ));
                }
                // A bit flip may leave a self-consistent Public (a ceiling in the codec), so decode may
                // legitimately return Some: only a panic is a failure here (A7). `None` for mismatched
                // configurations is the job of `config_mismatch` (A9).
                Some(_) => {}
            }
        }
    }
    PASS
}

/// ADP-A9, rule R1: an adapter configured differently from the one stored in `Public` (another `d`, beta or
/// arity) returns `None`, never a wrong value. Needs the `mismatch` constructor; without it the property is
/// recorded as skipped ([`Knobs::note_skip`]) and passes.
pub fn config_mismatch<A: Adapter>(a: &A, mismatch: Option<&A>, k: &Knobs) -> Check {
    const PROP: &str = "config_mismatch";
    let Some(other) = mismatch else {
        k.note_skip(
            PROP,
            "no `mismatch` constructor: a differently configured adapter is not tried",
        );
        return PASS;
    };
    let b = kp_try!(
        k,
        PROP,
        FailureKind::ConfigMismatch,
        0,
        build(a, k, 100, k.seed_u64(PROP, 0), 1)
    );
    let pp = &b.enc.public;
    let (mut p1, mut p2) = (Vec::new(), Vec::new());
    for i in 0..100usize {
        let key = SyntheticKv::key(i);
        a.locate(pp, &key, &mut p1);
        let Some(cells) = cells_of(&b.enc.db, &p1) else {
            continue;
        };
        let ok = no_panic(|| {
            other.locate(pp, &key, &mut p2);
            other.decode(pp, &key, &cells)
        });
        match ok {
            None => {
                return Err(k.fail(
                    FailureKind::ConfigMismatch,
                    PROP,
                    0,
                    "the mismatched adapter panicked",
                ));
            }
            Some(Some(_)) => {
                return Err(k.fail(
                    FailureKind::ConfigMismatch,
                    PROP,
                    0,
                    "a differently configured adapter decoded a key",
                ));
            }
            Some(None) => {}
        }
    }
    PASS
}

// `access_count_constant` (item 9) is not implemented. It would check that
// `decode` reads the same cells for present and absent keys, so that no early return leaks which key matched. A
// plain `&[u16]` cannot count reads, and nothing observable in `decode`'s result tells whether a cell was
// touched, so the check needs a seam in core and is DEFERRED. Sketch: give `Adapter::decode` a `Cells<'_>` view
// (a newtype over `&[&[u16]]` with `get(j) -> &[u16]`) whose `get` bumps a `Cell<u64>` counter behind a
// `read-count` feature of core (a plain wrapper without the feature); the check then decodes a present and an
// absent key of one store through a counting view and asserts equal per-probe read counts, and a mutant
// `Scf::decode` that returns on the first matching slot fails it. The change touches every adapter's `decode`
// signature, so it belongs to a core change, not to the testkit.

//! `adapter_conformance!`: the invariants A1-A9 of 05 section 1.8 (prefixed `ADP-`), 08 section 3.
use super::*;
use crate::data::hex;
use crate::kv::{DupKv, LongValueKv, SyntheticKv};
use crate::stats::{claim_not_refuted, rate_in};
use crate::toys::DECLARED_PHASES;
use crate::{kp_ensure, kp_try};

/// A built store: the source, the codec and the adapter's output.
pub(crate) struct Built<A: Adapter> {
    pub kv: SyntheticKv,
    pub codec: PayloadCodec,
    pub enc: Encoded<A>,
}

/// Encode a synthetic store of `m` pairs.
pub(crate) fn build<A: Adapter>(
    a: &A,
    k: &Knobs,
    m: usize,
    seed: u64,
    threads: usize,
) -> Result<Built<A>> {
    let kv = SyntheticKv::new(m, k.value_len, &k.suite);
    let codec = PayloadCodec::new(
        a.fingerprint_bits(),
        u32::try_from(k.value_len).map_err(|_| Error::invalid("value length"))?,
        k.space(),
    )?;
    let mut ctx = BuildCtx::new(Seed::from_u64(seed)).with_threads(threads);
    let enc = a.encode(&kv, &codec, &mut ctx)?;
    Ok(Built { kv, codec, enc })
}

/// The cells `probes` name in `db`, or `None` if one is out of range.
pub(crate) fn cells_of<'a>(db: &'a RelaxedDb, probes: &[Probe]) -> Option<Vec<&'a [u16]>> {
    probes.iter().map(|p| db.cell(p)).collect()
}

/// Locate, fetch the cells from the relaxed database and decode.
pub(crate) fn lookup<A: Adapter>(
    a: &A,
    pp: &A::Public,
    db: &RelaxedDb,
    key: &[u8],
) -> Option<Vec<u8>> {
    let mut probes = Vec::new();
    a.locate(pp, key, &mut probes);
    let cells = cells_of(db, &probes)?;
    a.decode(pp, key, &cells)
}

/// Independent setups of the statistical branch of `present_decode` (D84 (7)): failures of keys of one build
/// are not independent, so a `delta_R` above `2^-30` is tested over this many builds with fresh seeds.
pub const STAT_SETUPS: u32 = 16;

/// ADP-A4: every present key (all if `m <= 2000`, else 2000 sampled) decodes to its value; zero failures when
/// the claimed `delta_R <= 2^-30`. A larger claim is tested statistically over [`STAT_SETUPS`] small setups
/// with fresh seeds (`m / 16` keys each, D84 (7)): the failures of the keys of one build are not independent, so
/// a binomial test on one store would not hold; the claim is the mean of the builds' own `delta_R`
/// (Clopper-Pearson against it).
pub fn present_decode<A: Adapter>(a: &A, k: &Knobs) -> Check {
    const PROP: &str = "present_decode";
    let m = k.store_m();
    let b = kp_try!(
        k,
        PROP,
        FailureKind::PresentDecode,
        0,
        build(a, k, m, k.seed_u64(PROP, 0), 1)
    );
    let pp = &b.enc.public;
    let delta = a.bounds(pp).log2_delta;
    if delta.log2() > -30.0 {
        return present_decode_statistical(a, k);
    }
    let mut rng = k.rng(PROP, 0);
    let idx: Vec<usize> = if m <= 2000 {
        (0..m).collect()
    } else {
        (0..2000)
            .map(|_| usize::try_from(below(&mut rng, m as u64)).unwrap_or(0))
            .collect()
    };
    let fails = present_failures(a, &b, &idx);
    kp_ensure!(
        k,
        PROP,
        FailureKind::PresentDecode,
        0,
        fails == 0,
        "{fails} of {} present keys failed to decode (claimed delta 2^{})",
        idx.len(),
        delta.log2()
    );
    PASS
}

fn present_failures<A: Adapter>(a: &A, b: &Built<A>, idx: &[usize]) -> u64 {
    let mut fails = 0u64;
    for &i in idx {
        let key = SyntheticKv::key(i);
        if lookup(a, &b.enc.public, &b.enc.db, &key).as_deref() != Some(&b.kv.value(i)[..]) {
            fails += 1;
        }
    }
    fails
}

/// The statistical branch of [`present_decode`]: [`STAT_SETUPS`] builds of `m / 16` keys under seeds of cases
/// `0..16`, the failures and the keys summed, the claim the keys-weighted mean of the builds' `delta_R`.
fn present_decode_statistical<A: Adapter>(a: &A, k: &Knobs) -> Check {
    const PROP: &str = "present_decode";
    let per = (k.store_m() / STAT_SETUPS as usize).max(k.min_store).max(2);
    let (mut fails, mut trials, mut claim) = (0u64, 0u64, 0.0f64);
    for case in 0..STAT_SETUPS {
        let b = kp_try!(
            k,
            PROP,
            FailureKind::PresentDecode,
            case,
            build(a, k, per, k.seed_u64(PROP, case), 1)
        );
        let idx: Vec<usize> = (0..per).collect();
        fails += present_failures(a, &b, &idx);
        trials += per as u64;
        claim += per as f64 * a.bounds(&b.enc.public).log2_delta.log2().exp2();
    }
    claim_not_refuted("present_decode", fails, trials, claim / trials as f64)
        .map_err(|f| k.stamp(FailureKind::PresentDecode, PROP, 0, f))?;
    PASS
}

/// ADP-A4: the false-positive rate on absent keys does not refute `xi_R`, measured on the `small_f` instance
/// (D84: `f = 8` at 2^15 absent keys in the Tiny tier). Skipped with a printed reason when no `small_f` is given
/// and `f > 20`.
pub fn absent_fp_rate<A: Adapter>(a: &A, small: Option<&A>, k: &Knobs) -> Check {
    const PROP: &str = "absent_fp_rate";
    let inst = match small {
        Some(s) => s,
        None if a.fingerprint_bits() <= 20 => a,
        None => {
            k.note_skip(
                PROP,
                &format!("f = {} > 20 and no small_f instance", a.fingerprint_bits()),
            );
            return PASS;
        }
    };
    let b = kp_try!(
        k,
        PROP,
        FailureKind::AbsentFp,
        0,
        build(inst, k, k.store_m(), k.seed_u64(PROP, 0), 1)
    );
    let pp = &b.enc.public;
    let n = k.absent_keys();
    let mut hits = 0u64;
    for i in 0..n {
        if lookup(inst, pp, &b.enc.db, &SyntheticKv::absent_key(i)).is_some() {
            hits += 1;
        }
    }
    let xi = inst.bounds(pp).log2_xi.log2().exp2();
    claim_not_refuted("absent_fp_rate", hits, n, xi)
        .map_err(|f| k.stamp(FailureKind::AbsentFp, PROP, 0, f))?;
    if k.exact_xi {
        rate_in("absent_fp_rate_exact", hits, n, xi / 4.0, xi)
            .map_err(|f| k.stamp(FailureKind::AbsentFp, PROP, 1, f))?;
    }
    PASS
}

/// ADP-A1, ADP-A6, rule R3: `locate` and `decode` from a `Public` rebuilt from wire bytes into a fresh adapter
/// instance give identical results, and the master seed does not occur in `Public`.
pub fn public_only<A: Adapter>(a: &A, other: &A, k: &Knobs) -> Check {
    const PROP: &str = "public_only";
    let seed = k.seed_u64(PROP, 0);
    let b = kp_try!(
        k,
        PROP,
        FailureKind::PublicNotPublic,
        0,
        build(a, k, 200, seed, 1)
    );
    let pp = &b.enc.public;
    let bytes = pp.to_bytes();
    kp_ensure!(
        k,
        PROP,
        FailureKind::PublicNotPublic,
        0,
        pp.encoded_len() == bytes.len(),
        "encoded_len != written length"
    );
    let master = *Seed::from_u64(seed).as_bytes();
    kp_ensure!(
        k,
        PROP,
        FailureKind::PublicLeak,
        0,
        !bytes.windows(32).any(|w| w == master),
        "the build seed {} occurs in Public",
        hex(&master[..8])
    );
    let pp2 = kp_try!(
        k,
        PROP,
        FailureKind::PublicNotPublic,
        0,
        A::Public::from_bytes(&bytes)
    );
    let (mut p1, mut p2) = (Vec::new(), Vec::new());
    for i in 0..200usize {
        for key in [SyntheticKv::key(i), SyntheticKv::absent_key(i as u64)] {
            a.locate(pp, &key, &mut p1);
            other.locate(&pp2, &key, &mut p2);
            kp_ensure!(
                k,
                PROP,
                FailureKind::PublicNotPublic,
                0,
                p1 == p2,
                "locate differs after a Public round trip for {}",
                hex(&key)
            );
            if let Some(cells) = cells_of(&b.enc.db, &p1) {
                kp_ensure!(
                    k,
                    PROP,
                    FailureKind::PublicNotPublic,
                    0,
                    a.decode(pp, &key, &cells) == other.decode(&pp2, &key, &cells),
                    "decode differs after a Public round trip for {}",
                    hex(&key)
                );
            }
        }
    }
    PASS
}

/// ADP-A5: one seed gives byte-identical `db` and `Public` for `threads` 1 and 4; another seed gives another
/// `Public`; `locate` is repeatable; `BuildCtx` records only declared phase names.
pub fn deterministic<A: Adapter>(a: &A, k: &Knobs) -> Check {
    const PROP: &str = "deterministic";
    let seed = k.seed_u64(PROP, 0);
    let kv = SyntheticKv::new(100, k.value_len, &k.suite);
    let codec = kp_try!(
        k,
        PROP,
        FailureKind::Nondeterministic,
        0,
        PayloadCodec::new(
            a.fingerprint_bits(),
            u32::try_from(k.value_len).unwrap_or(16),
            k.space()
        )
    );
    let run = |seed: u64,
               threads: usize|
     -> core::result::Result<(Encoded<A>, Vec<&'static str>), Failure> {
        let mut ctx = BuildCtx::new(Seed::from_u64(seed)).with_threads(threads);
        let e = kp_try!(
            k,
            PROP,
            FailureKind::Nondeterministic,
            0,
            a.encode(&kv, &codec, &mut ctx)
        );
        let names = ctx.phases().iter().map(|r| r.name).collect();
        Ok((e, names))
    };
    let (e1, phases) = run(seed, 1)?;
    let (e4, _) = run(seed, 4)?;
    kp_ensure!(
        k,
        PROP,
        FailureKind::Nondeterministic,
        0,
        e1.db == e4.db,
        "db differs between threads 1 and 4"
    );
    kp_ensure!(
        k,
        PROP,
        FailureKind::Nondeterministic,
        0,
        !bytes_differ(&e1.public, &e4.public),
        "Public differs between threads 1 and 4"
    );
    let (e2, _) = run(seed.wrapping_add(1), 1)?;
    kp_ensure!(
        k,
        PROP,
        FailureKind::Nondeterministic,
        0,
        bytes_differ(&e1.public, &e2.public),
        "another seed gave the same Public"
    );
    if let Some(bad) = phases.iter().find(|n| !DECLARED_PHASES.contains(n)) {
        return Err(k.fail(
            FailureKind::PhaseLog,
            PROP,
            0,
            format!("undeclared phase name {bad:?}"),
        ));
    }
    let (mut l1, mut l2) = (Vec::new(), Vec::new());
    for i in 0..50usize {
        let key = SyntheticKv::key(i);
        a.locate(&e1.public, &key, &mut l1);
        a.locate(&e1.public, &key, &mut l2);
        kp_ensure!(
            k,
            PROP,
            FailureKind::Nondeterministic,
            0,
            l1 == l2,
            "two calls of locate for one key differ"
        );
    }
    PASS
}

/// ADP-A2, rule R4: exactly `probes()` probes for present and absent keys, each part and position in range.
pub fn locate_total<A: Adapter>(a: &A, k: &Knobs) -> Check {
    const PROP: &str = "locate_total";
    let b = kp_try!(
        k,
        PROP,
        FailureKind::LocateTotal,
        0,
        build(a, k, k.store_m(), k.seed_u64(PROP, 0), 1)
    );
    let pp = &b.enc.public;
    let geo = a.geometry(pp);
    let mut probes = Vec::new();
    for i in 0..500usize {
        for key in [
            SyntheticKv::key(i % k.store_m()),
            SyntheticKv::absent_key(i as u64),
        ] {
            a.locate(pp, &key, &mut probes);
            kp_ensure!(
                k,
                PROP,
                FailureKind::LocateTotal,
                0,
                probes.len() == a.probes(),
                "{} probes, want {}",
                probes.len(),
                a.probes()
            );
            for p in &probes {
                let ok = geo
                    .part_lens
                    .get(p.part as usize)
                    .is_some_and(|&l| p.pos < l);
                kp_ensure!(
                    k,
                    PROP,
                    FailureKind::LocateTotal,
                    0,
                    ok,
                    "probe {p:?} is outside the geometry {:?}",
                    geo.part_lens
                );
            }
        }
    }
    PASS
}

/// ADP-A3, ADP-A8: `plan(shape, codec)` matches the built geometry, `d`, cell width, expansion and public
/// bytes; `bounds(pp)` exists; every element is below `2^kappa`; `codec(pp)` is the codec used.
pub fn plan_matches_build<A: Adapter>(a: &A, k: &Knobs) -> Check {
    const PROP: &str = "plan_matches_build";
    for (case, m) in [20usize, 100, k.store_m()].into_iter().enumerate() {
        let case = u32::try_from(case).unwrap_or(0);
        let b = kp_try!(
            k,
            PROP,
            FailureKind::PlanMismatch,
            case,
            build(a, k, m, k.seed_u64(PROP, case), 1)
        );
        let pp = &b.enc.public;
        let plan = a.plan(
            StoreShape {
                m: m as u64,
                value_bytes: u32::try_from(k.value_len).unwrap_or(0),
            },
            &b.codec,
        );
        let geo = a.geometry(pp);
        kp_ensure!(
            k,
            PROP,
            FailureKind::PlanMismatch,
            case,
            plan.d as usize == a.probes(),
            "plan.d {} != probes {}",
            plan.d,
            a.probes()
        );
        // D92: `cell_width(codec)` is the pre-build width; after encode the authoritative width is
        // `geometry(pp).cell_width`. They are equal unless the adapter's width is data-dependent.
        let pre = a.cell_width(&b.codec);
        kp_ensure!(
            k,
            PROP,
            FailureKind::PlanMismatch,
            case,
            pre <= geo.cell_width && b.enc.db.parts().iter().all(|p| p.width() == geo.cell_width),
            "cell width: pre-build {pre}, geometry {}, parts {:?}",
            geo.cell_width,
            b.enc
                .db
                .parts()
                .iter()
                .map(CellArray::width)
                .collect::<Vec<_>>()
        );
        if pre == geo.cell_width {
            kp_ensure!(
                k,
                PROP,
                FailureKind::PlanMismatch,
                case,
                plan.cell_width == geo.cell_width,
                "planned cell width {} != {}",
                plan.cell_width,
                geo.cell_width
            );
        }
        let built_parts: Vec<u64> = b.enc.db.parts().iter().map(CellArray::len).collect();
        kp_ensure!(
            k,
            PROP,
            FailureKind::PlanMismatch,
            case,
            built_parts == geo.part_lens,
            "geometry {:?} != built parts {built_parts:?}",
            geo.part_lens
        );
        if plan.basis == PlanBasis::Model {
            kp_ensure!(
                k,
                PROP,
                FailureKind::PlanMismatch,
                case,
                plan.parts == built_parts,
                "m={m}: planned parts {:?} != built {built_parts:?}",
                plan.parts
            );
            kp_ensure!(
                k,
                PROP,
                FailureKind::PlanMismatch,
                case,
                plan.seed_bytes + plan.map_bytes == pp.payload_len() as u64,
                "planned pp_R bytes {} != built {}",
                plan.seed_bytes + plan.map_bytes,
                pp.payload_len()
            );
        } else {
            let (p, q): (u64, u64) = (plan.parts.iter().sum(), built_parts.iter().sum());
            kp_ensure!(
                k,
                PROP,
                FailureKind::PlanMismatch,
                case,
                p.abs_diff(q) * 20 <= q,
                "fitted plan {p} cells vs built {q}: more than 5 percent"
            );
        }
        // Expansion counts payload slots per key; a bucket cell holds `cell_width / w` slots.
        let slots = u64::from(geo.cell_width / b.codec.width().max(1)).max(1);
        let built_exp = (built_parts.iter().sum::<u64>() * slots) as f64 / m as f64;
        kp_ensure!(
            k,
            PROP,
            FailureKind::PlanMismatch,
            case,
            (plan.expansion - built_exp).abs() <= 0.05 * plan.expansion.max(1.0),
            "expansion {} vs built {built_exp}",
            plan.expansion
        );
        kp_ensure!(
            k,
            PROP,
            FailureKind::PlanMismatch,
            case,
            a.codec(pp) == b.codec,
            "codec(pp) differs from the codec used"
        );
        let p = k.space().modulus();
        kp_ensure!(
            k,
            PROP,
            FailureKind::PlanMismatch,
            case,
            b.enc
                .db
                .parts()
                .iter()
                .all(|c| c.as_slice().iter().all(|&e| u32::from(e) < p)),
            "an element is not below 2^kappa"
        );
        let bd = a.bounds(pp);
        kp_ensure!(
            k,
            PROP,
            FailureKind::PlanMismatch,
            case,
            bd.log2_xi.log2() <= 0.0,
            "bounds(pp) is not a probability"
        );
    }
    PASS
}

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

// `access_count_constant` (design 08 section 3, item 9; review #208) is not implemented. It would check that
// `decode` reads the same cells for present and absent keys, so that no early return leaks which key matched. A
// plain `&[u16]` cannot count reads, and nothing observable in `decode`'s result tells whether a cell was
// touched, so the check needs a seam in core and is DEFERRED. Sketch: give `Adapter::decode` a `Cells<'_>` view
// (a newtype over `&[&[u16]]` with `get(j) -> &[u16]`) whose `get` bumps a `Cell<u64>` counter behind a
// `read-count` feature of core (a plain wrapper without the feature); the check then decodes a present and an
// absent key of one store through a counting view and asserts equal per-probe read counts, and a mutant
// `Scf::decode` that returns on the first matching slot fails it. The change touches every adapter's `decode`
// signature, so it belongs to a core change, not to the testkit.

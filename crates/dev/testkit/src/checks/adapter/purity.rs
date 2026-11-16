//! Public-only setup, determinism, totality of locate and the plan against the build.

use super::*;
use crate::data::hex;
use crate::kv::SyntheticKv;
use crate::toys::DECLARED_PHASES;
use crate::{kp_ensure, kp_try};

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

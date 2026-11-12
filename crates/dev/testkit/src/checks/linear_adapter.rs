//! `linear_adapter_conformance!`: the invariants L1, L2 of 05 section 1.8 (the any-lane law L3 needs the
//! fingerprint of the lane placement and is checked in compose's `thm_lane`).
use super::adapter::STAT_SETUPS;
use super::*;
use crate::data::naive_product;
use crate::kv::SyntheticKv;
use crate::stats::{claim_not_refuted, rate_in};
use crate::toys::DECLARED_PHASES;
use crate::{kp_ensure, kp_try};

pub(crate) struct LBuilt<L: LinearAdapter> {
    pub kv: SyntheticKv,
    pub codec: PayloadCodec,
    pub enc: LinearEncoded<L>,
}

pub(crate) fn build<L: LinearAdapter>(
    l: &L,
    k: &Knobs,
    m: usize,
    seed: u64,
    threads: usize,
) -> Result<LBuilt<L>> {
    let kv = SyntheticKv::new(m, k.value_len, &k.suite);
    let codec = PayloadCodec::new(
        l.fingerprint_bits(),
        u32::try_from(k.value_len).map_err(|_| Error::invalid("value length"))?,
        k.space(),
    )?;
    let mut ctx = BuildCtx::new(Seed::from_u64(seed)).with_threads(threads);
    let enc = l.encode(&kv, &codec, &mut ctx)?;
    Ok(LBuilt { kv, codec, enc })
}

/// `y = x . DB` with the naive product, no PIR.
pub(crate) fn run<L: LinearAdapter>(
    l: &L,
    pp: &L::Public,
    db: &CellMatrix,
    key: &[u8],
) -> Option<Vec<u8>> {
    let x = l.locate(pp, key);
    l.decode(pp, key, &naive_product(&x, db))
}

/// L1: `geometry(pp)` equals the matrix; `locate` gives indices below `rho`, a canonical sparse vector and the
/// declared support bound.
pub fn geometry_and_support<L: LinearAdapter>(l: &L, k: &Knobs) -> Check {
    const PROP: &str = "geometry_and_support";
    let m = k.store_m();
    let b = kp_try!(
        k,
        PROP,
        FailureKind::LinearGeometry,
        0,
        build(l, k, m, k.seed_u64(PROP, 0), 1)
    );
    let (pp, db) = (&b.enc.public, &b.enc.db);
    let g = l.geometry(pp);
    kp_ensure!(
        k,
        PROP,
        FailureKind::LinearGeometry,
        0,
        (g.rows, g.lanes, g.cell_width) == (db.rows(), db.lanes(), db.width()),
        "geometry {g:?} != matrix {}x{}x{}",
        db.rows(),
        db.lanes(),
        db.width()
    );
    kp_ensure!(
        k,
        PROP,
        FailureKind::LinearGeometry,
        0,
        l.codec(pp) == b.codec,
        "codec(pp) differs from the codec used"
    );
    for i in 0..500usize {
        for key in [SyntheticKv::key(i % m), SyntheticKv::absent_key(i as u64)] {
            let x = l.locate(pp, &key);
            kp_try!(
                k,
                PROP,
                FailureKind::LinearGeometry,
                0,
                x.validate(g.rows, k.space())
            );
            if let (Some(bound), QueryVector::Sparse(s)) = (k.max_support, &x) {
                kp_ensure!(
                    k,
                    PROP,
                    FailureKind::LinearGeometry,
                    0,
                    s.len() <= bound,
                    "support {} exceeds the declared bound {bound}",
                    s.len()
                );
            }
        }
    }
    PASS
}

/// L2: with `y` the naive product (no PIR) every present key decodes; zero failures when the claimed `delta_R`
/// is at most 2^-30. A larger claim is tested over [`STAT_SETUPS`] small setups with fresh seeds (`m / 16` keys
/// each, D84 (7): the failures of one build's keys are not independent), against the mean of the builds' own
/// `delta_R` (Clopper-Pearson).
pub fn present_decode<L: LinearAdapter>(l: &L, k: &Knobs) -> Check {
    const PROP: &str = "present_decode";
    let m = k.store_m();
    let b = kp_try!(
        k,
        PROP,
        FailureKind::LinearDecode,
        0,
        build(l, k, m, k.seed_u64(PROP, 0), 1)
    );
    let delta = l.bounds(&b.enc.public).log2_delta;
    if delta.log2() > -30.0 {
        return present_decode_statistical(l, k);
    }
    let n = m.min(2000) as u64;
    let fails = present_failures(l, &b, n as usize);
    kp_ensure!(
        k,
        PROP,
        FailureKind::LinearDecode,
        0,
        fails == 0,
        "{fails} of {n} present keys failed (claimed delta 2^{})",
        delta.log2()
    );
    PASS
}

fn present_failures<L: LinearAdapter>(l: &L, b: &LBuilt<L>, n: usize) -> u64 {
    let mut fails = 0u64;
    for i in 0..n {
        if run(l, &b.enc.public, &b.enc.db, &SyntheticKv::key(i)).as_deref()
            != Some(&b.kv.value(i)[..])
        {
            fails += 1;
        }
    }
    fails
}

fn present_decode_statistical<L: LinearAdapter>(l: &L, k: &Knobs) -> Check {
    const PROP: &str = "present_decode";
    let per = (k.store_m() / STAT_SETUPS as usize).max(k.min_store).max(2);
    let (mut fails, mut trials, mut claim) = (0u64, 0u64, 0.0f64);
    for case in 0..STAT_SETUPS {
        let b = kp_try!(
            k,
            PROP,
            FailureKind::LinearDecode,
            case,
            build(l, k, per, k.seed_u64(PROP, case), 1)
        );
        fails += present_failures(l, &b, per);
        trials += per as u64;
        claim += per as f64 * l.bounds(&b.enc.public).log2_delta.log2().exp2();
    }
    claim_not_refuted(
        "linear_present_decode",
        fails,
        trials,
        claim / trials as f64,
    )
    .map_err(|f| k.stamp(FailureKind::LinearDecode, PROP, 0, f))?;
    PASS
}

/// L2: absent keys decode at a rate that does not refute `xi_R` (on the `small_f` instance).
pub fn absent_fp_rate<L: LinearAdapter>(l: &L, small: Option<&L>, k: &Knobs) -> Check {
    const PROP: &str = "absent_fp_rate";
    let inst = match small {
        Some(s) => s,
        None if l.fingerprint_bits() <= 20 => l,
        None => {
            k.note_skip(
                PROP,
                &format!("f = {} > 20 and no small_f instance", l.fingerprint_bits()),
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
    let hits = (0..n)
        .filter(|&i| run(inst, pp, &b.enc.db, &SyntheticKv::absent_key(i)).is_some())
        .count() as u64;
    let xi = inst.bounds(pp).log2_xi.log2().exp2();
    claim_not_refuted("linear_absent_fp_rate", hits, n, xi)
        .map_err(|f| k.stamp(FailureKind::AbsentFp, PROP, 0, f))?;
    if k.exact_xi {
        rate_in("linear_absent_fp_rate_exact", hits, n, xi / 4.0, xi)
            .map_err(|f| k.stamp(FailureKind::AbsentFp, PROP, 1, f))?;
    }
    PASS
}

/// A5, A1: one seed gives a byte-identical matrix and `Public` for `threads` 1 and 4; `Public` survives a wire
/// round trip; phases are declared; `locate` is repeatable.
pub fn deterministic<L: LinearAdapter>(l: &L, k: &Knobs) -> Check {
    const PROP: &str = "deterministic";
    let seed = k.seed_u64(PROP, 0);
    let kv = SyntheticKv::new(100, k.value_len, &k.suite);
    let codec = kp_try!(
        k,
        PROP,
        FailureKind::Nondeterministic,
        0,
        PayloadCodec::new(
            l.fingerprint_bits(),
            u32::try_from(k.value_len).unwrap_or(16),
            k.space()
        )
    );
    let mut ctx1 = BuildCtx::new(Seed::from_u64(seed));
    let mut ctx4 = BuildCtx::new(Seed::from_u64(seed)).with_threads(4);
    let e1 = kp_try!(
        k,
        PROP,
        FailureKind::Nondeterministic,
        0,
        l.encode(&kv, &codec, &mut ctx1)
    );
    let e4 = kp_try!(
        k,
        PROP,
        FailureKind::Nondeterministic,
        0,
        l.encode(&kv, &codec, &mut ctx4)
    );
    kp_ensure!(
        k,
        PROP,
        FailureKind::Nondeterministic,
        0,
        e1.db == e4.db,
        "matrix differs between threads 1 and 4"
    );
    kp_ensure!(
        k,
        PROP,
        FailureKind::Nondeterministic,
        0,
        !bytes_differ(&e1.public, &e4.public),
        "Public differs between threads 1 and 4"
    );
    if let Some(bad) = ctx1
        .phases()
        .iter()
        .find(|r| !DECLARED_PHASES.contains(&r.name))
    {
        return Err(k.fail(
            FailureKind::PhaseLog,
            PROP,
            0,
            format!("undeclared phase {:?}", bad.name),
        ));
    }
    let master = *Seed::from_u64(seed).as_bytes();
    let bytes = e1.public.to_bytes();
    kp_ensure!(
        k,
        PROP,
        FailureKind::PublicLeak,
        0,
        !bytes.windows(32).any(|w| w == master),
        "the build seed occurs in Public"
    );
    let pp2 = kp_try!(
        k,
        PROP,
        FailureKind::PublicNotPublic,
        0,
        L::Public::from_bytes(&bytes)
    );
    for i in 0..100usize {
        let key = SyntheticKv::key(i);
        let (first, second) = (l.locate(&e1.public, &key), l.locate(&e1.public, &key));
        kp_ensure!(
            k,
            PROP,
            FailureKind::Nondeterministic,
            0,
            first == second,
            "locate is not repeatable"
        );
        kp_ensure!(
            k,
            PROP,
            FailureKind::PublicNotPublic,
            0,
            first == l.locate(&pp2, &key),
            "locate differs after a Public round trip"
        );
    }
    PASS
}

/// ADP-A9 and P8: an adapter configured with another rule, rho policy or lane count than `Public` stores returns
/// `None`, never a wrong value. Needs the `mismatch` constructor; without it the property is recorded as
/// skipped ([`Knobs::note_skip`]) and passes.
pub fn config_mismatch<L: LinearAdapter>(l: &L, mismatch: Option<&L>, k: &Knobs) -> Check {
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
        build(l, k, 100, k.seed_u64(PROP, 0), 1)
    );
    let pp = &b.enc.public;
    for i in 0..100usize {
        let key = SyntheticKv::key(i);
        let x = l.locate(pp, &key);
        let y = naive_product(&x, &b.enc.db);
        match no_panic(|| other.decode(pp, &key, &y)) {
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

/// A8: `plan(shape, codec)` agrees with the built matrix (exactly under `Model`, within 5 percent when fitted).
pub fn plan_matches_build<L: LinearAdapter>(l: &L, k: &Knobs) -> Check {
    const PROP: &str = "plan_matches_build";
    for (case, m) in [50usize, k.store_m()].into_iter().enumerate() {
        let case = u32::try_from(case).unwrap_or(0);
        let b = kp_try!(
            k,
            PROP,
            FailureKind::PlanMismatch,
            case,
            build(l, k, m, k.seed_u64(PROP, case), 1)
        );
        let g = l.geometry(&b.enc.public);
        let plan = l.plan(
            StoreShape {
                m: m as u64,
                value_bytes: u32::try_from(k.value_len).unwrap_or(0),
            },
            &b.codec,
        );
        // D92: the pre-build width may be below the built one only for data-dependent widths.
        kp_ensure!(
            k,
            PROP,
            FailureKind::PlanMismatch,
            case,
            l.cell_width(&b.codec) <= g.cell_width
                && (l.cell_width(&b.codec) < g.cell_width || plan.cell_width == g.cell_width),
            "cell width: pre-build {}, planned {}, built {}",
            l.cell_width(&b.codec),
            plan.cell_width,
            g.cell_width
        );
        let (pc, bc) = (
            u64::from(plan.rows) * u64::from(plan.lanes),
            u64::from(g.rows) * u64::from(g.lanes),
        );
        if plan.basis == PlanBasis::Model && k.plan_tolerance > 0.0 {
            kp_ensure!(
                k,
                PROP,
                FailureKind::PlanMismatch,
                case,
                pc.abs_diff(bc) as f64 <= k.plan_tolerance * bc as f64,
                "m={m}: modelled plan {pc} cells vs built {bc} (tolerance {})",
                k.plan_tolerance
            );
        } else if plan.basis == PlanBasis::Model {
            kp_ensure!(
                k,
                PROP,
                FailureKind::PlanMismatch,
                case,
                (plan.rows, plan.lanes) == (g.rows, g.lanes),
                "m={m}: planned {}x{} != built {}x{}",
                plan.rows,
                plan.lanes,
                g.rows,
                g.lanes
            );
        } else {
            kp_ensure!(
                k,
                PROP,
                FailureKind::PlanMismatch,
                case,
                pc.abs_diff(bc) * 20 <= bc,
                "fitted plan {pc} cells vs built {bc}: more than 5 percent"
            );
        }
    }
    PASS
}

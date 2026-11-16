//! Present decoding and the absent false-positive rate.

use super::*;
use crate::kv::SyntheticKv;
use crate::stats::{claim_not_refuted, rate_in};
use crate::{kp_ensure, kp_try};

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

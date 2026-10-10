//! `compiler_conformance!`: laws of the compilers `Interleave`, `Stack`, `OneLane`, `WholeRows` and
//! `LanePlacement`, written against core traits so that the testkit needs no compose types. The compose crate
//! supplies the compiled and the inner adapter; negative controls that are compiler mutants live there too
//! (D84 (2)).
use super::adapter::{build, cells_of, lookup};
use super::linear_adapter::{build as lbuild, run};
use super::*;
use crate::data::dense;
use crate::kv::SyntheticKv;
use crate::{kp_ensure, kp_try};

/// `Interleave`, `Stack`: the compiled adapter decodes like the inner adapter on every present and absent key,
/// and returns the stored value for present keys. Both are built with the same seed.
pub fn decodes_like_inner<C: Adapter, I: Adapter>(compiled: &C, inner: &I, k: &Knobs) -> Check {
    const PROP: &str = "decodes_like_inner";
    let m = k.store_m();
    let seed = k.seed_u64(PROP, 0);
    let bc = kp_try!(
        k,
        PROP,
        FailureKind::CompilerDecode,
        0,
        build(compiled, k, m, seed, 1)
    );
    let bi = kp_try!(
        k,
        PROP,
        FailureKind::CompilerDecode,
        0,
        build(inner, k, m, seed, 1)
    );
    for i in 0..m.max(300) {
        for (key, present) in [
            (SyntheticKv::key(i % m), true),
            (SyntheticKv::absent_key(i as u64), false),
        ] {
            let c = lookup(compiled, &bc.enc.public, &bc.enc.db, &key);
            let n = lookup(inner, &bi.enc.public, &bi.enc.db, &key);
            kp_ensure!(
                k,
                PROP,
                FailureKind::CompilerDecode,
                0,
                c == n,
                "key {} decodes differently through the compiler",
                crate::data::hex(&key)
            );
            if present {
                kp_ensure!(
                    k,
                    PROP,
                    FailureKind::CompilerDecode,
                    0,
                    c.as_deref() == Some(&bc.kv.value(i % m)[..]),
                    "a present key does not decode"
                );
            }
        }
    }
    PASS
}

/// `OneLane`: `x = sum_j coef_j u_{flat(i_j)}` with coinciding rows adding, recomputed independently from the
/// inner adapter's probes, coefficients and geometry. `inner_pp` projects the inner `Public` out of the
/// compiled one.
pub fn onelane_matches_inner<L: LinearAdapter, A: SumDecode>(
    onelane: &L,
    inner: &A,
    inner_pp: &dyn Fn(&L::Public) -> &A::Public,
    k: &Knobs,
) -> Check {
    const PROP: &str = "onelane_matches_inner";
    let m = k.store_m();
    let seed = k.seed_u64(PROP, 0);
    let bl = kp_try!(
        k,
        PROP,
        FailureKind::CompilerCoef,
        0,
        lbuild(onelane, k, m, seed, 1)
    );
    let bi = kp_try!(
        k,
        PROP,
        FailureKind::CompilerCoef,
        0,
        build(inner, k, m, seed, 1)
    );
    let (pp, ipp) = (&bl.enc.public, &bi.enc.public);
    kp_ensure!(
        k,
        PROP,
        FailureKind::CompilerCoef,
        0,
        inner_pp(pp).to_bytes() == ipp.to_bytes(),
        "the compiled Public does not embed the inner Public"
    );
    let geo = inner.geometry(ipp);
    let rows = bl.enc.db.rows();
    let modulus = u64::from(k.space().modulus());
    let (mut probes, mut coef) = (Vec::new(), vec![0u16; inner.probes()]);
    for i in 0..m.max(300) {
        for key in [SyntheticKv::key(i % m), SyntheticKv::absent_key(i as u64)] {
            inner.locate(ipp, &key, &mut probes);
            inner.coefficients(ipp, &key, &mut coef);
            let mut want = vec![0u64; rows as usize];
            for (p, &c) in probes.iter().zip(&coef) {
                let row = geo.flat_index(p).and_then(|f| usize::try_from(f).ok());
                if let Some(r) = row.filter(|&r| r < want.len()) {
                    want[r] = (want[r] + u64::from(c)) % modulus;
                }
            }
            let got = dense(&onelane.locate(pp, &key), rows);
            let want: Vec<u16> = want
                .into_iter()
                .map(|v| u16::try_from(v).unwrap_or(0))
                .collect();
            kp_ensure!(
                k,
                PROP,
                FailureKind::CompilerCoef,
                0,
                got == want,
                "x differs from sum_j coef_j u_(i_j) for key {}",
                crate::data::hex(&key)
            );
        }
    }
    PASS
}

/// Every linear compiler: with the naive `y = x . DB`, every present key decodes to its value.
pub fn linear_decodes<L: LinearAdapter>(l: &L, k: &Knobs) -> Check {
    const PROP: &str = "linear_decodes";
    let m = k.store_m();
    let b = kp_try!(
        k,
        PROP,
        FailureKind::CompilerDecode,
        0,
        lbuild(l, k, m, k.seed_u64(PROP, 0), 1)
    );
    let fails = (0..m)
        .filter(|&i| {
            run(l, &b.enc.public, &b.enc.db, &SyntheticKv::key(i)).as_deref()
                != Some(&b.kv.value(i)[..])
        })
        .count();
    let delta = l.bounds(&b.enc.public).log2_delta.log2().exp2();
    // A compiler with a proven error (any-lane) may lose a few keys; the rest must decode.
    kp_ensure!(
        k,
        PROP,
        FailureKind::CompilerDecode,
        0,
        (fails as f64) <= 6.0 * delta * m as f64 + 1e-9,
        "{fails} of {m} present keys fail (claimed delta {delta:e})"
    );
    PASS
}

/// `WholeRows`: for every key the inner window fits one row, i.e. `x` is a unit vector and the lanes the inner
/// probes need are all inside the row of `lanes` cells.
pub fn wholerows_window<L: LinearAdapter, A: Adapter>(
    wholerows: &L,
    inner: &A,
    stride: &dyn Fn(&L::Public) -> u64,
    k: &Knobs,
) -> Check {
    const PROP: &str = "wholerows_window";
    let m = k.store_m();
    let seed = k.seed_u64(PROP, 0);
    let bl = kp_try!(
        k,
        PROP,
        FailureKind::RowWindow,
        0,
        lbuild(wholerows, k, m, seed, 1)
    );
    let bi = kp_try!(
        k,
        PROP,
        FailureKind::RowWindow,
        0,
        build(inner, k, m, seed, 1)
    );
    let (pp, ipp) = (&bl.enc.public, &bi.enc.public);
    let g = wholerows.geometry(pp);
    let stride = stride(pp);
    let mut probes = Vec::new();
    for i in 0..m.max(300) {
        for key in [SyntheticKv::key(i % m), SyntheticKv::absent_key(i as u64)] {
            inner.locate(ipp, &key, &mut probes);
            let QueryVector::Unit(r) = wholerows.locate(pp, &key) else {
                return Err(k.fail(FailureKind::RowWindow, PROP, 0, "x is not a unit vector"));
            };
            for p in &probes {
                let lane = p.pos.checked_sub(u64::from(r) * stride);
                kp_ensure!(
                    k,
                    PROP,
                    FailureKind::RowWindow,
                    0,
                    lane.is_some_and(|q| q < u64::from(g.lanes)),
                    "probe {} is outside row {r} of {} lanes",
                    p.pos,
                    g.lanes
                );
            }
        }
    }
    let _ = cells_of;
    PASS
}

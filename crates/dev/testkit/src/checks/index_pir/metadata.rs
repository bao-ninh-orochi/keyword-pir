//! Metadata totality, plan agreement and client init.

use super::*;
use crate::{kp_ensure, kp_try};

/// PIR-I6, PIR-I9: `info`, `plan`, `plan_for`, `sizes`, `log2_correctness` and `client_init` return a `Result`
/// and never panic, on odd shapes and on malformed `Public` values.
pub fn metadata_total<P: IndexPir>(p: &P, k: &Knobs) -> Check {
    const PROP: &str = "metadata_total";
    let space = p.plain_space();
    if no_panic(|| p.info()).is_none() {
        return Err(k.fail(FailureKind::MetadataPanic, PROP, 0, "info() panicked"));
    }
    for (case, (cells, width)) in [
        (0u64, W),
        (1, 0),
        (u64::MAX, W),
        (1 << 40, u32::MAX),
        (7, W),
    ]
    .into_iter()
    .enumerate()
    {
        let case = u32::try_from(case).unwrap_or(0);
        let shape = DbShape {
            cells,
            width,
            space,
        };
        if no_panic(|| p.plan(&shape).map(|_| ())).is_none() {
            return Err(k.fail(
                FailureKind::MetadataPanic,
                PROP,
                case,
                format!("plan({cells} cells, width {width}) panicked"),
            ));
        }
    }
    let mut rng = k.rng(PROP, 0);
    let src = kp_try!(
        k,
        PROP,
        FailureKind::MetadataPanic,
        0,
        random_cells(space, W, 7, &mut rng)
    );
    let inst = kp_try!(
        k,
        PROP,
        FailureKind::MetadataPanic,
        0,
        setup_inst(p, src, k.seed_u64(PROP, 0), 1, &mut rng)
    );
    for (case, pp) in mutants(&inst.pp, 64, &mut rng).into_iter().enumerate() {
        let ok = no_panic(|| {
            let _ = p.plan_for(&pp);
            let _ = p.sizes(&pp);
            let _ = p.log2_correctness(&pp);
            let _ = p.client_init(&pp);
        });
        kp_ensure!(
            k,
            PROP,
            FailureKind::MetadataPanic,
            u32::try_from(case + 10).unwrap_or(0),
            ok.is_some(),
            "a metadata call panicked on a malformed Public (mutant {case})"
        );
    }
    PASS
}

/// PIR-I4 and PIR-I9: `plan(shape_of(db)) == plan_for(pp)` and the arrangement covers `N`.
pub fn plan_matches_pp<P: IndexPir>(p: &P, k: &Knobs) -> Check {
    const PROP: &str = "plan_matches_pp";
    let space = p.plain_space();
    for (case, n) in k.pir_sizes().into_iter().enumerate() {
        let case = u32::try_from(case).unwrap_or(0);
        if !k.case_on(case) {
            continue;
        }
        let mut rng = k.rng(PROP, case);
        let src = kp_try!(
            k,
            PROP,
            FailureKind::PlanMismatch,
            case,
            random_cells(space, W, n, &mut rng)
        );
        let inst = kp_try!(
            k,
            PROP,
            FailureKind::PlanMismatch,
            case,
            setup_inst(p, src, k.seed_u64(PROP, case), 1, &mut rng)
        );
        let want = kp_try!(
            k,
            PROP,
            FailureKind::PlanMismatch,
            case,
            p.plan(&DbShape {
                cells: n,
                width: W,
                space
            })
        );
        let got = kp_try!(
            k,
            PROP,
            FailureKind::PlanMismatch,
            case,
            p.plan_for(&inst.pp)
        );
        kp_ensure!(
            k,
            PROP,
            FailureKind::PlanMismatch,
            case,
            want == got,
            "plan(N={n}) != plan_for(pp): {want:?} vs {got:?}"
        );
        kp_ensure!(
            k,
            PROP,
            FailureKind::PlanMismatch,
            case,
            got.arrangement.cells() >= n,
            "arrangement of {} cells does not cover N={n}",
            got.arrangement.cells()
        );
    }
    PASS
}

/// A client-keyed PIR (`Caps::CLIENT_KEYS`, D144) reports a one-time upload, and only such a PIR does:
/// `plan_for(pp).sizes.upload > 0` iff the flag is declared (the planned `plan(shape)` equals `plan_for(pp)`, law
/// `plan_matches_pp`).
pub fn upload_matches_caps<P: IndexPir>(p: &P, k: &Knobs) -> Check {
    const PROP: &str = "upload_matches_caps";
    let space = p.plain_space();
    let mut rng = k.rng(PROP, 0);
    let src = kp_try!(
        k,
        PROP,
        FailureKind::PlanMismatch,
        0,
        random_cells(space, W, 7, &mut rng)
    );
    let inst = kp_try!(
        k,
        PROP,
        FailureKind::PlanMismatch,
        0,
        setup_inst(p, src, k.seed_u64(PROP, 0), 1, &mut rng)
    );
    let upload = kp_try!(k, PROP, FailureKind::PlanMismatch, 0, p.plan_for(&inst.pp))
        .sizes
        .upload;
    let keyed = p.info().caps.contains(Caps::CLIENT_KEYS);
    kp_ensure!(
        k,
        PROP,
        FailureKind::PlanMismatch,
        0,
        (upload > 0) == keyed,
        "sizes.upload is {upload} but CLIENT_KEYS is {}declared: a PIR has an upload iff it declares CLIENT_KEYS",
        if keyed { "" } else { "not " }
    );
    PASS
}

/// PIR-I8: a client rebuilt from the serialised `Public` recovers (when `client_init` is supported).
pub fn client_init_ok<P: IndexPir>(p: &P, k: &Knobs) -> Check {
    const PROP: &str = "client_init_ok";
    let space = p.plain_space();
    let mut rng = k.rng(PROP, 0);
    let src = kp_try!(
        k,
        PROP,
        FailureKind::ClientInit,
        0,
        random_cells(space, W, 9, &mut rng)
    );
    let inst = kp_try!(
        k,
        PROP,
        FailureKind::ClientInit,
        0,
        setup_inst(p, src, k.seed_u64(PROP, 0), 1, &mut rng)
    );
    let pp2 = kp_try!(
        k,
        PROP,
        FailureKind::ClientInit,
        0,
        P::Public::from_bytes(&inst.pp.to_bytes())
    );
    let mut cp2 = match p.client_init(&pp2) {
        Ok(c) => c,
        Err(e) if e.kind() == ErrorKind::Unsupported => {
            k.note_skip(PROP, "client_init is unsupported by this PIR");
            return PASS;
        }
        Err(e) => {
            return Err(k.fail(
                FailureKind::ClientInit,
                PROP,
                0,
                format!("client_init: {e}"),
            ));
        }
    };
    for i in [0u64, 4, 8] {
        let (q, st) = kp_try!(
            k,
            PROP,
            FailureKind::ClientInit,
            0,
            p.query(&pp2, &mut cp2, i, &mut rng)
        );
        let a = kp_try!(
            k,
            PROP,
            FailureKind::ClientInit,
            0,
            p.answer(&inst.pp, &inst.db, &q)
        );
        let got = kp_try!(
            k,
            PROP,
            FailureKind::ClientInit,
            0,
            p.recover(&pp2, &mut cp2, st, &a)
        );
        kp_ensure!(
            k,
            PROP,
            FailureKind::ClientInit,
            0,
            Some(got.as_slice()) == inst.src.cell(i),
            "a client built by client_init recovered a wrong cell at {i}"
        );
    }
    PASS
}

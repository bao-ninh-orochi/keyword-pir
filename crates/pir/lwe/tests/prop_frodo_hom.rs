//! Proposition 2 (`prop:frodo-hom`): FrodoPIR is additive, and the merge of `d` independent instances
//! fails only when the SUMMED noise leaves the `w` columns' margin.
//!
//! Checks: the `Agg`/`Recover*` formula (the aggregate is the wrapping sum of the partials and the
//! recovered cell is the sum of the cells), independent `A_j` per instance, a fresh secret per keyword
//! query, the alignment condition, `delta_hom` on the stacked rows (FrodoPIR's centered cells, D116,
//! and LanePIR's canonical cells, whose 2^-32 is note N2, D69), and the empirical failure rate against
//! `log2_correctness_sum` at toy kappa.
//!
//! Statistics: at toy sizes no kappa has both a non-vacuous Bernstein bound (D117) and a measurable rate
//! (rho = 256, w = 8, centered cells: kappa = 12 has bound -181, kappa = 13 bound -11.4 and no failure
//! in 1000 trials, kappa = 14 a vacuous bound and a large rate, measured here at about 23 percent for
//! d = 4, 64 rows each; canonical cells had -51 at kappa = 12, a vacuous bound at 13 with true rate
//! about 3e-5, and about 70 percent at 14). So the bound is asserted where it is non-vacuous (never refuted by
//! the data, Clopper-Pearson at alpha = 1e-6) and kappa = 14 is the negative control: a rate that is
//! neither 0 nor 1 proves the trial can fail.

use keyword_pir_core::{
    AdditivePir, Alignment, BuildCtx, CellArray, ErrorKind, IndexPir, Log2Prob, PlainSpace, Seed,
    Wire,
};
use keyword_pir_lwe::{Centering, FrodoPir, LwePublic, ShapePolicy, SimplePir};
use keyword_pir_testkit::stats::{claim_not_refuted, rate_in};
use rand_chacha::ChaCha20Rng;
use rand_core::{Rng, SeedableRng};

fn space(kappa: u32) -> PlainSpace {
    PlainSpace::pow2(kappa).unwrap()
}

fn rng(tag: u64) -> ChaCha20Rng {
    let mut seed = [0u8; 32];
    seed[..8].copy_from_slice(&tag.to_le_bytes());
    ChaCha20Rng::from_seed(seed)
}

fn random_cells(kappa: u32, n: u64, w: u32, r: &mut ChaCha20Rng) -> CellArray {
    let mask = (1u32 << kappa) - 1;
    let data = (0..n * u64::from(w))
        .map(|_| u16::try_from(r.next_u32() & mask).unwrap())
        .collect();
    CellArray::new(space(kappa), w, data).unwrap()
}

/// One merge trial: `d` instances of `rows` cells and width `w`, one query each, summed answer.
/// Returns `(recovered == sum of the queried cells mod p, summed partial == wrapping sum)`.
fn trial(kappa: u32, d: usize, rows: u64, w: u32, tag: u64) -> (bool, bool) {
    let pir = FrodoPir::new(space(kappa)).unwrap().with_lwe_dim(64);
    let mut r = rng(tag);
    let parent = BuildCtx::new(Seed::from_u64(tag));
    let (mut pps, mut clients, mut servers, mut dbs) = (vec![], vec![], vec![], vec![]);
    for j in 0..d {
        let db = random_cells(kappa, rows, w, &mut r);
        let mut ctx = parent.child_indexed("part", u32::try_from(j).unwrap());
        let s = pir.setup(db.clone(), &mut ctx, &mut r).unwrap();
        pps.push(s.public);
        clients.push(s.client);
        servers.push(s.server);
        dbs.push(db);
    }
    let pp_refs: Vec<&LwePublic> = pps.iter().collect();
    let (mut partials, mut states) = (vec![], vec![]);
    let mut want = vec![0u32; w as usize];
    for j in 0..d {
        let i = r.next_u64() % rows;
        for (acc, &c) in want.iter_mut().zip(dbs[j].cell(i).unwrap()) {
            *acc += u32::from(c);
        }
        let (q, st) = pir.query(&pps[j], &mut clients[j], i, &mut r).unwrap();
        partials.push(pir.answer_partial(&pps[j], &servers[j], &q).unwrap());
        states.push(st);
    }
    // The aggregate is the elementwise wrapping sum of the partials.
    let mut manual = vec![0u32; partials[0].as_slice().len()];
    for p in &partials {
        for (m, &x) in manual.iter_mut().zip(p.as_slice()) {
            *m = m.wrapping_add(x);
        }
    }
    let sum = pir.aggregate(&pp_refs, partials).unwrap();
    let formula = sum.as_slice() == manual.as_slice();
    let mut refs: Vec<&mut _> = clients.iter_mut().collect();
    let got = pir
        .recover_sum(&pp_refs, &mut refs, states, &sum, 0)
        .unwrap();
    let modulus = 1u32 << kappa;
    let want: Vec<u16> = want
        .iter()
        .map(|v| u16::try_from(v % modulus).unwrap())
        .collect();
    (got == want, formula)
}

#[test]
fn agg_and_recover_star_formula() {
    for t in 0..20 {
        let (ok, formula) = trial(8, 3, 40, 5, 1000 + t);
        assert!(formula, "Agg is the wrapping sum of the partials");
        assert!(ok, "Recover* returns the sum of the cells (trial {t})");
    }
}

#[test]
fn instances_are_independent_and_secrets_fresh() {
    let pir = FrodoPir::new(space(8)).unwrap().with_lwe_dim(64);
    let parent = BuildCtx::new(Seed::from_u64(5));
    let mut r = rng(5);
    let db = random_cells(8, 30, 4, &mut r);
    // Same database, children of one parent: pairwise distinct matrix seeds, hence distinct hints.
    let mut sets = vec![];
    for j in 0..4u32 {
        let mut ctx = parent.child_indexed("part", j);
        sets.push(pir.setup(db.clone(), &mut ctx, &mut r).unwrap());
    }
    for a in 0..4 {
        for b in a + 1..4 {
            assert_ne!(sets[a].public.matrix_seed(), sets[b].public.matrix_seed());
            assert_ne!(
                sets[a].public.hint(),
                sets[b].public.hint(),
                "A_{a} != A_{b}"
            );
        }
    }
    // A fresh secret and error per keyword query: the same index queried twice gives different queries.
    let s = &mut sets[0];
    let (q1, _) = pir.query(&s.public, &mut s.client, 7, &mut r).unwrap();
    let (q2, _) = pir.query(&s.public, &mut s.client, 7, &mut r).unwrap();
    assert_ne!(q1, q2);
    // A replayed rng replays the query (the randomness comes only from the rng, S2).
    let (a, _) = pir.query(&s.public, &mut s.client, 7, &mut rng(9)).unwrap();
    let (b, _) = pir.query(&s.public, &mut s.client, 7, &mut rng(9)).unwrap();
    assert_eq!(a, b);
}

#[test]
fn delta_hom_is_on_the_stacked_rows_and_centering_resolves_note_n2() {
    // delta_hom depends on the sum of the rho_j only (D69).
    let pir = FrodoPir::new(space(8)).unwrap().with_lwe_dim(64);
    let mut r = rng(11);
    let ctx = |x: u64| BuildCtx::new(Seed::from_u64(x));
    let parts = [10u64, 20, 30];
    let sets: Vec<_> = parts
        .iter()
        .enumerate()
        .map(|(j, &n)| {
            pir.setup(random_cells(8, n, 4, &mut r), &mut ctx(j as u64), &mut r)
                .unwrap()
        })
        .collect();
    let pps: Vec<&LwePublic> = sets.iter().map(|s| &s.public).collect();
    let one = pir
        .setup(random_cells(8, 60, 4, &mut r), &mut ctx(9), &mut r)
        .unwrap();
    assert_eq!(
        pir.log2_correctness_sum(&pps).unwrap(),
        pir.log2_correctness_sum(&[&one.public]).unwrap()
    );
    // On the tall shape at kappa = 9 (N = 1.13e6, w = 918) the default's centered cells (D116) put the
    // paper (Bernstein, D117) form at about 2^-244.4 and the labelled sub-Gaussian form at about 2^-246.2.
    let tall = FrodoPir::new(space(9)).unwrap();
    let shape = keyword_pir_core::DbShape {
        cells: 1_130_000,
        width: 918,
        space: space(9),
    };
    let plan = tall.plan(&shape).unwrap();
    assert_eq!(plan.bounds.paper.label, "bernstein");
    assert!((plan.bounds.paper.delta.log2() + 244.35).abs() < 0.05);
    assert!(plan.bounds.paper.delta.log2() <= -40.0);
    let alt = plan.bounds.alt.unwrap();
    assert_eq!(alt.label, "subgaussian");
    assert!((alt.delta.log2() + 246.2).abs() < 0.05);
    // Note N2: canonical cells give about 2^-53.2 there under Bernstein (LanePIR's Hoeffding form read
    // 2^-32, short of 2^-40), and about 2^-53.4 sub-Gaussian.
    let plan = tall
        .with_centering(Centering::Canonical)
        .plan(&shape)
        .unwrap();
    assert!((plan.bounds.paper.delta.log2() + 53.19).abs() < 0.05);
    assert!(plan.bounds.paper.delta.log2() <= -40.0);
    assert!((plan.bounds.alt.unwrap().delta.log2() + 53.4).abs() < 0.05);
    // Sigma_hom at kappa = 8, w = 1032 reaches -3985.7 centered and -1002.4 canonical (Bernstein).
    let f8 = FrodoPir::new(space(8)).unwrap();
    let wide = [keyword_pir_core::DbShape {
        cells: 1_130_000,
        width: 1032,
        space: space(8),
    }];
    let hom = f8.plan_sum(&wide).unwrap();
    assert!((hom.log2() + 3985.7).abs() < 0.05);
    let hom = f8
        .with_centering(Centering::Canonical)
        .plan_sum(&wide)
        .unwrap();
    assert!((hom.log2() + 1002.4).abs() < 0.05);
}

#[test]
fn alignment_condition() {
    // Frodo on one tall column: one record per answer, any slot.
    let f = FrodoPir::new(space(8)).unwrap().with_lwe_dim(64);
    let mut r = rng(21);
    let s = f
        .setup(
            random_cells(8, 8, 2, &mut r),
            &mut BuildCtx::new(Seed::from_u64(1)),
            &mut r,
        )
        .unwrap();
    assert_eq!(f.alignment(&s.public).unwrap(), Alignment::Any);
    // A packed row (SimplePIR-like, lanes > 1) needs the d probes in one slot.
    let p = SimplePir::new(space(8))
        .unwrap()
        .with_lwe_dim(64)
        .with_shape(ShapePolicy::Lanes(3));
    let mut sets: Vec<_> = (0..2u64)
        .map(|j| {
            p.setup(
                random_cells(8, 12, 2, &mut r),
                &mut BuildCtx::new(Seed::from_u64(j)),
                &mut r,
            )
            .unwrap()
        })
        .collect();
    assert_eq!(p.alignment(&sets[0].public).unwrap(), Alignment::SameSlot);
    let (q0, st0) = {
        let s = &mut sets[0];
        p.query(&s.public, &mut s.client, 0, &mut r).unwrap()
    };
    let (q1, st1) = {
        let s = &mut sets[1];
        p.query(&s.public, &mut s.client, 1, &mut r).unwrap()
    };
    let a0 = p
        .answer_partial(&sets[0].public, &sets[0].server, &q0)
        .unwrap();
    let a1 = p
        .answer_partial(&sets[1].public, &sets[1].server, &q1)
        .unwrap();
    let pps = [&sets[0].public, &sets[1].public];
    let sum = p.aggregate(&pps, vec![a0, a1]).unwrap();
    let [s0, s1] = &mut sets[..] else {
        unreachable!()
    };
    let err = p
        .recover_sum(
            &pps_ref(&s0.public, &s1.public),
            &mut [&mut s0.client, &mut s1.client],
            vec![st0, st1],
            &sum,
            0,
        )
        .expect_err("probes in different slots are refused");
    assert_eq!(err.kind(), ErrorKind::Misaligned);
}

fn pps_ref<'a>(a: &'a LwePublic, b: &'a LwePublic) -> [&'a LwePublic; 2] {
    [a, b]
}

/// Failures out of `n` trials at `kappa`: d = 4 parts of 64 rows (stacked N = 256), w = 8.
fn failures(kappa: u32, n: u64, base: u64) -> u64 {
    (0..n)
        .filter(|&t| !trial(kappa, 4, 64, 8, base + t).0)
        .count() as u64
}

fn bound(kappa: u32) -> Log2Prob {
    let pir = FrodoPir::new(space(kappa)).unwrap().with_lwe_dim(64);
    let mut r = rng(1);
    let mut pps = vec![];
    for j in 0..4u64 {
        let s = pir
            .setup(
                random_cells(kappa, 64, 8, &mut r),
                &mut BuildCtx::new(Seed::from_u64(j)),
                &mut r,
            )
            .unwrap();
        pps.push(s.public);
    }
    let refs: Vec<&LwePublic> = pps.iter().collect();
    pir.log2_correctness_sum(&refs).unwrap()
}

#[test]
fn empirical_failure_rate_never_refutes_the_bound() {
    for (kappa, n) in [(8, 300u64), (10, 300), (12, 300), (13, 1000), (14, 600)] {
        let b = bound(kappa);
        let k = failures(kappa, n, 100_000 * u64::from(kappa));
        claim_not_refuted(
            &format!("kappa={kappa} bound {:.1}", b.log2()),
            k,
            n,
            b.log2().exp2(),
        )
        .unwrap_or_else(|f| panic!("{f}"));
        if kappa <= 12 {
            assert!(b.log2() <= -30.0, "kappa={kappa}: bound {:.1}", b.log2());
            assert_eq!(k, 0, "no failures where the bound is at most 2^-30");
        }
    }
}

#[test]
fn kappa_14_is_the_negative_control() {
    let n = 600;
    let k = failures(14, n, 7_000_000);
    rate_in("kappa=14 cliff", k, n, 0.05, 0.95).unwrap_or_else(|f| panic!("{f} ({k}/{n})"));
    // And the bound there is vacuous, as it must be.
    assert!(bound(14).log2() > -1.0);
}

#[test]
fn wire_of_the_merged_instances_roundtrips() {
    let pir = FrodoPir::new(space(8)).unwrap().with_lwe_dim(64);
    let mut r = rng(33);
    let s = pir
        .setup(
            random_cells(8, 9, 3, &mut r),
            &mut BuildCtx::new(Seed::from_u64(3)),
            &mut r,
        )
        .unwrap();
    assert_eq!(
        LwePublic::from_bytes(&s.public.to_bytes()).unwrap(),
        s.public
    );
}

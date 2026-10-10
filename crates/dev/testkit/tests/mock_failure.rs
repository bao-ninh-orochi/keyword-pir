//! The failure models of `MockPir` fail at the rate they report (Clopper-Pearson, fixed seeds).
use keyword_pir_core::rand_core::SeedableRng;
use keyword_pir_core::*;
use keyword_pir_testkit::data::random_cells;
use keyword_pir_testkit::stats::{claim_not_refuted, rate_in};
use keyword_pir_testkit::*;
use rand_chacha::ChaCha20Rng;

const TRIALS: u64 = 4000;

fn instance(p: &MockPir, n: u64, seed: u64) -> (PirSetup<MockPir>, CellArray) {
    let mut rng = ChaCha20Rng::seed_from_u64(seed);
    let src = random_cells(p.plain_space(), 2, n, &mut rng).unwrap();
    let s = p
        .setup(
            src.clone(),
            &mut BuildCtx::new(Seed::from_u64(seed)),
            &mut rng,
        )
        .unwrap();
    (s, src)
}

fn cell_failures(p: &MockPir, n: u64) -> u64 {
    let mut bad = 0;
    for seed in 0..TRIALS {
        let (mut s, src) = instance(p, n, seed);
        let mut rng = ChaCha20Rng::seed_from_u64(seed + 7);
        let (q, st) = p.query(&s.public, &mut s.client, 1, &mut rng).unwrap();
        let a = p.answer(&s.public, &s.server, &q).unwrap();
        if p.recover(&s.public, &mut s.client, st, &a).unwrap() != src.cell(1).unwrap() {
            bad += 1;
        }
    }
    bad
}

#[test]
fn constant_model_fails_per_cell_at_delta() {
    let p = MockPir::new(8).with_failure(FailureModel::Constant(0.05));
    let (s, _) = instance(&p, 4, 0);
    assert!((p.log2_correctness(&s.public).unwrap().log2() - 0.05f64.log2()).abs() < 1e-12);
    let bad = cell_failures(&p, 4);
    rate_in("mock_constant_cell", bad, TRIALS, 0.05, 0.05).unwrap();
}

#[test]
fn per_row_model_scales_with_rows() {
    let p = MockPir::new(8).with_failure(FailureModel::PerRow(0.004));
    let (s, _) = instance(&p, 10, 0);
    assert!((p.log2_correctness(&s.public).unwrap().log2() - 0.04f64.log2()).abs() < 1e-12);
    rate_in(
        "mock_per_row_cell",
        cell_failures(&p, 10),
        TRIALS,
        0.04,
        0.04,
    )
    .unwrap();
}

#[test]
fn vector_and_sum_bounds_hold() {
    // 3 lanes: a vector answer has 3 groups, each failing with probability 0.02.
    let p = MockPir::new(8)
        .with_lanes(3)
        .with_failure(FailureModel::Constant(0.02));
    let mut bad = 0;
    for seed in 0..TRIALS {
        let mut rng = ChaCha20Rng::seed_from_u64(seed);
        let src = random_cells(p.plain_space(), 2, 9, &mut rng).unwrap();
        let m = src.clone().into_matrix(3).unwrap();
        let mut s = p
            .setup_matrix(
                m.clone(),
                &mut BuildCtx::new(Seed::from_u64(seed)),
                &mut rng,
            )
            .unwrap();
        let x = QueryVector::Unit(1);
        let (q, st) = p
            .query_vector(&s.public, &mut s.client, &x, &mut rng)
            .unwrap();
        let a = p.answer(&s.public, &s.server, &q).unwrap();
        if p.recover_vector(&s.public, &mut s.client, st, &a).unwrap() != m.row(1).unwrap() {
            bad += 1;
        }
    }
    let (s, _) = instance(&p, 9, 0);
    let bound = p.log2_correctness_vector(&s.public).unwrap().log2().exp2();
    assert!((bound - 0.06).abs() < 1e-12);
    claim_not_refuted("mock_vector_bound", bad, TRIALS, bound).unwrap();
    rate_in("mock_vector_rate", bad, TRIALS, bound / 2.0, bound).unwrap();

    // Sum of three instances on 6, 7 and 8 rows with PerRow(0.002): (6 + 7 + 8) * 0.002 = 0.042.
    let p = MockPir::new(8).with_failure(FailureModel::PerRow(0.002));
    let mut bad = 0;
    for seed in 0..TRIALS {
        let mut rng = ChaCha20Rng::seed_from_u64(seed ^ 0xABCD);
        let (mut publics, mut clients, mut servers, mut srcs) = (vec![], vec![], vec![], vec![]);
        for (j, &n) in [6u64, 7, 8].iter().enumerate() {
            let (s, src) = instance(&p, n, seed * 3 + j as u64);
            publics.push(s.public);
            clients.push(s.client);
            servers.push(s.server);
            srcs.push(src);
        }
        let (mut partials, mut states) = (Vec::new(), Vec::new());
        for j in 0..3 {
            let (q, st) = p.query(&publics[j], &mut clients[j], 2, &mut rng).unwrap();
            partials.push(p.answer_partial(&publics[j], &servers[j], &q).unwrap());
            states.push(st);
        }
        let mut want = vec![0u16; 2];
        for src in &srcs {
            for (w, v) in want.iter_mut().zip(src.cell(2).unwrap()) {
                *w = (*w + v) & 0xFF;
            }
        }
        let pps: Vec<&_> = publics.iter().collect();
        let ans = p.aggregate(&pps, partials).unwrap();
        let mut cps: Vec<&mut _> = clients.iter_mut().collect();
        let got = p.recover_sum(&pps, &mut cps, states, &ans, 0).unwrap();
        if got != want {
            bad += 1;
        }
    }
    let (a, _) = instance(&p, 6, 1);
    let (b, _) = instance(&p, 7, 2);
    let (c, _) = instance(&p, 8, 3);
    let sum = p
        .log2_correctness_sum(&[&a.public, &b.public, &c.public])
        .unwrap();
    assert!((sum.log2() - 0.042f64.log2()).abs() < 1e-9);
    rate_in("mock_sum_rate", bad, TRIALS, 0.042, 0.042).unwrap();
}

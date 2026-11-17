//! Round trips at the named configurations on small item counts, and at the conformance set on the shapes that
//! exercise every case of the layout: one item (`dim0 = 1`, `nu2 = 0`), a free first dimension (`dim0` not a power
//! of two), the fold dimension, zero padding inside an item and a cell in the last slot.
use keyword_pir_core::rand_core::SeedableRng;
use keyword_pir_core::{BuildCtx, IndexPir, Seed};
use keyword_pir_spiral::SpiralPir;
use keyword_pir_testkit::Tier;
use keyword_pir_testkit::data::random_cells;
use rand_chacha::ChaCha20Rng;

fn check(pir: &SpiralPir, cells: u64, width: u32, indices: &[u64]) {
    let mut r = ChaCha20Rng::seed_from_u64(cells ^ u64::from(width));
    let db = random_cells(pir.plain_space(), width, cells, &mut r).unwrap();
    let mut s = pir
        .setup(
            db.clone(),
            &mut BuildCtx::new(Seed::from_u64(cells)),
            &mut r,
        )
        .unwrap();
    for &i in indices {
        let (q, st) = pir.query(&s.public, &mut s.client, i, &mut r).unwrap();
        let a = pir.answer(&s.public, &s.server, &q).unwrap();
        let got = pir.recover(&s.public, &mut s.client, st, &a).unwrap();
        assert_eq!(
            Some(got.as_slice()),
            db.cell(i),
            "N = {cells}, w = {width}, index {i}"
        );
    }
}

#[test]
fn tiny_covers_the_layout_cases() {
    let pir = SpiralPir::tiny();
    // 1 item; 1365 cells per item (4096 / 3): first, middle and last slot, then the padding (a zero cell).
    check(&pir, 5, 3, &[0, 4]);
    // 2 items (nu2 = 1, dim0 = 1); 3 items (nu2 = 2, dim0 = 1); 7 items (nu2 = 2, dim0 = 2, the free first
    // dimension); the last cell of each.
    check(&pir, 1366, 3, &[0, 1364, 1365]);
    check(&pir, 3 * 1365, 3, &[0, 1365, 3 * 1365 - 1]);
    check(&pir, 7 * 1365 - 5, 3, &[0, 1364, 6 * 1365, 7 * 1365 - 6]);
    // A cell as wide as an item: Lambda = 1.
    check(&pir, 3, 4096, &[0, 1, 2]);
}

#[test]
fn indices_in_the_padding_of_the_last_item_read_zero_cells() {
    let pir = SpiralPir::tiny();
    let mut r = ChaCha20Rng::seed_from_u64(1);
    let db = random_cells(pir.plain_space(), 3, 5, &mut r).unwrap();
    let mut s = pir
        .setup(db, &mut BuildCtx::new(Seed::from_u64(1)), &mut r)
        .unwrap();
    let (q, st) = pir.query(&s.public, &mut s.client, 100, &mut r).unwrap();
    let a = pir.answer(&s.public, &s.server, &q).unwrap();
    assert_eq!(
        pir.recover(&s.public, &mut s.client, st, &a).unwrap(),
        vec![0, 0, 0]
    );
}

#[test]
fn l256_round_trips_across_slots_and_the_fold_dimension() {
    let pir = SpiralPir::l256();
    // 100 cells of 528 elements (kappa = 4): 4 items (31 cells each), nu2 = 2, dim0 = 1.
    check(&pir, 100, 528, &[0, 30, 31, 99]);
    // 31 * 70 cells: 70 items, nu2 = 6, dim0 = 2 (the free first dimension). Small and Heavy tiers only
    // (`KWPIR_TESTKIT_PROFILE`; about 5 s in the test profile): the free first dimension is also covered by the
    // 7-item case of `tiny_covers_the_layout_cases` and by `free_first_dim.rs`.
    if Tier::from_env() != Tier::Tiny {
        check(&pir, 31 * 70, 528, &[0, 31 * 64, 31 * 70 - 1]);
    }
}

#[test]
fn l1024_round_trips() {
    let pir = SpiralPir::l1024();
    // 28 cells of 1652 elements (kappa = 5): 4 items (9 cells each).
    check(&pir, 28, 1652, &[0, 8, 9, 27]);
}

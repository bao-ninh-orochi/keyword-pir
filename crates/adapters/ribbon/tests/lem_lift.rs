// PORTED-FROM: LanePIR crates/lanepir-ribbon/tests/lemma_3.rs @ 13b6a5a4cc3f17970893baf998638be9bd0509ad (Apache-2.0)
// Changed: band lists come from core's `Placer<RibbonLanes<W>>` with the `Single` policy; `SolveParams` is gone (kappa comes from the records' `PlainSpace`) so the kappa-range checks are dropped; `rand` 0.9 calls become `rand_core` 0.10 / `rand::RngExt` calls; the exhaustive part (`exhaustive_*`, test-only `Tiny` band word) is new (D80 (7)).

//! `lem:lift` (Lemma 3, `06-anylane.tex`): for `F_2`-independent band vectors the per-lane
//! `Z_{2^kappa}` solver finds `D` with `M D = R` exactly, by `kappa` Hensel-lifting passes of an
//! `F_2` solve reusing one echelon form; the free rows are uniform; and the solution is determined
//! by the right-hand side and the free-row choice.
//!
//! Two parts. The sampled part (carried from LanePIR) runs lanes built by a real `Placer` at every
//! shipped width and checks them with `verify_lane`, which shares no state with the solver. The
//! exhaustive part (new, D80 (7)) enumerates, for `rho <= 4`, every ordered list of at most four
//! bands over a test-only tiny band word, with `kappa = 2` and `w = 1`, and checks against brute
//! force over `Z_4^rho`: solvable for every right-hand side iff the rows are independent over
//! `F_2`; a dependent list is refused at its first dependent band; and every free-row choice
//! extends to exactly one solution, the one the solver returns.
use keyword_pir_core::PlainSpace;
use keyword_pir_core::lane::Insertion;
use keyword_pir_core::lane::{Offer, PlacementPolicy, Placer};
use keyword_pir_core::rand_core::{Rng, SeedableRng};
use keyword_pir_ribbon::band::Band;
use keyword_pir_ribbon::error::RibbonError;
use keyword_pir_ribbon::lane::Lane;
use keyword_pir_ribbon::lanes::RibbonLanes;
use keyword_pir_ribbon::solve::{FreeRows, SliceRecords, solve_lane, verify_lane};
use keyword_pir_ribbon::word::{BandWord, U256};
use rand::RngExt;
use rand_chacha::ChaCha20Rng;
use std::collections::HashMap;

fn rng(seed: u8) -> ChaCha20Rng {
    ChaCha20Rng::from_seed([seed; 32])
}

fn space(kappa: u32) -> PlainSpace {
    PlainSpace::pow2(kappa).unwrap()
}

/// `n * w` random cells, each below `2^kappa`.
fn random_records(n: usize, w: u32, kappa: u32, seed: u8) -> Vec<u16> {
    let mut rng = rng(seed);
    let mask = if kappa == 16 {
        0xFFFF
    } else {
        (1u16 << kappa) - 1
    };
    (0..n * w as usize)
        .map(|_| rng.random::<u16>() & mask)
        .collect()
}

fn recs(kappa: u32, cells: u32, data: &[u16]) -> SliceRecords<'_> {
    SliceRecords {
        space: space(kappa),
        cells,
        data,
    }
}

/// Offers random valid bands to one `Single` lane through a real `Placer`, stopping the moment
/// exactly `target_accepted` have been accepted. Returns the accepted bands in acceptance order,
/// the final pivot table and the accepted-walk step count.
fn place_one_lane<W: BandWord>(
    rho: u32,
    target_accepted: u32,
    seed: u64,
) -> (Vec<Band<W>>, Vec<Option<W>>, u64) {
    assert!(target_accepted < rho, "leave at least one free row");
    let s = RibbonLanes::<W>::new();
    let mut r = ChaCha20Rng::seed_from_u64(seed);
    let mut placer = Placer::new(&s, PlacementPolicy::Single, rho, 1).unwrap();
    let mut by_key: HashMap<u32, Band<W>> = HashMap::new();
    let beta = W::BITS;
    let max_attempts = target_accepted.saturating_mul(50).saturating_add(50_000);
    let mut key = 0u32;
    while placer.lanes()[0].pivot_count() < target_accepted && key < max_attempts {
        let start = r.random_range(0..=(rho - beta));
        let mut bytes = vec![0u8; (beta / 8) as usize];
        r.fill_bytes(&mut bytes);
        bytes[0] |= 1;
        let band = Band::<W>::from_le_bytes(start, &bytes, rho).unwrap();
        by_key.insert(key, band);
        placer.offer(&s, &band, key, 0).unwrap();
        key += 1;
    }
    assert_eq!(placer.lanes()[0].pivot_count(), target_accepted);
    let pivots: Vec<Option<W>> = (0..rho).map(|row| placer.lanes()[0].pivot(row)).collect();
    let accepted_steps = placer.stats().accepted_steps;
    let ids = placer.finish().lanes.remove(0);
    let bands = ids.iter().map(|k| by_key[k]).collect();
    (bands, pivots, accepted_steps)
}

/// A crafted sequence that fills a `rho == 32` (`u32`) lane completely: band `i = (0, 1 | 1 << i)`.
fn place_one_full_lane_u32() -> Vec<Band<u32>> {
    let rho = 32u32;
    let s = RibbonLanes::<u32>::new();
    let mut placer = Placer::new(&s, PlacementPolicy::Single, rho, 1).unwrap();
    let mut bands = Vec::new();
    for i in 0..rho {
        let c = if i == 0 { 1 } else { 1 | (1u32 << i) };
        let band = Band::<u32>::new(0, c, rho).unwrap();
        assert!(matches!(
            placer.offer(&s, &band, i, 0).unwrap(),
            Offer::Placed { .. }
        ));
        bands.push(band);
    }
    assert!(placer.lanes()[0].is_full());
    bands
}

/// Right-tail quantile of chi-squared (Wilson-Hilferty): `df * (1 - 2/(9 df) + z sqrt(2/(9 df)))^3`.
fn wilson_hilferty_chi2_quantile(df: f64, z: f64) -> f64 {
    let a = 2.0 / (9.0 * df);
    df * (1.0 - a + z * a.sqrt()).powi(3)
}

fn check_partial_lane_for_beta<W: BandWord>(beta: u32, seed: u64, kappas: &[u32]) {
    let rho = 6 * beta;
    let target_accepted = rho - 2 * beta; // leaves 2 beta rows free
    let (bands, _pivots, _steps) = place_one_lane::<W>(rho, target_accepted, seed);
    let n = u32::try_from(bands.len()).unwrap();
    assert_eq!(n, target_accepted);
    for &kappa in kappas {
        let w = 5u32;
        let data = random_records(bands.len(), w, kappa, (seed as u8) ^ (kappa as u8));
        let records = recs(kappa, w, &data);
        let (solution, stats) = solve_lane::<W, _>(rho, &bands, &records, &mut rng(kappa as u8))
            .unwrap_or_else(|e| panic!("beta={beta} kappa={kappa}: solve_lane failed: {e}"));
        assert_eq!(
            (stats.keys, stats.free_rows, stats.passes),
            (n, rho - n, kappa)
        );
        verify_lane::<W>(rho, &bands, &records, &solution)
            .unwrap_or_else(|e| panic!("beta={beta} kappa={kappa}: verify_lane failed: {e}"));
    }
}

#[test]
fn solution_satisfies_system_over_z2k() {
    let kappas = [1u32, 2, 5, 9, 16];
    check_partial_lane_for_beta::<u32>(32, 101, &kappas);
    check_partial_lane_for_beta::<u64>(64, 102, &kappas);
    check_partial_lane_for_beta::<u128>(128, 103, &kappas);
    check_partial_lane_for_beta::<U256>(256, 104, &kappas);

    // One full lane (n = rho): no free rows at all.
    let rho = 32u32;
    let bands = place_one_full_lane_u32();
    assert_eq!(bands.len(), rho as usize);
    for &kappa in &kappas {
        let w = 3u32;
        let data = random_records(bands.len(), w, kappa, 200 ^ (kappa as u8));
        let records = recs(kappa, w, &data);
        let (solution, stats) = solve_lane::<u32, _>(rho, &bands, &records, &mut rng(9))
            .unwrap_or_else(|e| panic!("full lane kappa={kappa}: {e}"));
        assert_eq!((stats.keys, stats.free_rows), (rho, 0));
        verify_lane::<u32>(rho, &bands, &records, &solution)
            .unwrap_or_else(|e| panic!("full lane kappa={kappa}: verify_lane failed: {e}"));
    }
}

#[test]
fn same_echelon_form_serves_all_passes() {
    let rho = 512u32; // u128 => beta = 128
    let (bands, placement_pivots, accepted_steps) = place_one_lane::<u128>(rho, 256, 42);
    assert!(!bands.is_empty());

    // Re-inserting the same bands in the same order reproduces the placement's pivots exactly,
    // which is what the solver's private replay relies on.
    let mut fresh = Lane::<u128>::new(rho).unwrap();
    for band in &bands {
        assert!(matches!(fresh.try_insert(band), Insertion::Accepted { .. }));
    }
    let rebuilt: Vec<Option<u128>> = (0..rho).map(|r| fresh.pivot(r)).collect();
    assert_eq!(rebuilt, placement_pivots);

    // The solver's replay work per pass equals the placement lane's accepted-walk step count.
    let (kappa, w) = (9, 4u32);
    let data = random_records(bands.len(), w, kappa, 43);
    let (_solution, stats) =
        solve_lane::<u128, _>(rho, &bands, &recs(kappa, w, &data), &mut rng(44)).unwrap();
    assert_eq!(stats.reinsert_steps_per_pass, accepted_steps);
}

#[test]
fn free_rows_uniform() {
    let rho = 64u32;
    let kappa = 4u32; // 2^4 = 16 bins, df = 15
    let (bands, pivots, _) = place_one_lane::<u32>(rho, 32, 777);
    let free_row = (0..rho)
        .find(|&r| pivots[r as usize].is_none())
        .expect("a partially filled lane has a free row");
    let w = 1u32;
    let data = random_records(bands.len(), w, kappa, 5);
    let records = recs(kappa, w, &data);

    let trials: u64 = 16_000;
    let mut counts = [0u64; 16];
    for seed in 0..trials {
        let mut free = ChaCha20Rng::seed_from_u64(seed);
        let (solution, _) = solve_lane::<u32, _>(rho, &bands, &records, &mut free).unwrap();
        let value = solution.row(free_row)[0];
        assert!(value < 16);
        counts[value as usize] += 1;
    }
    let expected = trials as f64 / 16.0;
    let chi2: f64 = counts
        .iter()
        .map(|&c| {
            let d = c as f64 - expected;
            d * d / expected
        })
        .sum();
    let threshold = wilson_hilferty_chi2_quantile(15.0, 6.0);
    assert!(
        chi2 < threshold,
        "chi2 = {chi2} > {threshold}; counts = {counts:?}"
    );
}

#[test]
fn dependent_bands_are_rejected() {
    let rho = 64u32;
    let s = 10u32;
    let (c0, c1) = (0b0011u32, 0b0101u32);
    let b0 = Band::<u32>::new(s, c0, rho).unwrap();
    let b1 = Band::<u32>::new(s, c1, rho).unwrap();

    let lanes = RibbonLanes::<u32>::new();
    let mut placer = Placer::new(&lanes, PlacementPolicy::Single, rho, 1).unwrap();
    assert!(matches!(
        placer.offer(&lanes, &b0, 0, 0).unwrap(),
        Offer::Placed { .. }
    ));
    assert!(matches!(
        placer.offer(&lanes, &b1, 1, 0).unwrap(),
        Offer::Placed { .. }
    ));

    let xor = c0 ^ c1;
    let tz = xor.trailing_zeros();
    let b2 = Band::<u32>::new(s + tz, xor >> tz, rho).unwrap();
    // The placer itself refuses the third band too.
    assert!(matches!(
        placer.offer(&lanes, &b2, 2, 0).unwrap(),
        Offer::Unplaced { .. }
    ));

    let data = random_records(3, 4, 9, 88);
    let err =
        solve_lane::<u32, _>(rho, &[b0, b1, b2], &recs(9, 4, &data), &mut rng(1)).unwrap_err();
    assert_eq!(err, RibbonError::DependentBands { position: 2 });
}

#[test]
fn verify_lane_detects_corruption() {
    let (rho, kappa) = (128u32, 9u32);
    let (bands, _, _) = place_one_lane::<u32>(rho, 64, 321);
    let w = 4u32;
    let mut data = random_records(bands.len(), w, kappa, 122);
    let (solution, _) =
        solve_lane::<u32, _>(rho, &bands, &recs(kappa, w, &data), &mut rng(9)).unwrap();
    verify_lane::<u32>(rho, &bands, &recs(kappa, w, &data), &solution).unwrap();
    data[0] ^= 1;
    let err = verify_lane::<u32>(rho, &bands, &recs(kappa, w, &data), &solution).unwrap_err();
    assert!(matches!(err, RibbonError::VerifyFailed { .. }));
}

#[test]
fn solution_is_deterministic_for_a_seed() {
    let (rho, kappa) = (96u32, 9u32);
    let (bands, _, _) = place_one_lane::<u32>(rho, 48, 555);
    let w = 5u32;
    let data = random_records(bands.len(), w, kappa, 156);
    let records = recs(kappa, w, &data);
    let (sol1, stats1) = solve_lane::<u32, _>(rho, &bands, &records, &mut rng(42)).unwrap();
    let (sol2, stats2) = solve_lane::<u32, _>(rho, &bands, &records, &mut rng(42)).unwrap();
    assert_eq!(sol1.as_slice(), sol2.as_slice());
    assert_eq!(stats1, stats2);
    let (sol3, _) = solve_lane::<u32, _>(rho, &bands, &records, &mut rng(43)).unwrap();
    assert_ne!(
        sol1.as_slice(),
        sol3.as_slice(),
        "another stream must change the free rows"
    );
}

#[test]
fn empty_lane_is_all_random() {
    let (rho, kappa, w) = (40u32, 9u32, 3u32);
    let records = recs(kappa, w, &[]);
    let (solution, stats) = solve_lane::<u32, _>(rho, &[], &records, &mut rng(1)).unwrap();
    assert_eq!((stats.keys, stats.free_rows, stats.passes), (0, rho, kappa));
    assert_eq!((solution.rows(), solution.cols()), (rho, w));
    verify_lane::<u32>(rho, &[], &records, &solution).unwrap();
    let (solution2, _) = solve_lane::<u32, _>(rho, &[], &records, &mut rng(2)).unwrap();
    assert_ne!(solution.as_slice(), solution2.as_slice());
}

#[test]
fn every_solve_lane_and_verify_lane_error_path_is_exercised() {
    let ok_data = [0u16; 4];
    let ok_records = recs(9, 4, &ok_data);

    assert_eq!(
        solve_lane::<u32, _>(0, &[], &ok_records, &mut rng(1)).unwrap_err(),
        RibbonError::ZeroRows
    );
    let zero_w = recs(9, 0, &[]);
    assert!(matches!(
        solve_lane::<u32, _>(64, &[], &zero_w, &mut rng(1)).unwrap_err(),
        RibbonError::ShapeMismatch { .. }
    ));
    let oversized = Band::<u32>::new(40, 1, 100).unwrap();
    assert!(matches!(
        solve_lane::<u32, _>(64, &[oversized], &ok_records, &mut rng(1)).unwrap_err(),
        RibbonError::ShapeMismatch { .. }
    ));
    let one_band = [Band::<u32>::new(0, 1, 64).unwrap()];
    let two_data = [0u16; 8];
    assert_eq!(
        solve_lane::<u32, _>(64, &one_band, &recs(9, 4, &two_data), &mut rng(1)).unwrap_err(),
        RibbonError::RecordShapeMismatch {
            expected: 1,
            got: 2
        }
    );

    // verify_lane validates independently, before it compares anything.
    let (vbands, _, _) = place_one_lane::<u32>(48, 24, 901);
    let vw = 4u32;
    let vdata = random_records(vbands.len(), vw, 9, 202);
    let vrecords = recs(9, vw, &vdata);
    let (vsolution, _) = solve_lane::<u32, _>(48, &vbands, &vrecords, &mut rng(3)).unwrap();
    assert_eq!(
        verify_lane::<u32>(0, &[], &ok_records, &vsolution).unwrap_err(),
        RibbonError::ZeroRows
    );
    assert_eq!(
        verify_lane::<u32>(56, &vbands, &vrecords, &vsolution).unwrap_err(),
        RibbonError::RecordShapeMismatch {
            expected: 56,
            got: 48
        }
    );
    let w2 = vw + 1;
    let data2 = random_records(vbands.len(), w2, 9, 203);
    assert_eq!(
        verify_lane::<u32>(48, &vbands, &recs(9, w2, &data2), &vsolution).unwrap_err(),
        RibbonError::RecordShapeMismatch {
            expected: w2,
            got: vw
        }
    );
}

// ---------------------------------------------------------------------------------------------
// The exhaustive part (D80 (7)).

/// A test-only band word of `B` bits (`1 <= B <= 8`), so lanes of at most four rows can hold bands.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Tiny<const B: u32>(u8);

impl<const B: u32> Tiny<B> {
    const MASK: u8 = ((1u16 << B) - 1) as u8;
}

impl<const B: u32> BandWord for Tiny<B> {
    const BITS: u32 = B;
    const ZERO: Self = Tiny(0);
    fn from_le_bytes(bytes: &[u8]) -> Self {
        Tiny(bytes.first().copied().unwrap_or(0) & Self::MASK)
    }
    fn is_zero(self) -> bool {
        self.0 == 0
    }
    fn xor(self, rhs: Self) -> Self {
        Tiny(self.0 ^ rhs.0)
    }
    fn trailing_zeros(self) -> u32 {
        if self.0 == 0 {
            B
        } else {
            self.0.trailing_zeros()
        }
    }
    fn shr(self, n: u32) -> Self {
        if n >= B { Tiny(0) } else { Tiny(self.0 >> n) }
    }
    fn bit(self, j: u32) -> bool {
        j < B && (self.0 >> j) & 1 == 1
    }
    fn clear_lowest_set_bit(self) -> Self {
        Tiny(self.0 & self.0.wrapping_sub(1))
    }
    fn count_ones(self) -> u32 {
        self.0.count_ones()
    }
}

/// The free-row stream of the exhaustive test: a script of words, consumed in order.
struct Script {
    words: Vec<u64>,
    next: usize,
}

impl FreeRows for Script {
    fn next_u64(&mut self) -> u64 {
        let w = self
            .words
            .get(self.next)
            .copied()
            .expect("the script ran out");
        self.next += 1;
        w
    }
}

/// The full row of a band as a bitmask over `rho <= 4` columns.
fn row_mask<W: BandWord>(band: &Band<W>) -> u8 {
    band.rows().fold(0u8, |m, r| m | (1 << r))
}

/// `M D mod 4` for 0/1 rows given as bit masks and `D in Z_4^rho` packed as `d[i]`.
fn mat_vec(rows: &[u8], d: &[u8]) -> Vec<u8> {
    rows.iter()
        .map(|&m| {
            (0..d.len())
                .filter(|&c| (m >> c) & 1 == 1)
                .fold(0u8, |a, c| (a + d[c]) % 4)
        })
        .collect()
}

/// The index of the first row of `rows` that is an `F_2` combination of the earlier ones.
fn first_dependent(rows: &[u8]) -> Option<usize> {
    let mut basis: Vec<u8> = Vec::new();
    for (k, &row) in rows.iter().enumerate() {
        let mut v = row;
        for &b in &basis {
            if v ^ b < v {
                v ^= b;
            }
        }
        if v == 0 {
            return Some(k);
        }
        basis.push(v);
        basis.sort_unstable_by(|a, b| b.cmp(a));
    }
    None
}

/// All valid bands for `rho` rows and width `W::BITS`.
fn all_bands<W: BandWord>(rho: u32) -> Vec<Band<W>> {
    let beta = W::BITS;
    let mut out = Vec::new();
    for start in 0..=(rho - beta) {
        for c in (1u16..(1 << beta)).step_by(2) {
            out.push(
                Band::<W>::new(start, W::from_le_bytes(&[u8::try_from(c).unwrap()]), rho).unwrap(),
            );
        }
    }
    out
}

/// Every ordered list of `m` bands from `bands` (with repetition).
fn lists<W: BandWord>(bands: &[Band<W>], m: usize) -> Vec<Vec<Band<W>>> {
    let mut out: Vec<Vec<Band<W>>> = vec![Vec::new()];
    for _ in 0..m {
        out = out
            .into_iter()
            .flat_map(|l| {
                bands.iter().map(move |b| {
                    let mut l2 = l.clone();
                    l2.push(*b);
                    l2
                })
            })
            .collect();
    }
    out
}

/// All `D in Z_4^rho`.
fn all_d(rho: usize) -> Vec<Vec<u8>> {
    let mut out = vec![Vec::new()];
    for _ in 0..rho {
        out = out
            .into_iter()
            .flat_map(|d| {
                (0..4u8).map(move |v| {
                    let mut d2 = d.clone();
                    d2.push(v);
                    d2
                })
            })
            .collect();
    }
    out
}

/// Returns `(independent lists, dependent lists)` checked for this `(rho, W)`.
fn exhaustive<W: BandWord>(rho: u32) -> (usize, usize) {
    let rho_us = rho as usize;
    let bands = all_bands::<W>(rho);
    let ds = all_d(rho_us);
    let (mut independent, mut dependent) = (0usize, 0usize);
    for m in 0..=4usize {
        for list in lists(&bands, m) {
            let rows: Vec<u8> = list.iter().map(row_mask).collect();
            let image: HashMap<Vec<u8>, Vec<&Vec<u8>>> =
                ds.iter().fold(HashMap::new(), |mut acc, d| {
                    acc.entry(mat_vec(&rows, d)).or_default().push(d);
                    acc
                });
            match first_dependent(&rows) {
                Some(k) => {
                    dependent += 1;
                    // Not solvable for every Y: the image misses a right-hand side.
                    assert!(image.len() < 4usize.pow(m as u32), "rows {rows:?}");
                    let zeros = vec![0u16; m];
                    let records = recs(2, 1, &zeros);
                    let err = solve_lane::<W, _>(
                        rho,
                        &list,
                        &records,
                        &mut Script {
                            words: vec![],
                            next: 0,
                        },
                    )
                    .unwrap_err();
                    assert_eq!(
                        err,
                        RibbonError::DependentBands { position: k },
                        "rows {rows:?}"
                    );
                }
                None => {
                    independent += 1;
                    // Solvable for every Y.
                    assert_eq!(image.len(), 4usize.pow(m as u32), "rows {rows:?}");
                    // The rows without a pivot in the replayed echelon form.
                    let mut lane = Lane::<W>::new(rho).unwrap();
                    for b in &list {
                        assert!(matches!(lane.try_insert(b), Insertion::Accepted { .. }));
                    }
                    let free: Vec<usize> = (0..rho_us)
                        .rev()
                        .filter(|&r| lane.pivot(u32::try_from(r).unwrap()).is_none())
                        .collect();
                    assert_eq!(free.len(), rho_us - m);
                    for (y, solutions) in &image {
                        let data: Vec<u16> = y.iter().map(|&v| u16::from(v)).collect();
                        // Every choice f of the free rows extends to exactly one solution.
                        for d_star in solutions {
                            let f: Vec<u8> = free.iter().map(|&r| d_star[r]).collect();
                            let matching: Vec<&&Vec<u8>> = solutions
                                .iter()
                                .filter(|d| free.iter().zip(&f).all(|(&r, &v)| d[r] == v))
                                .collect();
                            assert_eq!(
                                matching.len(),
                                1,
                                "uniqueness: rows {rows:?} y {y:?} f {f:?}"
                            );
                            // Script: pass nu draws the free rows descending, one word each.
                            let mut words = Vec::new();
                            for nu in 0..2 {
                                for &r in &free {
                                    words.push(u64::from((d_star[r] >> nu) & 1));
                                }
                            }
                            let mut script = Script { words, next: 0 };
                            let (sol, stats) =
                                solve_lane::<W, _>(rho, &list, &recs(2, 1, &data), &mut script)
                                    .unwrap();
                            assert_eq!(
                                script.next,
                                script.words.len(),
                                "every scripted word is used"
                            );
                            assert_eq!(stats.free_rows as usize, free.len());
                            let got: Vec<u8> = (0..rho)
                                .map(|r| u8::try_from(sol.row(r)[0]).unwrap())
                                .collect();
                            assert_eq!(&got, *d_star, "rows {rows:?} y {y:?} f {f:?}");
                            assert_eq!(mat_vec(&rows, &got), *y);
                            verify_lane::<W>(rho, &list, &recs(2, 1, &data), &sol).unwrap();
                        }
                    }
                }
            }
        }
    }
    (independent, dependent)
}

#[test]
fn exhaustive_lift_for_rho_up_to_four() {
    let mut totals = (0usize, 0usize);
    let mut add = |(i, d): (usize, usize)| {
        totals.0 += i;
        totals.1 += d;
    };
    for rho in 1..=4u32 {
        add(exhaustive::<Tiny<1>>(rho));
        if rho >= 2 {
            add(exhaustive::<Tiny<2>>(rho));
        }
        if rho >= 3 {
            add(exhaustive::<Tiny<3>>(rho));
        }
        if rho >= 4 {
            add(exhaustive::<Tiny<4>>(rho));
        }
    }
    // Reachability: both kinds of lists occur, in numbers.
    assert!(totals.0 > 1_000 && totals.1 > 1_000, "{totals:?}");
}

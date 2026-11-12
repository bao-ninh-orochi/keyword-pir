//! Appendix `app:pq`: the plaintext modulus is `p = 2^kappa` with `q = 2^32`, so `p | q` always. The
//! choice of `kappa` is explicit in every recipe (D50) and gated by `check_delta_target` on the composed
//! bounds (D118); `LwePir::max_kappa` is only an analytic helper over `delta_lin`.
//!
//! Checks: only `kappa` in 1..=16 is representable, `Delta * p = q`, the round trip holds at every
//! small `kappa`, an out-of-range LWE dimension is a typed configuration error, and `max_kappa` at the
//! paper geometry against the `2^-41` target: 9 for the SimplePIR shape (`kappa = 10` misses it) and, for
//! FrodoPIR, 10 on the default centered cells (D116, Bernstein tail D117; `kappa = 11` misses) and 9 on
//! canonical cells. The same Bernstein tail puts the tall `rho = N` rows (D114) below `2^-40` at `kappa = 9`
//! and above it at `kappa = 10`.

use keyword_pir_core::{
    BuildCtx, CellArray, DbShape, ErrorKind, IndexPir, Log2Prob, MatrixShape, PlainSpace, Seed,
};
use keyword_pir_lwe::{Centering, FrodoPir, ShapePolicy, SimplePir};
use rand_chacha::ChaCha20Rng;
use rand_core::{Rng, SeedableRng};

fn space(kappa: u32) -> PlainSpace {
    PlainSpace::pow2(kappa).unwrap()
}

#[test]
fn p_divides_q_guard() {
    for kappa in 1..=16 {
        let p = u64::from(space(kappa).modulus());
        assert_eq!(p, 1u64 << kappa);
        assert_eq!((1u64 << 32) % p, 0, "p | q at kappa {kappa}");
        assert_eq!(p * (1u64 << (32 - kappa)), 1u64 << 32, "Delta * p = q");
        assert!(FrodoPir::new(space(kappa)).is_ok());
        assert!(SimplePir::new(space(kappa)).is_ok());
    }
    // A modulus that is not 2^kappa, or kappa outside 1..=16, cannot be built.
    assert!(PlainSpace::pow2(0).is_err());
    assert!(PlainSpace::pow2(17).is_err());
    assert!(PlainSpace::pow2(32).is_err());
}

/// `Delta = q / p` as the crate uses it, read off two queries drawn from the same RNG seed: they share
/// `(s, e)`, so `qu(index 0) - qu(index 1)` is `Delta` at row 0 and `-Delta` at row 1 (the difference
/// of the two lifted unit vectors). It fails if the crate's `Delta` is not `2^(32 - kappa)`.
#[test]
fn delta_through_the_crate_is_q_over_p() {
    for kappa in 1..=16u32 {
        let pir = FrodoPir::new(space(kappa)).unwrap().with_lwe_dim(64);
        let mut r = ChaCha20Rng::from_seed([kappa as u8; 32]);
        let db = CellArray::new(space(kappa), 1, vec![0u16, 1]).unwrap();
        let mut s = pir
            .setup(db, &mut BuildCtx::new(Seed::from_u64(2)), &mut r)
            .unwrap();
        let mut query_at = |index: u64| {
            let mut same = ChaCha20Rng::from_seed([0x77; 32]);
            pir.query(&s.public, &mut s.client, index, &mut same)
                .unwrap()
                .0
        };
        let (q0, q1) = (query_at(0), query_at(1));
        let delta = 1u32 << (32 - kappa);
        assert_eq!(q0.as_slice().len(), 2, "kappa {kappa}");
        assert_eq!(q0.as_slice()[0].wrapping_sub(q1.as_slice()[0]), delta);
        assert_eq!(q1.as_slice()[1].wrapping_sub(q0.as_slice()[1]), delta);
        assert_eq!(
            u64::from(delta) * u64::from(space(kappa).modulus()),
            1u64 << 32,
            "Delta * p = q at kappa {kappa}"
        );
    }
}

/// Deterministic round trips at the kappas the `max_kappa` bound puts inside the noise cliff at
/// paper size (13..=15). At a handful of rows the noise `e^T D` of the ternary error is at most
/// `rho * p / 2` in magnitude (centered cells), below `Delta / 2` for `rho <= 4` at kappa 13 and 14
/// and for `rho = 1` at kappa 15; kappa 16 can fail even at `rho = 1`.
#[test]
fn round_trip_at_toy_sizes_up_to_kappa_15() {
    for (kappa, max_rows) in [(13u32, 4u32), (14, 4), (15, 1)] {
        for rows in 1..=max_rows {
            let pir = FrodoPir::new(space(kappa)).unwrap().with_lwe_dim(64);
            let mut r = ChaCha20Rng::from_seed([kappa as u8 ^ 0x40; 32]);
            // Worst-case cells for the centered lift: p/2 (stored as -p/2) and p/2 - 1, plus a spread.
            let half = u16::try_from(1u32 << (kappa - 1)).unwrap();
            let data: Vec<u16> = (0..rows)
                .map(|i| match i % 3 {
                    0 => half,
                    1 => half - 1,
                    _ => u16::try_from(r.next_u32() & ((1u32 << kappa) - 1)).unwrap(),
                })
                .collect();
            let db = CellArray::new(space(kappa), 1, data).unwrap();
            let mut s = pir
                .setup(db.clone(), &mut BuildCtx::new(Seed::from_u64(3)), &mut r)
                .unwrap();
            for i in 0..u64::from(rows) {
                let (q, st) = pir.query(&s.public, &mut s.client, i, &mut r).unwrap();
                let ans = pir.answer(&s.public, &s.server, &q).unwrap();
                let got = pir.recover(&s.public, &mut s.client, st, &ans).unwrap();
                assert_eq!(
                    got,
                    db.cell(i).unwrap(),
                    "kappa {kappa}, rho {rows}, row {i}"
                );
            }
        }
    }
}

#[test]
fn round_trip_at_every_small_kappa() {
    for kappa in 1..=12 {
        let pir = FrodoPir::new(space(kappa)).unwrap().with_lwe_dim(64);
        let mut r = ChaCha20Rng::from_seed([kappa as u8; 32]);
        let mask = (1u32 << kappa) - 1;
        let data: Vec<u16> = (0..4 * 2)
            .map(|_| u16::try_from(r.next_u32() & mask).unwrap())
            .collect();
        let db = CellArray::new(space(kappa), 2, data).unwrap();
        let mut s = pir
            .setup(db.clone(), &mut BuildCtx::new(Seed::from_u64(1)), &mut r)
            .unwrap();
        for i in 0..4 {
            let (q, st) = pir.query(&s.public, &mut s.client, i, &mut r).unwrap();
            let ans = pir.answer(&s.public, &s.server, &q).unwrap();
            let got = pir.recover(&s.public, &mut s.client, st, &ans).unwrap();
            assert_eq!(got, db.cell(i).unwrap(), "kappa {kappa}");
        }
    }
}

#[test]
fn lwe_dimension_out_of_range_is_a_configuration_error() {
    let shape = DbShape {
        cells: 10,
        width: 3,
        space: space(9),
    };
    for n in [0, 8193, u32::MAX] {
        let pir = FrodoPir::new(space(9)).unwrap().with_lwe_dim(n);
        assert_eq!(
            pir.plan(&shape).unwrap_err().kind(),
            ErrorKind::InvalidParams,
            "n = {n}"
        );
    }
}

/// `kappa -> geometry` for 256 B records at f = 64: w = ceil((64 + 2048) / kappa).
fn geometry(rows: u32, lanes: u32) -> impl Fn(PlainSpace) -> Option<MatrixShape> {
    move |sp| {
        let w = (64 + 2048u32).div_ceil(sp.kappa());
        Some(MatrixShape {
            rows,
            lanes,
            width: w,
            space: sp,
        })
    }
}

#[test]
fn max_kappa_at_the_paper_geometry() {
    let target = Log2Prob::new(-41.0).unwrap();
    // S-256: rho about 15 500, L = 66. F-256: rho = 255 000, L = 4.
    let s = SimplePir::new(space(9)).unwrap();
    assert_eq!(
        s.max_kappa(target, geometry(15_500, 66))
            .map(PlainSpace::kappa),
        Some(9)
    );
    // FrodoPIR centers its cells by default (D116) and the paper form is the Bernstein tail (D117):
    // kappa = 10 meets the target (about -59.7), kappa = 11 does not. LanePIR's canonical cells stop at 9.
    let f = FrodoPir::new(space(9)).unwrap();
    assert_eq!(
        f.max_kappa(target, geometry(255_000, 4))
            .map(PlainSpace::kappa),
        Some(10)
    );
    let canonical = f.clone().with_centering(Centering::Canonical);
    assert_eq!(
        canonical
            .max_kappa(target, geometry(255_000, 4))
            .map(PlainSpace::kappa),
        Some(9)
    );
    // Through the plan itself, on the default path.
    let delta_lin_at = |kappa: u32| {
        let sp = space(kappa);
        let w = geometry(255_000, 4)(sp).unwrap().width;
        FrodoPir::new(sp)
            .unwrap()
            .with_shape(ShapePolicy::Fixed {
                rows: 255_000,
                lanes: 4,
            })
            .plan(&DbShape {
                cells: 1_020_000,
                width: w,
                space: sp,
            })
            .unwrap()
            .bounds
            .paper
            .delta_lin
            .log2()
    };
    assert!(delta_lin_at(9) <= -41.0);
    assert!(delta_lin_at(10) <= -41.0, "{}", delta_lin_at(10));
    assert!(delta_lin_at(11) > -41.0, "{}", delta_lin_at(11));
}

#[test]
fn max_kappa_skips_invalid_geometries_and_reports_none() {
    let f = FrodoPir::new(space(9)).unwrap();
    let t = Log2Prob::new(-41.0).unwrap();
    assert_eq!(f.max_kappa(t, |_| None), None);
    // kappa above 9 invalid: the answer is the best valid one.
    let got = f.max_kappa(t, |sp| {
        (sp.kappa() <= 9)
            .then(|| geometry(255_000, 4)(sp))
            .flatten()
    });
    assert_eq!(got.map(PlainSpace::kappa), Some(9));
    // Out of reach.
    let hopeless = Log2Prob::new(-1e18).unwrap();
    assert_eq!(f.max_kappa(hopeless, geometry(255_000, 4)), None);
}

/// `log2` of the crate's paper form (the Bernstein tail, D117, on the default centered cells) for a tall
/// FrodoPIR row (`rho = N`, `w` columns of a read, `256 B` or `1024 B` records at f = 64 so `w` follows `kappa`),
/// times the number of reads, capped at 0.
fn log2_tall_row(n: u64, value_bytes: u32, reads: u32, kappa: u32) -> f64 {
    let sp = space(kappa);
    let w = (64 + 8 * value_bytes).div_ceil(kappa);
    let pir = FrodoPir::new(sp).unwrap();
    assert_eq!(pir.config().centering, Centering::Centered);
    let delta = pir
        .with_shape(ShapePolicy::Fixed {
            rows: u32::try_from(n).unwrap(),
            lanes: 1,
        })
        .plan(&DbShape {
            cells: n,
            width: w,
            space: sp,
        })
        .unwrap()
        .bounds
        .paper
        .delta
        .log2();
    (delta + f64::from(reads).log2()).min(0.0)
}

/// D114, restated for the paper form (D117) on centered cells (D116): every tall FrodoPIR row
/// (`rho = N = 1 130 496`) sits below `2^-40` at `kappa = 9` and above it at `kappa = 10`; `reads` is the
/// number of probes the adapter makes. The values are the lead's.
#[test]
fn bernstein_tail_for_the_tall_rows_meets_2_pow_minus_40_at_kappa_9_only() {
    const N: u64 = 1_130_496;
    // (row, value bytes, reads, log2 delta at kappa = 9, at kappa = 10)
    let rows = [
        (
            "chalamet-layout-f@256 / ibff-hom-f@256,d3",
            256,
            1,
            -246.2,
            -7.3,
        ),
        (
            "chalamet-layout-f@1024 / ibff-hom-f@1024,d3",
            1024,
            1,
            -244.2,
            -5.3,
        ),
        ("kpir-kvs-f@256,d3", 256, 3, -244.6, -5.7),
        ("kpir-kvs-f@1024,d3", 1024, 3, -242.6, -3.8),
    ];
    for (row, bytes, reads, want9, want10) in rows {
        let at9 = log2_tall_row(N, bytes, reads, 9);
        assert!((at9 - want9).abs() <= 0.2, "{row}: {at9} against {want9}");
        assert!(at9 <= -40.0, "{row} meets 2^-40 at kappa 9");
        let at10 = log2_tall_row(N, bytes, reads, 10);
        assert!(
            (at10 - want10).abs() <= 0.3,
            "{row}: {at10} against {want10}"
        );
        assert!(at10 > -40.0, "{row} fails 2^-40 at kappa 10: {at10}");
    }
}

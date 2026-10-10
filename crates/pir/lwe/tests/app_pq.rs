//! Appendix `app:pq`: the plaintext modulus is `p = 2^kappa` with `q = 2^32`, so `p | q` always, and the
//! choice of `kappa` is guarded by the bound (`max_kappa`, D50).
//!
//! Checks: only `kappa` in 1..=16 is representable, `Delta * p = q`, the round trip holds at every
//! small `kappa`, an out-of-range LWE dimension is a typed configuration error, and `max_kappa` returns 9
//! at the paper geometry (the value Appendix C pins) because `kappa = 10` misses the `2^-41` target.

use keyword_pir_core::{
    BuildCtx, CellArray, DbShape, ErrorKind, IndexPir, Log2Prob, MatrixShape, PlainSpace, Seed,
};
use keyword_pir_lwe::{FrodoPir, ShapePolicy, SimplePir};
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
fn max_kappa_is_nine_at_the_paper_geometry() {
    let target = Log2Prob::new(-41.0).unwrap();
    // S-256: rho about 15 500, L = 66. F-256: rho = 255 000, L = 4.
    let s = SimplePir::new(space(9)).unwrap();
    assert_eq!(
        s.max_kappa(target, geometry(15_500, 66))
            .map(PlainSpace::kappa),
        Some(9)
    );
    let f = FrodoPir::new(space(9)).unwrap();
    assert_eq!(
        f.max_kappa(target, geometry(255_000, 4))
            .map(PlainSpace::kappa),
        Some(9)
    );
    // Through the plan itself: kappa = 9 meets the target and kappa = 10 does not.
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
    assert!(delta_lin_at(10) > -41.0);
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

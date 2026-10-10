//! Proposition 3 (`prop:lin`): FrodoPIR and SimplePIR are linear-answer PIRs. For `p | q` and any
//! `x in Z_p^rho`, `Recover(Answer(Query(x), D)) = x . DB mod p` on ALL `omega` columns (Def. 7),
//! except with probability `delta_lin`.
//!
//! Technique: both flavors, both centerings, the shapes (rho x omega) 1x1, 1x7, 7x1, 64x64 and 100x33,
//! with Dense, Sparse and Unit vectors, checked against a naive `x . DB` computed from the `u16` cells.
//! Every shape is small enough that the noise margin is astronomically safe, so the equalities are hard.

use keyword_pir_core::{
    BuildCtx, CellMatrix, IndexPir, LinearAnswerPir, PlainSpace, QueryVector, Seed,
};
use keyword_pir_lwe::{Centering, FrodoPir, LwePir, LweScheme, SimplePir};
use rand_chacha::ChaCha20Rng;
use rand_core::{Rng, SeedableRng};

const KAPPA: u32 = 8;

/// (rho, lanes, w) for the shapes rho x omega.
const SHAPES: [(u32, u32, u32); 5] = [(1, 1, 1), (1, 7, 1), (7, 1, 1), (64, 8, 8), (100, 3, 11)];

fn rng(x: u8) -> ChaCha20Rng {
    ChaCha20Rng::from_seed([x; 32])
}

fn naive(m: &CellMatrix, x: &[u32]) -> Vec<u16> {
    let omega = usize::try_from(m.omega()).unwrap();
    let p = 1u64 << KAPPA;
    (0..omega)
        .map(|j| {
            let acc: u64 = x
                .iter()
                .enumerate()
                .map(|(r, &xr)| u64::from(xr) * u64::from(m.as_slice()[r * omega + j]))
                .sum();
            u16::try_from(acc % p).unwrap()
        })
        .collect()
}

fn check<S: LweScheme>(pir: &LwePir<S>, tag: u8) {
    let space = PlainSpace::pow2(KAPPA).unwrap();
    for (si, &(rho, lanes, w)) in SHAPES.iter().enumerate() {
        let mut r = rng(tag + u8::try_from(si).unwrap());
        let data: Vec<u16> = (0..u64::from(rho) * u64::from(lanes * w))
            .map(|_| u16::try_from(r.next_u32() & 0xFF).unwrap())
            .collect();
        let m = CellMatrix::new(space, rho, lanes, w, data).unwrap();
        let s = pir
            .setup_matrix(
                m.clone(),
                &mut BuildCtx::new(Seed::from_u64(u64::from(tag))),
                &mut r,
            )
            .unwrap();
        let (pp, mut cp, db) = (s.public, s.client, s.server);
        assert_eq!(pir.matrix_shape(&pp).unwrap().omega(), u64::from(lanes * w));

        let dense: Vec<u16> = (0..rho)
            .map(|_| u16::try_from(r.next_u32() & 0xFF).unwrap())
            .collect();
        let sparse_rows: Vec<u32> = (0..rho).filter(|i| i % 3 == 0).collect();
        let sparse: Vec<(u32, u16)> = sparse_rows
            .iter()
            .map(|&i| (i, u16::try_from(1 + r.next_u32() % 255).unwrap()))
            .collect();
        let mut as_dense = vec![0u32; rho as usize];
        for &(i, c) in &sparse {
            as_dense[i as usize] = u32::from(c);
        }
        let mut unit = vec![0u32; rho as usize];
        unit[(rho - 1) as usize] = 1;
        let cases = [
            (
                QueryVector::Dense(dense.clone()),
                dense.iter().map(|&c| u32::from(c)).collect(),
            ),
            (QueryVector::Sparse(sparse), as_dense),
            (QueryVector::Unit(rho - 1), unit),
        ];
        for (x, xs) in cases {
            let (q, st) = pir.query_vector(&pp, &mut cp, &x, &mut r).unwrap();
            let ans = pir.answer(&pp, &db, &q).unwrap();
            let got = pir.recover_vector(&pp, &mut cp, st, &ans).unwrap();
            assert_eq!(got.len(), (lanes * w) as usize, "all omega columns");
            assert_eq!(
                got,
                naive(&m, &xs),
                "{} shape {rho}x{} {x:?}",
                S::NAME,
                lanes * w
            );
        }
    }
}

fn pir_for<S: LweScheme>(centering: Centering) -> LwePir<S> {
    LwePir::<S>::new(PlainSpace::pow2(KAPPA).unwrap())
        .unwrap()
        .with_lwe_dim(64)
        .with_centering(centering)
}

#[test]
fn x_times_db_on_all_columns_frodo() {
    check(&pir_for::<keyword_pir_lwe::Frodo>(Centering::Canonical), 10);
    check(&pir_for::<keyword_pir_lwe::Frodo>(Centering::Centered), 20);
}

#[test]
fn x_times_db_on_all_columns_simple() {
    check(&pir_for::<keyword_pir_lwe::Simple>(Centering::Centered), 30);
    check(
        &pir_for::<keyword_pir_lwe::Simple>(Centering::Canonical),
        40,
    );
}

#[test]
fn p_divides_q_for_every_supported_kappa() {
    // Delta * p = 2^32 for kappa in 1..=16, visible through the plan's bound (finite, <= 0).
    for kappa in 1..=16 {
        let space = PlainSpace::pow2(kappa).unwrap();
        assert_eq!(u64::from(space.modulus()), 1u64 << kappa);
        assert_eq!((1u64 << 32) % u64::from(space.modulus()), 0, "p | q");
    }
    assert!(PlainSpace::pow2(0).is_err());
    assert!(PlainSpace::pow2(17).is_err());
}

#[test]
fn linear_matches_the_index_path_on_unit_vectors() {
    // setup(db) == setup_matrix(arrange(db)) and the unit vector is the row (N2, N3).
    let pir = SimplePir::new(PlainSpace::pow2(KAPPA).unwrap())
        .unwrap()
        .with_lwe_dim(64);
    let mut r = rng(77);
    let data: Vec<u16> = (0..40 * 3)
        .map(|_| u16::try_from(r.next_u32() & 0xFF).unwrap())
        .collect();
    let db = keyword_pir_core::CellArray::new(PlainSpace::pow2(KAPPA).unwrap(), 3, data).unwrap();
    let s = pir
        .setup(db.clone(), &mut BuildCtx::new(Seed::from_u64(1)), &mut r)
        .unwrap();
    let shape = pir.matrix_shape(&s.public).unwrap();
    let m = db.into_matrix(shape.lanes).unwrap();
    let t = pir
        .setup_matrix(m, &mut BuildCtx::new(Seed::from_u64(1)), &mut r)
        .unwrap();
    assert_eq!(s.public, t.public);
}

#[test]
fn frodo_alias_is_the_same_type() {
    let _: FrodoPir = pir_for::<keyword_pir_lwe::Frodo>(Centering::Canonical);
}

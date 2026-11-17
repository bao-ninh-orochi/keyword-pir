//! End to end at the smallest shape the vendored tests use (the `respire-l256-d3` set at the
//! toy shape `DIM1 = 24`, `nu2 = 3`, 768 records of up to `D3 = 512` coefficients): framework
//! cells -> `RespireDb` -> setup -> query -> answer -> extract equals the record. Also the
//! unhappy paths of the entry points that take caller data: each is a typed
//! `keyword_pir_core::Error`, none panics.

mod common;

use common::{L256_D3, below};
use keyword_pir_core::rand_core::SeedableRng;
use keyword_pir_core::{CellArray, Error, Limits, PlainSpace};
use keyword_pir_respire::db::RespireDb;
use keyword_pir_respire::params::{RespireConfig, ShapeInfo, check_shape};
use keyword_pir_respire::respire;
use keyword_pir_respire::respire::scheme::{Respire, RespireParams, RespireParamsExpanded};
use rand_chacha::ChaCha20Rng;

const PARAMS: RespireParamsExpanded = L256_D3.params(24, 3);
type Toy = respire!(PARAMS);

const WIDTH: u32 = 100;
const CELLS: u64 = 700;

fn cells(rng: &mut ChaCha20Rng, kappa: u32, width: u32, n: u64) -> CellArray {
    let space = PlainSpace::pow2(kappa).unwrap();
    let data = (0..n * u64::from(width))
        .map(|_| below(rng, u64::from(space.modulus())) as u16)
        .collect();
    CellArray::new(space, width, data).unwrap()
}

#[test]
fn setup_query_answer_extract_returns_the_record() {
    let mut rng = ChaCha20Rng::seed_from_u64(51);
    let arr = cells(&mut rng, 5, WIDTH, CELLS);
    let db = RespireDb::<Toy>::from_cells(&RespireConfig::default(), &arr).unwrap();
    assert_eq!((db.rows(), db.width()), (CELLS as u32, WIDTH));
    assert_eq!(db.bytes(), ShapeInfo::of::<Toy>().db_words * 8);
    let (qk, pp) = Toy::setup(&mut rng);
    // First, last, a middle cell, and the zero padding past the array.
    for idx in [
        0usize,
        1,
        333,
        CELLS as usize - 1,
        CELLS as usize,
        Toy::DB_SIZE - 1,
    ] {
        let q = Toy::query_one(&qk, idx, &mut rng).unwrap();
        let a = Toy::answer_one(&pp, db.data(), &q).unwrap();
        let r = Toy::answer_compress_chunk(&pp, std::slice::from_ref(&a));
        let out = Toy::extract_one(&qk, &r).unwrap();
        let got = Toy::record_to_coeffs(&out[0], WIDTH as usize);
        let want: Vec<u32> = match arr.cell(idx as u64) {
            Some(cell) => cell.iter().map(|&x| u32::from(x)).collect(),
            None => vec![0; WIDTH as usize],
        };
        assert_eq!(got, want, "record {idx}");
    }
}

#[test]
fn the_database_rejects_what_the_shape_cannot_hold() {
    let mut rng = ChaCha20Rng::seed_from_u64(52);
    let cfg = RespireConfig::default();
    let from = |arr: &CellArray, cfg: &RespireConfig| RespireDb::<Toy>::from_cells(cfg, arr);

    // The cell modulus is not p = 32.
    let wrong_p = cells(&mut rng, 4, WIDTH, 10);
    assert!(matches!(from(&wrong_p, &cfg), Err(Error::Mismatch { .. })));
    // More cells than DB_SIZE = 768.
    let too_many = cells(&mut rng, 5, 1, Toy::DB_SIZE as u64 + 1);
    assert!(matches!(from(&too_many, &cfg), Err(Error::Mismatch { .. })));
    // Wider than D3 = 512.
    let too_wide = cells(&mut rng, 5, 513, 2);
    assert!(matches!(from(&too_wide, &cfg), Err(Error::Mismatch { .. })));
    // The preprocessed buffer is over the ceiling: refused before it is allocated.
    let ok = cells(&mut rng, 5, WIDTH, 10);
    let tiny = RespireConfig::new(Limits {
        max_buffer_words: 1000,
    });
    assert!(matches!(from(&ok, &tiny), Err(Error::TooLarge { .. })));
    assert!(from(&ok, &cfg).is_ok());
}

#[test]
fn the_entry_points_reject_bad_caller_data_with_typed_errors() {
    let mut rng = ChaCha20Rng::seed_from_u64(53);
    let arr = cells(&mut rng, 5, WIDTH, 10);
    let db = RespireDb::<Toy>::from_cells(&RespireConfig::default(), &arr).unwrap();
    let (qk, pp) = Toy::setup(&mut rng);

    // A record index past the shape.
    assert!(matches!(
        Toy::query_one(&qk, Toy::DB_SIZE, &mut rng),
        Err(Error::IndexOutOfRange { .. })
    ));
    let q = Toy::query_one(&qk, 3, &mut rng).unwrap();

    // A database of the wrong length.
    assert!(matches!(
        Toy::answer_one(&pp, &Vec::new(), &q),
        Err(Error::ShapeMismatch { .. })
    ));
    // Queries whose vectors have the wrong length (either of the two).
    let mut short_reg = q.clone();
    short_reg.0.1.pop();
    assert!(matches!(
        Toy::answer_one(&pp, db.data(), &short_reg),
        Err(Error::ShapeMismatch { .. })
    ));
    let mut long_gsw = q.clone();
    long_gsw.1.1.push(long_gsw.1.1[0]);
    assert!(matches!(
        Toy::answer_one(&pp, db.data(), &long_gsw),
        Err(Error::ShapeMismatch { .. })
    ));

    // A response with no ring element, or with more than N_VEC = 1.
    let a = Toy::answer_one(&pp, db.data(), &q).unwrap();
    let r = Toy::answer_compress_chunk(&pp, std::slice::from_ref(&a));
    let mut empty = r.clone();
    empty.1.clear();
    assert!(matches!(
        Toy::extract_one(&qk, &empty),
        Err(Error::ShapeMismatch { .. })
    ));
    let mut long = r.clone();
    long.1.push(long.1[0].clone());
    assert!(matches!(
        Toy::extract_one(&qk, &long),
        Err(Error::ShapeMismatch { .. })
    ));
    assert!(Toy::extract_one(&qk, &r).is_ok());

    // Nothing to sum.
    assert!(matches!(
        Toy::answer_sum(&[]),
        Err(Error::ShapeMismatch { .. })
    ));
    assert!(matches!(
        Toy::answer_sum_compress(&pp, &[]),
        Err(Error::ShapeMismatch { .. })
    ));
}

#[test]
fn check_shape_accepts_the_toy_shape_and_rejects_a_batch() {
    check_shape::<Toy>().unwrap();
    let info = ShapeInfo::of::<Toy>();
    assert_eq!(
        (info.d1, info.d3, info.dim1, info.nu2, info.nu3),
        (2048, 512, 24, 3, 2)
    );
    assert_eq!(info.records_per_poly, 4);
    assert_eq!(info.db_records, 768);
    assert_eq!(info.db_polys, 24 * 8);

    // A batch of two records per query is outside what the backend drives.
    const BATCH: RespireParamsExpanded = RespireParams {
        BATCH_SIZE: 2,
        ..L256_D3.base(24, 3)
    }
    .expand();
    type Batch = respire!(BATCH);
    assert!(matches!(
        check_shape::<Batch>(),
        Err(Error::InvalidParams { .. })
    ));
}

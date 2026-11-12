//! A rejected query vector leaves everything untouched: the caller's RNG has not advanced and
//! (for the warm path) `b0` carries no partial write (`LweError`'s "validates before mutating"
//! contract; F-LWEB-07).

use crate::engine::{self as pir, QueryVector};
use crate::error::LweError;
use crate::matrix::Database;
use crate::params::{Centering, LweParams, Shape};
use crate::scheme::Frodo;
use keyword_pir_core::Limits;
use rand_chacha::ChaCha20Rng;
use rand_core::{Rng, SeedableRng};

fn setup() -> pir::Setup<Frodo> {
    let lwe = LweParams::from_bits(8, 8, Centering::Canonical).unwrap();
    let shape = Shape::new(4, 3).unwrap();
    let db = Database::from_zp(shape, lwe, vec![1u32; 12], &Limits::DEFAULT).unwrap();
    pir::setup::<Frodo>(db, [0x31u8; 32], &Limits::DEFAULT).unwrap()
}

#[test]
fn an_invalid_query_vector_does_not_advance_the_rng() {
    let s = setup();
    let bad: [QueryVector<'_>; 5] = [
        QueryVector::Unit(4),
        QueryVector::Dense(&[0, 0, 0]),
        QueryVector::Dense(&[0, 0, 0, 256]),
        QueryVector::Sparse(&[(0, 1), (9, 1)]),
        QueryVector::Sparse(&[(0, 1), (1, 300)]),
    ];
    for q in bad {
        let mut used = ChaCha20Rng::from_seed([0x32u8; 32]);
        let mut fresh = ChaCha20Rng::from_seed([0x32u8; 32]);
        assert!(pir::query(&s.params, &s.matrix, q, &mut used).is_err());
        assert_eq!(used.next_u64(), fresh.next_u64(), "{q:?} advanced the rng");
    }
}

#[test]
fn an_invalid_prepared_query_vector_is_rejected_before_b0_is_written() {
    let s = setup();
    let mut rng = ChaCha20Rng::from_seed([0x33u8; 32]);
    let prep = pir::prepare(&s.params, &s.matrix, &s.hint, &mut rng).unwrap();
    let err = pir::query_prepared(&s.params, prep, QueryVector::Sparse(&[(0, 1), (7, 1)]))
        .err()
        .unwrap();
    assert_eq!(
        err,
        LweError::IndexOutOfRange {
            what: "row",
            index: 7,
            bound: 4
        }
    );
}

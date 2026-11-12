//! Edge cases of the cell containers and shapes: typed errors, never panics.

use keyword_pir_core::{
    CellArray, CellMatrix, Error, Geometry, Limits, MatrixShape, PlainSpace, Probe, QueryVector,
    RelaxedDb,
};

fn sp(k: u32) -> PlainSpace {
    PlainSpace::pow2(k).unwrap()
}

#[test]
fn plain_space_range() {
    assert!(PlainSpace::pow2(0).is_err());
    assert!(PlainSpace::pow2(17).is_err());
    assert!(PlainSpace::pow2(u32::MAX).is_err());
    assert_eq!(sp(1).modulus(), 2);
    assert_eq!(sp(16).modulus(), 65536);
    assert_eq!(sp(16).mask(), u16::MAX);
    assert_eq!(sp(9).mask(), 511);
}

#[test]
fn cell_array_rejects_bad_input() {
    assert!(CellArray::new(sp(4), 0, vec![]).is_err());
    assert!(CellArray::new(sp(4), 3, vec![0; 4]).is_err());
    assert!(matches!(
        CellArray::new(sp(4), 1, vec![16]),
        Err(Error::ValueOutOfRange { .. })
    ));
    let a = CellArray::new(sp(4), 2, vec![1, 2, 3, 4]).unwrap();
    assert_eq!(a.len(), 2);
    assert_eq!(a.cell(1), Some(&[3u16, 4][..]));
    assert_eq!(a.cell(2), None);
    assert_eq!(a.cell(u64::MAX), None);
    let empty = CellArray::new(sp(4), 2, vec![]).unwrap();
    assert!(empty.is_empty());
    assert_eq!(empty.cell(0), None);
}

#[test]
fn zeros_validate_and_do_not_overflow() {
    let a = CellArray::zeros(sp(9), 3, 4).unwrap();
    assert_eq!((a.len(), a.width()), (4, 3));
    assert!(a.as_slice().iter().all(|&x| x == 0));
    assert!(CellArray::zeros(sp(9), 0, 4).is_err());
    assert!(CellArray::zeros(sp(9), u32::MAX, u64::MAX).is_err());
    let m = CellMatrix::zeros(sp(9), 5, 2, 3).unwrap();
    assert_eq!((m.rows(), m.lanes(), m.width(), m.omega()), (5, 2, 3, 6));
    assert!(CellMatrix::zeros(sp(9), 0, 2, 3).is_err());
    assert!(CellMatrix::zeros(sp(9), 5, 0, 3).is_err());
    assert!(CellMatrix::zeros(sp(9), 5, 2, 0).is_err());
    // u32::MAX^3 overflows u64
    assert!(CellMatrix::zeros(sp(9), u32::MAX, u32::MAX, u32::MAX).is_err());
}

#[test]
fn matrix_validates_and_views_are_total() {
    assert!(CellMatrix::new(sp(4), 2, 2, 2, vec![0; 7]).is_err());
    assert!(CellMatrix::new(sp(4), 0, 2, 2, vec![]).is_err());
    assert!(CellMatrix::new(sp(4), 1, 1, 1, vec![16]).is_err());
    let m = CellMatrix::new(sp(4), 2, 2, 2, (0..8).collect()).unwrap();
    assert_eq!(m.row(1), Some(&[4u16, 5, 6, 7][..]));
    assert_eq!(m.row(2), None);
    assert!(m.lane(2).is_none());
    let l = m.lane(1).unwrap();
    assert_eq!(l.rows(), 2);
    assert_eq!(l.row(1), &[6, 7]);
}

#[test]
fn relaxed_db_checks_parts() {
    assert!(RelaxedDb::new(vec![]).is_err());
    let a = CellArray::zeros(sp(4), 2, 3).unwrap();
    let b = CellArray::zeros(sp(4), 3, 3).unwrap();
    let c = CellArray::zeros(sp(5), 2, 3).unwrap();
    assert!(RelaxedDb::new(vec![a.clone(), b]).is_err());
    assert!(RelaxedDb::new(vec![a.clone(), c]).is_err());
    let db = RelaxedDb::new(vec![a.clone(), a]).unwrap();
    assert_eq!(db.total_cells(), 6);
    assert!(db.cell(&Probe { part: 2, pos: 0 }).is_none());
    assert!(db.cell(&Probe { part: 1, pos: 3 }).is_none());
    assert!(db.cell(&Probe { part: 1, pos: 2 }).is_some());
    assert_eq!(db.flatten().unwrap().len(), 6);
}

#[test]
fn geometry_flat_index_is_total() {
    let g = Geometry {
        part_lens: vec![3, 0, 4],
        cell_width: 2,
    };
    assert_eq!(g.parts(), 3);
    assert_eq!(g.total_cells(), 7);
    assert_eq!(g.flat_index(&Probe { part: 0, pos: 2 }), Some(2));
    assert_eq!(g.flat_index(&Probe { part: 0, pos: 3 }), None);
    assert_eq!(g.flat_index(&Probe { part: 1, pos: 0 }), None);
    assert_eq!(g.flat_index(&Probe { part: 2, pos: 0 }), Some(3));
    assert_eq!(g.flat_index(&Probe { part: 2, pos: 3 }), Some(6));
    assert_eq!(g.flat_index(&Probe { part: 3, pos: 0 }), None);
    assert_eq!(
        g.flat_index(&Probe {
            part: u32::MAX,
            pos: 0
        }),
        None
    );
    // a hostile geometry from the server saturates instead of overflowing
    let h = Geometry {
        part_lens: vec![u64::MAX, u64::MAX],
        cell_width: 1,
    };
    assert_eq!(h.total_cells(), u64::MAX);
    assert_eq!(h.flat_index(&Probe { part: 1, pos: 1 }), None);
}

#[test]
fn matrix_shape_locate_edges() {
    let s = MatrixShape {
        rows: 4,
        lanes: 3,
        width: 2,
        space: sp(9),
    };
    assert_eq!(s.cells(), 12);
    assert_eq!(s.omega(), 6);
    assert_eq!(s.locate(0).unwrap(), (0, 0));
    assert_eq!(s.locate(4).unwrap(), (1, 1));
    assert_eq!(s.locate(11).unwrap(), (3, 2));
    assert!(matches!(s.locate(12), Err(Error::IndexOutOfRange { .. })));
    assert!(s.locate(u64::MAX).is_err());
    let zero = MatrixShape { lanes: 0, ..s };
    assert!(zero.locate(0).is_err());
    let big = MatrixShape {
        rows: u32::MAX,
        lanes: u32::MAX,
        width: u32::MAX,
        space: sp(9),
    };
    assert!(big.locate(big.cells() - 1).is_ok());
    assert!(big.locate(big.cells()).is_err());
}

#[test]
fn query_vector_validation() {
    let p = sp(4);
    assert!(QueryVector::Unit(3).validate(4, p).is_ok());
    assert!(QueryVector::Unit(4).validate(4, p).is_err());
    assert!(
        QueryVector::Sparse(vec![(0, 1), (2, 15)])
            .validate(4, p)
            .is_ok()
    );
    assert!(
        QueryVector::Sparse(vec![(2, 1), (0, 1)])
            .validate(4, p)
            .is_err()
    );
    assert!(
        QueryVector::Sparse(vec![(1, 1), (1, 2)])
            .validate(4, p)
            .is_err()
    );
    assert!(QueryVector::Sparse(vec![(1, 0)]).validate(4, p).is_err());
    assert!(QueryVector::Sparse(vec![(1, 16)]).validate(4, p).is_err());
    assert!(QueryVector::Sparse(vec![(4, 1)]).validate(4, p).is_err());
    assert!(QueryVector::Dense(vec![0, 1, 2, 3]).validate(4, p).is_ok());
    assert!(QueryVector::Dense(vec![0, 1, 2]).validate(4, p).is_err());
    assert!(
        QueryVector::Dense(vec![0, 1, 2, 16])
            .validate(4, p)
            .is_err()
    );
}

#[test]
fn limits_check_is_inclusive_and_checked_before_allocating() {
    let l = Limits {
        max_buffer_words: 10,
    };
    assert!(l.check("x", 10).is_ok());
    assert!(matches!(
        l.check("x", 11),
        Err(Error::TooLarge {
            what: "x",
            words: 11,
            max: 10
        })
    ));
    assert!(Limits::DEFAULT.check("a", 1 << 31).is_ok());
    assert!(Limits::DEFAULT.check("a", (1 << 31) + 1).is_err());
}

#[test]
fn into_matrix_rejects_empty_array_and_zero_lanes() {
    // a zero-row matrix would make `lane(mu)` slice past the end (review #115)
    let empty = CellArray::new(sp(4), 2, vec![]).unwrap();
    assert!(matches!(
        empty.clone().into_matrix(3),
        Err(Error::InvalidParams { .. })
    ));
    assert!(empty.into_matrix(0).is_err());
    let one = CellArray::new(sp(4), 2, vec![1, 2]).unwrap();
    let mut m = one.into_matrix(3).unwrap();
    assert_eq!((m.rows(), m.lanes()), (1, 3));
    for mu in 0..3 {
        assert_eq!(m.lane(mu).unwrap().rows(), 1);
        assert_eq!(m.lane_mut(mu).unwrap().rows(), 1);
    }
}

#[test]
fn size_errors_name_their_unit_and_real_numbers() {
    use keyword_pir_core::PayloadCodec;
    // payload width: the amount is the width in elements, not the payload bits
    let e = PayloadCodec::new(64, u32::MAX, sp(1)).unwrap_err();
    let Error::TooLarge { what, words, max } = e else {
        panic!("{e:?}")
    };
    assert_eq!(what, "payload width in elements");
    assert_eq!(words, (64 + 8 * u64::from(u32::MAX)).div_ceil(1));
    assert_eq!(max, u64::from(u32::MAX));
    // arithmetic overflow is InvalidParams with a message, not "u64::MAX exceeds u64::MAX"
    let e = CellArray::zeros(sp(9), u32::MAX, u64::MAX).unwrap_err();
    assert!(matches!(e, Error::InvalidParams { .. }), "{e:?}");
    assert!(e.to_string().contains("overflows u64"), "{e}");
    let e = CellMatrix::zeros(sp(9), u32::MAX, u32::MAX, u32::MAX).unwrap_err();
    assert!(e.to_string().contains("overflows u64"), "{e}");
    // a count is not "words"
    let e = Error::TooLarge {
        what: "lane count",
        words: 5,
        max: 3,
    };
    assert_eq!(e.to_string(), "lane count: 5 exceeds the limit of 3");
}

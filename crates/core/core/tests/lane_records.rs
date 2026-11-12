//! Object-safety control for `LaneRecords`: the trait can be implemented from outside the crate, used as
//! `&dyn LaneRecords`, and exposes the element space (the solver needs `kappa`). The `Rec` implementation below is
//! test code, so this checks the trait's shape, not any behaviour of `keyword-pir-core`.

use keyword_pir_core::PlainSpace;
use keyword_pir_core::lane::LaneRecords;

struct Rec(PlainSpace, Vec<Vec<u16>>);

impl LaneRecords for Rec {
    fn len(&self) -> usize {
        self.1.len()
    }
    fn record_cells(&self) -> u32 {
        u32::try_from(self.1.first().map_or(0, Vec::len)).unwrap()
    }
    fn space(&self) -> PlainSpace {
        self.0
    }
    fn write_record(&self, pos: usize, out: &mut [u16]) {
        out.copy_from_slice(&self.1[pos]);
    }
}

#[test]
fn records_report_their_space() {
    let r = Rec(PlainSpace::pow2(9).unwrap(), vec![vec![1, 2], vec![3, 4]]);
    let dynr: &dyn LaneRecords = &r;
    assert_eq!(dynr.space().kappa(), 9);
    assert_eq!(
        (dynr.len(), dynr.record_cells(), dynr.is_empty()),
        (2, 2, false)
    );
    let mut out = [0u16; 2];
    dynr.write_record(1, &mut out);
    assert_eq!(out, [3, 4]);
}

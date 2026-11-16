//! Testkit conformance of `Pla`: Adapter, Windowed (W1), UnitWindowed (U1), PickDecode (K1), and the
//! `WholeRows<Pla>` compiler (shape kpir, slack 1) as a linear adapter.
use keyword_pir_compose::{RowShape, WholeRows, WholeRowsPublic};
use keyword_pir_pla::Pla;
use keyword_pir_testkit::*;

fn pla(eps: u32, f: u32) -> Pla {
    Pla::new(eps, f).unwrap()
}

fn wr(eps: u32, f: u32, shape: RowShape, slack: u32) -> WholeRows<Pla> {
    WholeRows::new(pla(eps, f), shape, slack).unwrap()
}

adapter_conformance!(
    pla4,
    pla(4, 32),
    small_f = pla(4, 8),
    mismatch = pla(3, 32),
    min_store = 11
);
adapter_conformance!(
    pla1,
    pla(1, 32),
    small_f = pla(1, 8),
    mismatch = pla(2, 32),
    min_store = 5
);
// A second instance at kappa = 9 and 32-byte values (#196), with the exact-law window on `xi`.
adapter_conformance!(
    pla4_k9,
    pla(4, 32),
    small_f = pla(4, 8),
    mismatch = pla(3, 32),
    min_store = 11,
    kappa = 9,
    value_len = 32,
    exact_xi = true
);
windowed_conformance!(pla4_windowed, pla(4, 32));
unit_windowed_conformance!(pla4_unit, pla(4, 32));
unit_windowed_conformance!(pla1_unit, pla(1, 32));
pick_decode_conformance!(pla4_pick, pla(4, 32), small_f = pla(4, 8));
pick_decode_conformance!(pla1_pick, pla(1, 32), small_f = pla(1, 8));

linear_adapter_conformance!(
    wr_pla_kpir,
    wr(4, 32, RowShape::Kpir, 1),
    small_f = wr(4, 8, RowShape::Kpir, 1),
    mismatch = wr(4, 32, RowShape::Tight, 0),
    min_store = 11
);
linear_adapter_conformance!(
    wr_pla_tight,
    wr(4, 32, RowShape::Tight, 0),
    small_f = wr(4, 8, RowShape::Tight, 0),
    min_store = 11
);
compiler_conformance!(
    wr_pla_window,
    wr(4, 32, RowShape::Kpir, 1),
    inner = pla(4, 32),
    kind = wholerows,
    stride = |pp: &WholeRowsPublic<_>| u64::from(pp.stride),
    min_store = 11
);

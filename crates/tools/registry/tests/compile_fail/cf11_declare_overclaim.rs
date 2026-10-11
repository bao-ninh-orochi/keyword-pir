//! CF11 `declare_overclaim` (design 08 section 7): the over-claim layer of the four "flags cannot lie"
//! layers. Claiming `Mergeable` on `ToyRibbon` (key-dependent coefficients) must not compile.
use keyword_pir_erased::{DynAdapterAny, erase_adapter};
use keyword_pir_registry::*;
use keyword_pir_testkit::toys::ToyRibbon;

const NOCITE: &[Cite] = &[];

declare_adapter! {
    module: ribbon_decl, ty: ToyRibbon, shape: Probe,
    id: "ribbon", name: "ToyRibbon", maturity: Maturity::Reference, cites: NOCITE,
    summary: "toy ribbon", notes: "", crate_name: "keyword-pir-testkit",
    caps: [Windowed, UnitWindowed, SumDecode, Mergeable], flags: AdapterCaps::NONE, lane_twin: None,
    decode: DecodeKind::Sum,
    typical_e: ExpansionInfo { lo: 1.03, hi: 1.10, basis: "formula" },
    pp_r: PpRClass::Seeds, probes: ProbeRule::Fixed(1),
    tau: TauRule::Const(1),
    params: &[],
    build: |_| Ok(DynAdapterAny::Probe(
        erase_adapter(ToyRibbon::new(32)).windowed().unit_windowed().sum_decode().finish(),
    )),
    ctor: ToyRibbon::new(32),
    conformance: [],
}

fn main() {
    let _ = ribbon_decl::entry();
}

//! INSECURE entries for the `tiny-*` smoke recipes (feature `mock`, D68): `MockPir` as the PIR `mock`, the toy
//! binary-fuse adapter as `toy-bff` and the toy Ribbon lane structure as `toy-ribbon-lane`. Their maturity is
//! `InsecureTest`: `run` refuses them without `--allow-insecure`, and the generated docs leave them out.
use crate::convert::uint;
use keyword_pir_core::{Caps, DbShape, IndexPir, Plan, Result};
use keyword_pir_erased::{DynAdapterAny, DynLaneStructure, erase, erase_adapter};
use keyword_pir_registry::{
    AdapterCaps, Cite, DecodeKind, ExpansionInfo, Maturity, ParamDefault, ParamMap, ParamSpec,
    ParamTy, PpRClass, ProbeRule, Registry, ShapeSupport, TauRule, declare_adapter,
    declare_index_pir,
};
use keyword_pir_testkit::MockPir;
use keyword_pir_testkit::toys::{ToyBff, ToyRibbonLane};

const NOCITE: &[Cite] = &[];
const TESTKIT: &str = "keyword-pir-testkit";

const fn int(name: &'static str, default: i64, lo: i64, hi: i64) -> ParamSpec {
    ParamSpec {
        name,
        ty: ParamTy::Int,
        default: ParamDefault::Int(default),
        range: Some((lo, hi)),
        doc: "an integer",
        suggest: &[],
    }
}

const MOCK_PARAMS: &[ParamSpec] = &[int("kappa", 9, 1, 16)];
const TOY_BFF_PARAMS: &[ParamSpec] = &[int("arity", 3, 3, 4), int("f", 64, 1, 64)];
const TOY_LANE_PARAMS: &[ParamSpec] = &[int("beta", 128, 1, 4096), int("f", 64, 1, 64)];

fn mock_pir(p: &ParamMap) -> Result<MockPir> {
    let p = p.resolve(MOCK_PARAMS)?;
    Ok(MockPir::new(uint(&p, "kappa")?))
}

fn mock_plan(p: &ParamMap, s: &DbShape) -> Result<Plan> {
    mock_pir(p)?.plan(s)
}

fn toy_bff(p: &ParamMap) -> Result<ToyBff> {
    // The toy keeps fingerprints of at most 32 bits and long segments, so that its hypergraph peels at the smoke
    // scale (the same choice as the zoo's mock arms).
    let mut toy = ToyBff::new(uint(p, "arity")?, uint(p, "f")?.min(32));
    toy.tau = 64;
    Ok(toy)
}

declare_index_pir! {
    module: mock_decl, ty: MockPir,
    id: "mock", name: "MockPir", maturity: Maturity::InsecureTest, cites: NOCITE,
    summary: "INSECURE exact PIR for smoke tests",
    notes: "Rows carry insecure = true and never reach a paper table.",
    crate_name: TESTKIT,
    caps: [Additive, LinearAnswer], flags: Caps::NONE, serves: ShapeSupport::ALL,
    params: MOCK_PARAMS, plan: mock_plan,
    build: Some(|p| Ok(erase(mock_pir(p)?).additive().linear().finish())),
    ctor: MockPir::new(9),
    conformance: [],
    covered_elsewhere: [
        IndexPir => "keyword-pir-testkit: tests/conformance.rs (index_pir_conformance! on MockPir)",
        Additive => "keyword-pir-testkit: tests/conformance.rs (additive_conformance! on MockPir)",
        LinearAnswer => "keyword-pir-testkit: tests/conformance.rs (linear_answer_conformance! on MockPir)",
    ],
}

declare_adapter! {
    module: toy_bff_decl, ty: ToyBff, shape: Probe,
    id: "toy-bff", name: "ToyBff", maturity: Maturity::InsecureTest, cites: NOCITE,
    summary: "INSECURE toy binary-fuse-like adapter",
    notes: "Stands in for `bff` in the mock recipes.",
    crate_name: TESTKIT,
    caps: [Windowed, SumDecode, Mergeable], flags: AdapterCaps::NONE, lane_twin: None,
    decode: DecodeKind::Sum,
    typical_e: ExpansionInfo { lo: 1.1, hi: 1.7, basis: "toy" },
    pp_r: PpRClass::Seeds, probes: ProbeRule::Param("arity"),
    tau: TauRule::Const(64),
    params: TOY_BFF_PARAMS,
    build: |p| Ok(DynAdapterAny::Probe(
        erase_adapter(toy_bff(p)?).windowed().sum_decode().mergeable().finish(),
    )),
    ctor: ToyBff::new(3, 32),
    conformance: [],
    covered_elsewhere: [
        Windowed => "keyword-pir-testkit: tests/conformance.rs (windowed_conformance! on ToyBff)",
        SumDecode => "keyword-pir-testkit: tests/conformance.rs (adapter_conformance! on ToyBff)",
        Mergeable => "keyword-pir-testkit: tests/conformance.rs (adapter_conformance! on ToyBff)",
    ],
}

declare_adapter! {
    module: toy_lane_decl, ty: ToyRibbonLane, shape: LaneStructure,
    id: "toy-ribbon-lane", name: "ToyRibbonLane", maturity: Maturity::InsecureTest, cites: NOCITE,
    summary: "INSECURE toy lane structure",
    notes: "Stands in for the Ribbon lane structure in the mock recipes.",
    crate_name: TESTKIT,
    caps: [], flags: AdapterCaps::NONE, lane_twin: None,
    decode: DecodeKind::LaneSumPick,
    typical_e: ExpansionInfo { lo: 1.0, hi: 1.1, basis: "toy" },
    pp_r: PpRClass::Seeds, probes: ProbeRule::Fixed(1),
    tau: TauRule::NotWindowed,
    params: TOY_LANE_PARAMS,
    build: |_| Ok(DynAdapterAny::Lane(DynLaneStructure::new(ToyRibbonLane::new()))),
    ctor: ToyRibbonLane::new(),
    conformance: [],
}

/// Add the mock entries.
///
/// # Errors
/// [`keyword_pir_core::Error::InvalidParams`] on a duplicate id.
pub fn register(r: &mut Registry) -> Result<()> {
    mock_decl::register(r)?;
    toy_bff_decl::register(r)?;
    toy_lane_decl::register(r)
}

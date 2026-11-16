//! The registry on MockPir and the testkit toys: the `declare_*!` layers, the matrix excerpt of `docs/compat-matrix.md`
//! and the why-not suggestions. The toys stand in for the v1 plugins under their catalogue ids (`bff`, `ribbon`,
//! `scf`, `pla`); a plain `mock` plays frodo and `mock-lanes` plays simple.
#![allow(clippy::redundant_closure)]
use keyword_pir_compose::{Interleave, LanePlacement, OneLane, Stack, WholeRows};
use keyword_pir_core::*;
use keyword_pir_erased::{DynAdapterAny, DynLaneStructure, DynPir, erase, erase_adapter};
use keyword_pir_registry::*;
use keyword_pir_testkit::toys::{ToyBff, ToyCuckoo, ToyRibbon, ToyRibbonLane, ToyUnitPick};
use keyword_pir_testkit::*;

const NOCITE: &[Cite] = &[];
const TESTKIT: &str = "keyword-pir-testkit";
/// Where the toy types of these declarations run their conformance suites.
const TESTKIT_CONF: &str = "keyword-pir-testkit: tests/conformance.rs";
const COMPOSE: &str = "keyword-pir-compose";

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
const ARITY: &[ParamSpec] = &[int("arity", 3, 2, 8)];
const BETA: &[ParamSpec] = &[int("beta", 32, 1, 512), int("f", 64, 1, 64)];
const EPS: &[ParamSpec] = &[int("eps", 4, 1, 64)];
const NONE: &[ParamSpec] = &[];
const ANYLANE: &[ParamSpec] = &[
    int("eta", 4, 1, 64),
    int("l0", 0, 0, 64),
    ParamSpec {
        name: "rho",
        ty: ParamTy::Str,
        default: ParamDefault::Str("fit_square(0.99)"),
        range: None,
        doc: "rho policy",
        suggest: &[],
    },
];
const HASHLANE: &[ParamSpec] = &[int("lanes", 64, 1, 4096)];
const ROWS: &[ParamSpec] = &[ParamSpec {
    name: "shape",
    ty: ParamTy::Str,
    default: ParamDefault::Str("kpir"),
    range: None,
    doc: "row shape",
    suggest: &[],
}];

fn mock_plan(_: &ParamMap, s: &DbShape) -> Result<Plan> {
    MockPir::new(8).plan(s)
}

// ---- PIRs: layer 1 (bounds), 2 (probe), 3 (conformance hook) ----

declare_index_pir! {
    module: mock_decl, ty: MockPir,
    id: "mock", name: "MockPir (plain, plays frodo)", maturity: Maturity::InsecureTest, cites: NOCITE,
    summary: "insecure exact PIR, one cell per answer", notes: "", crate_name: TESTKIT,
    caps: [Additive, LinearAnswer], flags: Caps::NONE,
    serves: ShapeSupport::TALL.union(ShapeSupport::SQUARE),
    params: NONE, plan: mock_plan,
    build: Some(|_| Ok(erase(MockPir::new(8)).additive().linear().finish())),
    ctor: MockPir::new(8),
    conformance: [index_pir_conformance as mock_index, additive_conformance as mock_additive,
                  linear_answer_conformance as mock_linear],
}

declare_index_pir! {
    module: mock_lanes_decl, ty: MockPir,
    id: "mock-lanes", name: "MockPir (lanes, plays simple)", maturity: Maturity::InsecureTest, cites: NOCITE,
    summary: "insecure exact PIR packing four cells per answer", notes: "", crate_name: TESTKIT,
    caps: [Additive, LinearAnswer], flags: Caps::SAME_SLOT_MERGE,
    serves: ShapeSupport::WIDE.union(ShapeSupport::SQUARE),
    params: NONE, plan: |_, s| MockPir::new(8).with_lanes(4).plan(s),
    build: Some(|_| Ok(erase(MockPir::new(8).with_lanes(4)).additive().linear().finish())),
    ctor: MockPir::new(8).with_lanes(4),
    conformance: [],
    covered_elsewhere: [IndexPir => TESTKIT_CONF, Additive => TESTKIT_CONF, LinearAnswer => TESTKIT_CONF],
}

declare_index_pir! {
    module: mock_index_decl, ty: MockIndexOnly,
    id: "mock-index", name: "MockIndexOnly", maturity: Maturity::InsecureTest, cites: NOCITE,
    summary: "an index PIR with no extra capability", notes: "", crate_name: TESTKIT,
    caps: [], flags: Caps::NONE, serves: ShapeSupport::ALL,
    params: NONE, plan: |_, s| MockIndexOnly::new(8).plan(s),
    build: Some(|_| Ok(erase(MockIndexOnly::new(8)).finish())),
    ctor: MockIndexOnly::new(8),
    conformance: [],
    covered_elsewhere: [IndexPir => TESTKIT_CONF],
}

// ---- leaf adapters ----

declare_adapter! {
    module: bff_decl, ty: ToyBff, shape: Probe,
    id: "bff", name: "ToyBff", maturity: Maturity::Reference, cites: NOCITE,
    summary: "toy binary fuse filter: windowed, key-free merge", notes: "", crate_name: TESTKIT,
    caps: [Windowed, SumDecode, Mergeable], flags: AdapterCaps::NONE, lane_twin: None,
    decode: DecodeKind::Sum,
    typical_e: ExpansionInfo { lo: 1.13, hi: 1.23, basis: "formula" },
    pp_r: PpRClass::Seeds, probes: ProbeRule::Param("arity"),
    tau: TauRule::Formula("4.8*m^0.58", |m| 4.8 * (m as f64).powf(0.58)),
    params: ARITY,
    build: |p| {
        let arity = u32::try_from(p.int("arity").unwrap_or(3)).unwrap_or(3);
        Ok(DynAdapterAny::Probe(
            erase_adapter(ToyBff::new(arity, 32)).windowed().sum_decode().mergeable().finish(),
        ))
    },
    ctor: ToyBff::new(3, 32),
    conformance: [mergeable_conformance as bff_merge],
    covered_elsewhere: [Windowed => TESTKIT_CONF, SumDecode => TESTKIT_CONF],
}

declare_adapter! {
    module: ribbon_decl, ty: ToyRibbon, shape: Probe,
    id: "ribbon", name: "ToyRibbon", maturity: Maturity::Reference, cites: NOCITE,
    summary: "toy ribbon: unit window, key-dependent coefficients", notes: "", crate_name: TESTKIT,
    caps: [Windowed, UnitWindowed, SumDecode], flags: AdapterCaps::NONE, lane_twin: Some("ribbon-lane"),
    decode: DecodeKind::Sum,
    typical_e: ExpansionInfo { lo: 1.03, hi: 1.10, basis: "formula" },
    pp_r: PpRClass::SeedsPlusInts, probes: ProbeRule::Param("beta"),
    tau: TauRule::Const(1),
    params: BETA,
    build: |_| Ok(DynAdapterAny::Probe(
        erase_adapter(ToyRibbon::new(32)).windowed().unit_windowed().sum_decode().finish(),
    )),
    ctor: ToyRibbon::new(32),
    conformance: [],
    covered_elsewhere: [Windowed => TESTKIT_CONF, UnitWindowed => TESTKIT_CONF, SumDecode => TESTKIT_CONF],
}

declare_adapter! {
    module: scf_decl, ty: ToyCuckoo, shape: Probe,
    id: "scf", name: "ToyCuckoo (plays scf)", maturity: Maturity::Reference, cites: NOCITE,
    summary: "toy cuckoo filter: partite, pick decode", notes: "", crate_name: TESTKIT,
    caps: [Partite, PickDecode], flags: AdapterCaps::NONE, lane_twin: None,
    decode: DecodeKind::Pick,
    typical_e: ExpansionInfo { lo: 1.05, hi: 1.05, basis: "formula" },
    pp_r: PpRClass::Seeds, probes: ProbeRule::Param("arity"),
    tau: TauRule::NotWindowed,
    params: ARITY,
    build: |p| {
        let d = u32::try_from(p.int("arity").unwrap_or(3)).unwrap_or(3);
        Ok(DynAdapterAny::Probe(erase_adapter(ToyCuckoo::new(d, 32)).partite().pick_decode().finish()))
    },
    ctor: ToyCuckoo::new(3, 32),
    conformance: [],
    covered_elsewhere: [Partite => TESTKIT_CONF, PickDecode => TESTKIT_CONF],
}

declare_adapter! {
    module: pla_decl, ty: ToyUnitPick, shape: Probe,
    id: "pla", name: "ToyUnitPick (plays pla)", maturity: Maturity::Reference, cites: NOCITE,
    summary: "toy unit-window pick adapter", notes: "", crate_name: TESTKIT,
    caps: [Windowed, UnitWindowed, PickDecode], flags: AdapterCaps::NEEDS_MAP, lane_twin: None,
    decode: DecodeKind::Pick,
    typical_e: ExpansionInfo { lo: 1.0, hi: 1.01, basis: "formula" },
    pp_r: PpRClass::Map { bits_per_key: 2.0 },
    probes: ProbeRule::Formula("2*eps+3", |p| u32::try_from(2 * p.int("eps").unwrap_or(4) + 3).unwrap_or(0)),
    tau: TauRule::Const(1),
    params: EPS,
    build: |p| {
        let eps = u32::try_from(p.int("eps").unwrap_or(4)).unwrap_or(4);
        Ok(DynAdapterAny::Probe(
            erase_adapter(ToyUnitPick::new(eps, 32)).windowed().unit_windowed().pick_decode().finish(),
        ))
    },
    ctor: ToyUnitPick::new(4, 32),
    conformance: [],
    covered_elsewhere: [Windowed => TESTKIT_CONF, UnitWindowed => TESTKIT_CONF, PickDecode => TESTKIT_CONF],
}

declare_adapter! {
    module: ribbon_lane_decl, ty: ToyRibbonLane, shape: LaneStructure,
    id: "ribbon-lane", name: "ToyRibbonLane", maturity: Maturity::Reference, cites: NOCITE,
    summary: "toy ribbon as a lane structure", notes: "", crate_name: TESTKIT,
    caps: [], flags: AdapterCaps::NONE, lane_twin: None,
    decode: DecodeKind::LaneSumPick,
    typical_e: ExpansionInfo { lo: 1.01, hi: 1.02, basis: "measured, 4+ lanes" },
    pp_r: PpRClass::Seeds, probes: ProbeRule::Fixed(1),
    tau: TauRule::NotWindowed,
    params: BETA,
    build: |_| Ok(DynAdapterAny::Lane(DynLaneStructure::new(ToyRibbonLane::new()))),
    ctor: ToyRibbonLane::new(),
    conformance: [],
}

// ---- compilers: layer 1 on witness pairs, layer 2 = the functor rule ----

declare_compiler! {
    module: interleave_decl,
    id: "interleave", name: "Interleave", maturity: Maturity::Reference, cites: NOCITE,
    summary: "makes a windowed adapter d-partite", notes: "", crate_name: COMPOSE,
    input: Probe, output: Probe,
    requires: [Windowed], provides: [Partite], preserves: [PickDecode, SumDecode, Mergeable],
    predicates: &[], params: NONE,
    refine: |_, d| d.tau = None,
    witnesses: [ToyBff => Interleave<ToyBff>, ToyRibbon => Interleave<ToyRibbon>, ToyUnitPick => Interleave<ToyUnitPick>],
}

declare_compiler! {
    module: stack_decl,
    id: "stack", name: "Stack", maturity: Maturity::Reference, cites: NOCITE,
    summary: "one part", notes: "", crate_name: COMPOSE,
    input: Probe, output: Probe,
    requires: [], provides: [], preserves: [PickDecode, SumDecode, Mergeable],
    predicates: &[], params: NONE,
    refine: |_, d| d.tau = None,
    witnesses: [ToyBff => Stack<ToyBff>, ToyCuckoo => Stack<ToyCuckoo>],
}

declare_compiler! {
    module: onelane_decl,
    id: "onelane", name: "OneLane", maturity: Maturity::Reference, cites: NOCITE,
    summary: "one lane", notes: "", crate_name: COMPOSE,
    input: Probe, output: Linear,
    requires: [SumDecode], provides: [], preserves: [],
    predicates: &[], params: NONE,
    refine: |_, d| d.hint = Some(ShapeHint::Tall),
    witnesses: [ToyBff => OneLane<ToyBff>, ToyRibbon => OneLane<ToyRibbon>],
}

declare_compiler! {
    module: wholerows_decl,
    id: "wholerows", name: "WholeRows", maturity: Maturity::Reference, cites: NOCITE,
    summary: "whole rows of a unit window", notes: "", crate_name: COMPOSE,
    input: Probe, output: Linear,
    requires: [Windowed, UnitWindowed], provides: [], preserves: [],
    predicates: &[Predicate::UnitTau], params: ROWS,
    refine: |p, d| d.hint = Some(if p.str("shape") == Some("kpir") { ShapeHint::Wide } else { ShapeHint::Square }),
    witnesses: [ToyUnitPick => WholeRows<ToyUnitPick>, ToyRibbon => WholeRows<ToyRibbon>],
}

declare_compiler! {
    module: anylane_decl,
    id: "anylane", name: "AnyLane", maturity: Maturity::Reference, cites: NOCITE,
    summary: "any-lane placement", notes: "", crate_name: COMPOSE,
    input: LaneStructure, output: Linear,
    requires: [], provides: [], preserves: [],
    predicates: &[], params: ANYLANE,
    refine: |_, d| d.hint = Some(ShapeHint::Square),
    witnesses: [ToyRibbonLane => LanePlacement<ToyRibbonLane>],
}

declare_compiler! {
    module: hashlane_decl,
    id: "hashlane", name: "HashLane", maturity: Maturity::Reference, cites: NOCITE,
    summary: "hash-lane placement", notes: "", crate_name: COMPOSE,
    input: LaneStructure, output: Linear,
    requires: [], provides: [], preserves: [],
    predicates: &[], params: HASHLANE,
    refine: |_, d| d.hint = Some(ShapeHint::Square),
    witnesses: [ToyRibbonLane => LanePlacement<ToyRibbonLane>],
}

fn registry() -> Registry {
    let mut r = Registry::new();
    mock_decl::register(&mut r).unwrap();
    mock_lanes_decl::register(&mut r).unwrap();
    mock_index_decl::register(&mut r).unwrap();
    bff_decl::register(&mut r).unwrap();
    ribbon_decl::register(&mut r).unwrap();
    scf_decl::register(&mut r).unwrap();
    pla_decl::register(&mut r).unwrap();
    ribbon_lane_decl::register(&mut r).unwrap();
    interleave_decl::register(&mut r).unwrap();
    stack_decl::register(&mut r).unwrap();
    onelane_decl::register(&mut r).unwrap();
    wholerows_decl::register(&mut r).unwrap();
    anylane_decl::register(&mut r).unwrap();
    hashlane_decl::register(&mut r).unwrap();
    for c in standard_constructions() {
        r.register_construction(c).unwrap();
    }
    use ConstructionKind::*;
    for (recipe, k, pir, e) in [
        ("kpir-kvs", Generic, "mock", "bff{arity=3}"),
        ("kpir-kvs-s", Generic, "mock-lanes", "bff{arity=3}"),
        ("risepir", Partite, "mock", "scf{arity=4}"),
        ("risepir-s", Partite, "mock-lanes", "scf{arity=4}"),
        ("ibff", Partite, "mock", "interleave(bff{arity=3})"),
        ("ibff-s", Partite, "mock-lanes", "interleave(bff{arity=3})"),
        (
            "ibff-hom-f",
            Homomorphic,
            "mock",
            "interleave(bff{arity=3})",
        ),
        ("chalamet-layout-f", Linear, "mock", "onelane(bff{arity=3})"),
        (
            "kpir-index-s",
            Linear,
            "mock-lanes",
            "wholerows{shape=kpir}(pla{eps=4})",
        ),
        (
            "lanepir-f",
            Linear,
            "mock",
            "anylane{eta=4,l0=0}(ribbon{beta=128})",
        ),
        (
            "lanepir-s",
            Linear,
            "mock-lanes",
            "anylane{eta=4,l0=0}(ribbon{beta=128})",
        ),
        (
            "lanepir-f-full",
            Linear,
            "mock",
            "anylane{eta=4,l0=0,rho=fit_square(0.99)}(ribbon{beta=128,f=64})",
        ),
        (
            "lanepir-s-full",
            Linear,
            "mock-lanes",
            "anylane{eta=4,l0=0,rho=fit_square(0.99)}(ribbon{beta=128,f=64})",
        ),
        (
            "hashlane-ribbon-f",
            Linear,
            "mock",
            "hashlane{lanes=64}(ribbon{beta=128})",
        ),
        (
            "hashlane-ribbon-s",
            Linear,
            "mock-lanes",
            "hashlane{lanes=64}(ribbon{beta=128})",
        ),
    ] {
        r.register_zoo(recipe, k, pir, e).unwrap();
    }
    r
}

fn leaf(id: &str, k: &str, v: i64) -> AdapterExpr {
    AdapterExpr::leaf(id, ParamMap::new().with(k, v))
}

fn rows() -> Vec<(&'static str, AdapterExpr)> {
    let bff = leaf("bff", "arity", 3);
    vec![
        ("bff{arity=3}", bff.clone()),
        ("scf{arity=4}", leaf("scf", "arity", 4)),
        (
            "interleave(bff{arity=3})",
            bff.clone().wrap("interleave", ParamMap::new()),
        ),
        (
            "interleave(ribbon{beta=32})",
            leaf("ribbon", "beta", 32).wrap("interleave", ParamMap::new()),
        ),
        (
            "onelane(bff{arity=3})",
            bff.wrap("onelane", ParamMap::new()),
        ),
        (
            "wholerows{shape=kpir}(pla{eps=4})",
            leaf("pla", "eps", 4).wrap("wholerows", ParamMap::new().with("shape", "kpir")),
        ),
        (
            "anylane{eta=4,l0=0}(ribbon{beta=128})",
            leaf("ribbon", "beta", 128)
                .wrap("anylane", ParamMap::new().with("eta", 4).with("l0", 0)),
        ),
        (
            "hashlane{lanes=64}(ribbon{beta=128})",
            leaf("ribbon", "beta", 128).wrap("hashlane", ParamMap::new().with("lanes", 64)),
        ),
    ]
}

/// The columns of the matrix: generic F/S, partite F/S, homomorphic F, homomorphic S, linear F, linear S.
const COLS: [(ConstructionKind, &str); 8] = [
    (ConstructionKind::Generic, "mock"),
    (ConstructionKind::Generic, "mock-lanes"),
    (ConstructionKind::Partite, "mock"),
    (ConstructionKind::Partite, "mock-lanes"),
    (ConstructionKind::Homomorphic, "mock"),
    (ConstructionKind::Homomorphic, "mock-lanes"),
    (ConstructionKind::Linear, "mock"),
    (ConstructionKind::Linear, "mock-lanes"),
];

#[test]
fn matrix_excerpt_of_section_1_4() {
    let r = registry();
    let want: [[&str; 8]; 8] = [
        // generic F, S | partite F, S | hom F, hom S | linear F, S
        [
            "ok",
            "ok",
            "no E-PARTITE-NEEDED",
            "no E-PARTITE-NEEDED",
            "no E-PARTITE-NEEDED",
            "no E-PARTITE-NEEDED",
            "no E-LINEAR-NEEDED",
            "no E-LINEAR-NEEDED",
        ],
        [
            "ok*",
            "ok*",
            "ok",
            "ok",
            "no E-MERGE-PICK",
            "no E-MERGE-PICK",
            "no E-LINEAR-NEEDED",
            "no E-LINEAR-NEEDED",
        ],
        [
            "ok*",
            "ok*",
            "ok",
            "ok",
            "ok",
            "no E-ALIGN",
            "no E-LINEAR-NEEDED",
            "no E-LINEAR-NEEDED",
        ],
        [
            "ok*",
            "ok*",
            "ok*",
            "ok*",
            "no E-MERGE-COEF",
            "no E-MERGE-COEF",
            "no E-LINEAR-NEEDED",
            "no E-LINEAR-NEEDED",
        ],
        [
            "no E-PROBE-NEEDED",
            "no E-PROBE-NEEDED",
            "no E-PROBE-NEEDED",
            "no E-PROBE-NEEDED",
            "no E-PROBE-NEEDED",
            "no E-PROBE-NEEDED",
            "ok",
            "cond E-SHAPE",
        ],
        [
            "no E-PROBE-NEEDED",
            "no E-PROBE-NEEDED",
            "no E-PROBE-NEEDED",
            "no E-PROBE-NEEDED",
            "no E-PROBE-NEEDED",
            "no E-PROBE-NEEDED",
            "cond E-SHAPE",
            "ok",
        ],
        [
            "no E-PROBE-NEEDED",
            "no E-PROBE-NEEDED",
            "no E-PROBE-NEEDED",
            "no E-PROBE-NEEDED",
            "no E-PROBE-NEEDED",
            "no E-PROBE-NEEDED",
            "ok",
            "ok",
        ],
        [
            "no E-PROBE-NEEDED",
            "no E-PROBE-NEEDED",
            "no E-PROBE-NEEDED",
            "no E-PROBE-NEEDED",
            "no E-PROBE-NEEDED",
            "no E-PROBE-NEEDED",
            "ok",
            "ok",
        ],
    ];
    // the rows 3 (ibff-hom-f is F only) and the `d` facts of the leaves
    for ((spelling, expr), want_row) in rows().iter().zip(want) {
        assert_eq!(&expr.to_string(), spelling);
        for ((kind, pir), want_cell) in COLS.iter().zip(want_row) {
            let v = r.evaluate(*kind, pir, expr, 1_000_000).unwrap();
            assert_eq!(v.to_string(), want_cell, "{kind:?} x {pir} x {spelling}");
            assert_eq!(v.is_valid(), !want_cell.starts_with("no"));
        }
    }
    // ok cells carry their recipe
    let v = r
        .evaluate(
            ConstructionKind::Homomorphic,
            "mock",
            &rows()[2].1,
            1_000_000,
        )
        .unwrap();
    assert_eq!(v.recipe.as_deref(), Some("ibff-hom-f"));
}

#[test]
fn error_texts_and_the_golden_align_text() {
    let r = registry();
    let ibff = &rows()[2].1;
    let v = r
        .evaluate(ConstructionKind::Homomorphic, "mock-lanes", ibff, 1_000_000)
        .unwrap();
    assert_eq!((v.cell, v.code), (Cell::No, Some(Code::Align)));
    assert_eq!(
        v.detail, MISALIGNED_TEXT,
        "E-ALIGN is the text of Error::Misaligned"
    );
    assert_eq!(Code::Align.as_str(), "E-ALIGN");
    // the compiler-level codes: wholerows needs tau = 1, onelane needs a sum decode, interleave needs a window
    let wr = leaf("bff", "arity", 3).wrap("wholerows", ParamMap::new());
    let v = r
        .evaluate(ConstructionKind::Linear, "mock", &wr, 1_000_000)
        .unwrap();
    assert_eq!(v.code, Some(Code::Tau));
    let ol = leaf("scf", "arity", 4).wrap("onelane", ParamMap::new());
    assert_eq!(
        r.evaluate(ConstructionKind::Linear, "mock", &ol, 1_000_000)
            .unwrap()
            .code,
        Some(Code::SumDecode)
    );
    let il = leaf("scf", "arity", 4).wrap("interleave", ParamMap::new());
    assert_eq!(
        r.evaluate(ConstructionKind::Partite, "mock", &il, 1_000_000)
            .unwrap()
            .code,
        Some(Code::Tau)
    );
    // E-PROBE-NEEDED names what needs a probe adapter and what it got
    let lanes = leaf("ribbon", "beta", 128).wrap("anylane", ParamMap::new());
    let v = r
        .evaluate(ConstructionKind::Generic, "mock", &lanes, 1_000_000)
        .unwrap();
    assert_eq!(v.code, Some(Code::ProbeNeeded));
    assert!(
        v.detail
            .starts_with("the `generic` construction needs a probe adapter;")
            && v.detail.ends_with("is a linear adapter"),
        "{}",
        v.detail
    );
    let under_compiler = lanes.clone().wrap("interleave", ParamMap::new());
    let v = r
        .evaluate(
            ConstructionKind::Partite,
            "mock",
            &under_compiler,
            1_000_000,
        )
        .unwrap();
    assert_eq!(v.code, Some(Code::ProbeNeeded));
    assert!(
        v.detail.starts_with("`interleave` needs a probe adapter;")
            && v.detail.ends_with("is a linear adapter"),
        "{}",
        v.detail
    );
    let lane_leaf = leaf("ribbon-lane", "beta", 128).wrap("interleave", ParamMap::new());
    let v = r
        .evaluate(ConstructionKind::Partite, "mock", &lane_leaf, 1_000_000)
        .unwrap();
    assert_eq!(v.code, Some(Code::ProbeNeeded));
    assert!(v.detail.ends_with("is a lane structure"), "{}", v.detail);
    // one rule for the merge codes: pick decode is E-MERGE-PICK, any other decode E-MERGE-COEF
    assert_eq!(code_for_missing("mergeable", true), Code::MergePick);
    assert_eq!(code_for_missing("mergeable", false), Code::MergeCoef);
    assert_eq!(code_for_missing("sum-decode", true), Code::SumDecode);
    // a PIR without the capability
    let hom = r
        .evaluate(ConstructionKind::Homomorphic, "mock-index", ibff, 1_000_000)
        .unwrap();
    assert_eq!(hom.code, Some(Code::AdditiveNeeded));
    let lin = r
        .evaluate(
            ConstructionKind::Linear,
            "mock-index",
            &rows()[6].1,
            1_000_000,
        )
        .unwrap();
    assert_eq!(lin.code, Some(Code::Unservable));
    // the other side of the same adapters on a plain index PIR
    assert_eq!(
        r.evaluate(ConstructionKind::Partite, "mock-index", ibff, 1_000_000)
            .unwrap()
            .cell,
        Cell::OkStar
    );
    // unknown ids are errors, not verdicts
    assert!(
        r.evaluate(ConstructionKind::Generic, "nope", ibff, 1)
            .is_err()
    );
    assert!(
        r.evaluate(
            ConstructionKind::Generic,
            "mock",
            &AdapterExpr::leaf("nope", ParamMap::new()),
            1
        )
        .is_err()
    );
    assert!(
        r.evaluate(
            ConstructionKind::Generic,
            "mock",
            &leaf("bff", "arity", 99),
            1
        )
        .is_err(),
        "out-of-range parameter"
    );
}

#[test]
fn facts_fold_through_the_functors() {
    let r = registry();
    let m = 1_000_000;
    let d = r.resolve(&rows()[2].1, m).unwrap().unwrap();
    assert_eq!((d.shape, d.d, d.tau), (AdapterShape::Probe, Some(3), None));
    assert_eq!(d.caps.names(), ["partite", "sum-decode", "mergeable"]);
    let bff = r.resolve(&leaf("bff", "arity", 3), m).unwrap().unwrap();
    assert!((bff.tau.unwrap() - 4.8 * (m as f64).powf(0.58)).abs() < 1e-6);
    let pla = r.resolve(&leaf("pla", "eps", 4), m).unwrap().unwrap();
    assert_eq!((pla.d, pla.tau), (Some(11), Some(1.0)));
    assert!(
        pla.caps.contains(AdapterCaps::NEEDS_MAP),
        "NeedsMap is metadata the matrix carries"
    );
    let w = r.resolve(&rows()[5].1, m).unwrap().unwrap();
    assert_eq!(
        (w.shape, w.hint),
        (AdapterShape::Linear, Some(ShapeHint::Wide))
    );
    // the functor rule on the signature itself
    let il = r.compiler("interleave").unwrap().sig;
    assert_eq!(
        il.out_caps(AdapterCaps::WINDOWED | AdapterCaps::SUM_DECODE),
        AdapterCaps::PARTITE | AdapterCaps::SUM_DECODE
    );
}

#[test]
fn why_not_suggestions() {
    let r = registry();
    let m = 1_000_000;
    // linear x simple x bff: nothing is valid on the asked cell; onelane(bff) runs (cond E-SHAPE)
    let bff = rows()[0].1.clone();
    let w = r
        .why_not(ConstructionKind::Linear, "mock-lanes", &bff, m, 10)
        .unwrap();
    assert_eq!(w.verdict.code, Some(Code::LinearNeeded));
    let onelane = w
        .suggestions
        .iter()
        .find(|s| matches!(&s.edit, Edit::Adapter(e) if e.to_string() == "onelane(bff{arity=3})"))
        .expect("onelane(bff) is suggested");
    assert_eq!(onelane.verdict.code, Some(Code::Shape));
    assert_eq!(onelane.distance, 1);
    assert!(
        w.suggestions
            .iter()
            .any(|s| s.edit == Edit::Construction(ConstructionKind::Generic))
    );
    assert!(w.suggestions.iter().all(|s| s.verdict.is_valid()));
    // ranked by distance, then cost
    for pair in w.suggestions.windows(2) {
        assert!(
            (pair[0].distance, pair[0].cost) <= (pair[1].distance, pair[1].cost),
            "{pair:?}"
        );
    }
    // a swap of the leaf under the same compilers: wholerows(bff) -> wholerows(pla)
    let wr = bff
        .clone()
        .wrap("wholerows", ParamMap::new().with("shape", "kpir"));
    let w = r
        .why_not(ConstructionKind::Linear, "mock-lanes", &wr, m, 10)
        .unwrap();
    assert_eq!(w.verdict.code, Some(Code::Tau));
    assert!(w.suggestions.iter().any(
        |s| matches!(&s.edit, Edit::Adapter(e) if e.to_string() == "wholerows{shape=kpir}(pla{eps=4})")
    ));
    // homomorphic x simple x interleave(bff): E-ALIGN, and the cure is another PIR
    let ibff = rows()[2].1.clone();
    let w = r
        .why_not(ConstructionKind::Homomorphic, "mock-lanes", &ibff, m, 10)
        .unwrap();
    assert_eq!(w.verdict.code, Some(Code::Align));
    assert!(
        w.suggestions
            .iter()
            .any(|s| s.edit == Edit::Pir("mock".into()) && s.verdict.cell == Cell::Ok)
    );
    // a valid triple has no suggestions
    assert!(
        r.why_not(ConstructionKind::Homomorphic, "mock", &ibff, m, 10)
            .unwrap()
            .suggestions
            .is_empty()
    );
    // limit
    assert!(
        r.why_not(ConstructionKind::Linear, "mock-lanes", &bff, m, 1)
            .unwrap()
            .suggestions
            .len()
            <= 1
    );
}

#[test]
fn registry_rejects_duplicates_and_sorts_listings() {
    let mut r = registry();
    assert!(mock_decl::register(&mut r).is_err());
    assert!(bff_decl::register(&mut r).is_err());
    assert!(stack_decl::register(&mut r).is_err());
    assert!(
        r.register_construction(standard_constructions()[0])
            .is_err()
    );
    // an adapter and a compiler cannot share an id
    let mut clash = bff_decl::entry();
    clash.meta.id = "interleave";
    assert!(r.register_adapter(clash).is_err());
    let ids: Vec<_> = r.adapters().iter().map(|e| e.meta.id).collect();
    assert_eq!(ids, ["bff", "pla", "ribbon", "ribbon-lane", "scf"]);
    assert_eq!(r.pirs().len(), 3);
    assert_eq!(r.compilers().len(), 6);
    assert_eq!(r.constructions().len(), 4);
    assert_eq!(r.pir("mock").unwrap().meta.maturity, Maturity::InsecureTest);
    assert!(r.zoo().iter().any(|z| z.recipe == "lanepir-f"));
}

/// `register_zoo` checks what it is given, like every other `register_*`.
#[test]
fn register_zoo_rejects_an_unknown_pir_an_empty_expression_and_a_duplicate() {
    let mut r = registry();
    let n = r.zoo().len();
    assert!(
        r.register_zoo(
            "x",
            ConstructionKind::Linear,
            "nope",
            "anylane{eta=4,l0=0}(ribbon{beta=128})"
        )
        .is_err()
    );
    assert!(
        r.register_zoo("x", ConstructionKind::Linear, "mock", " ")
            .is_err()
    );
    // the triple that "lanepir-f-full" registered already
    let dup = "anylane{eta=4,l0=0,rho=fit_square(0.99)}(ribbon{beta=128,f=64})";
    assert!(
        r.register_zoo("again", ConstructionKind::Linear, "mock", dup)
            .is_err()
    );
    assert_eq!(r.zoo().len(), n, "a refused triple is not added");
    r.register_zoo("new", ConstructionKind::Linear, "mock", "bff{arity=3}")
        .unwrap();
    assert_eq!(r.zoo().len(), n + 1);
}

#[test]
fn params_validate_and_default() {
    let p = ParamMap::new().with("arity", 4).resolve(ARITY).unwrap();
    assert_eq!(p.int("arity"), Some(4));
    assert_eq!(ParamMap::defaults(ARITY).unwrap().int("arity"), Some(3));
    assert!(ParamMap::new().with("arity", 99).resolve(ARITY).is_err());
    assert!(ParamMap::new().with("arity", "x").resolve(ARITY).is_err());
    assert!(ParamMap::new().with("nope", 1).resolve(ARITY).is_err());
    let required = [ParamSpec {
        name: "n",
        ty: ParamTy::Int,
        default: ParamDefault::Required,
        range: None,
        doc: "",
        suggest: &[],
    }];
    assert!(ParamMap::new().resolve(&required).is_err());
    assert!(ParamMap::defaults(&required).is_none());
    // a required parameter without suggestions: no map; with suggestions: one map per value
    assert!(ParamMap::suggestions(&required).is_empty());
    let suggested = [ParamSpec {
        suggest: &[ParamChoice::Int(4), ParamChoice::Int(66)],
        ..required[0]
    }];
    let maps = ParamMap::suggestions(&suggested);
    assert_eq!(
        maps.iter().map(|m| m.int("n")).collect::<Vec<_>>(),
        [Some(4), Some(66)]
    );
    // nothing required: one empty map (the evaluation fills the defaults, the spelling stays short)
    assert_eq!(ParamMap::suggestions(ARITY), [ParamMap::new()]);
    assert_eq!(
        ParamMap::new().with("b", 2).with("a", 1).to_string(),
        "a=1,b=2"
    );
}

#[test]
fn built_objects_match_the_declarations() {
    let r = registry();
    for e in r.pirs() {
        if let Some(build) = e.build {
            let d: DynPir = build(&ParamMap::new()).unwrap();
            assert_eq!(d.info().caps, e.caps, "{}", e.meta.id);
        }
    }
    for e in r.adapters() {
        let p = ParamMap::defaults(e.params).unwrap();
        match (e.shape, (e.build)(&p).unwrap()) {
            (AdapterShape::Probe, DynAdapterAny::Probe(a)) => {
                assert_eq!(
                    a.caps().difference(AdapterCaps::NEEDS_MAP),
                    e.caps.difference(AdapterCaps::NEEDS_MAP)
                );
            }
            (AdapterShape::LaneStructure, DynAdapterAny::Lane(_))
            | (AdapterShape::Linear, DynAdapterAny::Linear(_)) => {}
            (s, _) => panic!("{}: shape {s:?} does not match the built object", e.meta.id),
        }
    }
    // PIR plan with default parameters
    let e = r.pir("mock").unwrap();
    let shape = DbShape {
        cells: 64,
        width: 2,
        space: PlainSpace::pow2(8).unwrap(),
    };
    assert!((e.plan)(&ParamMap::new(), &shape).is_ok());
}

#[test]
fn layer_two_catches_under_and_over_claims() {
    use keyword_pir_registry::check::*;
    // honest declarations agree
    assert!(
        pir_caps_agree(
            "mock",
            Caps::ADDITIVE | Caps::LINEAR_ANSWER,
            probe_pir_caps!(MockPir)
        )
        .is_ok()
    );
    assert!(pir_caps_agree("mock-index", Caps::NONE, probe_pir_caps!(MockIndexOnly)).is_ok());
    // under-claim: MockPir is additive and linear, the declaration says nothing
    let e = pir_caps_agree("mock", Caps::NONE, probe_pir_caps!(MockPir))
        .unwrap_err()
        .to_string();
    assert!(e.contains("under-claims"), "{e}");
    // over-claim (the macro would not compile it; the function sees it at run time)
    let e = pir_caps_agree("mock-index", Caps::ADDITIVE, probe_pir_caps!(MockIndexOnly))
        .unwrap_err()
        .to_string();
    assert!(e.contains("over-claims"), "{e}");
    // adapters
    let probed = probe_adapter_caps!(ToyBff);
    assert_eq!(probed.names(), ["windowed", "sum-decode", "mergeable"]);
    assert!(adapter_caps_agree("bff", probed | AdapterCaps::NEEDS_MAP, probed).is_ok());
    let e = adapter_caps_agree("bff", AdapterCaps::WINDOWED, probed)
        .unwrap_err()
        .to_string();
    assert!(e.contains("under-claims") && e.contains("mergeable"), "{e}");
    let e = adapter_caps_agree("bff", probed | AdapterCaps::PARTITE, probed)
        .unwrap_err()
        .to_string();
    assert!(e.contains("over-claims") && e.contains("partite"), "{e}");
    // compilers: a signature that forgets what Interleave preserves, or claims Windowed on its output
    let good = interleave_decl::entry().sig;
    let (i, o) = (
        (probe_adapter_shape!(ToyBff), probe_adapter_caps!(ToyBff)),
        (
            probe_adapter_shape!(Interleave<ToyBff>),
            probe_adapter_caps!(Interleave<ToyBff>),
        ),
    );
    assert!(compiler_agrees("interleave", &good, i, o).is_ok());
    let forgets = CompilerSig {
        preserves: AdapterCaps::SUM_DECODE,
        ..good
    };
    assert!(compiler_agrees("interleave", &forgets, i, o).is_err());
    let claims = CompilerSig {
        preserves: good.preserves | AdapterCaps::WINDOWED,
        ..good
    };
    assert!(compiler_agrees("interleave", &claims, i, o).is_err());
    let wrong_shape = CompilerSig {
        output: AdapterShape::Linear,
        ..good
    };
    let e = compiler_agrees("interleave", &wrong_shape, i, o).unwrap_err();
    assert!(
        matches!(
            e,
            CheckError::Shape {
                side: Side::Output,
                ..
            }
        ),
        "{e}"
    );
    assert!(
        e.to_string()
            .starts_with("interleave: the witness output has shape")
    );
}

#[test]
fn lane_twin_resolution_d99() {
    let r = registry();
    let m = 1_000_000;
    // `ribbon` under a lane-input compiler is the lane structure; the spelling stays `ribbon{..}`
    let full = AdapterExpr::leaf("ribbon", ParamMap::new().with("beta", 128).with("f", 64)).wrap(
        "anylane",
        ParamMap::new()
            .with("eta", 4)
            .with("l0", 0)
            .with("rho", "fit_square(0.99)"),
    );
    assert_eq!(
        full.to_string(),
        "anylane{eta=4,l0=0,rho=fit_square(0.99)}(ribbon{beta=128,f=64})"
    );
    let d = r.resolve(&full, m).unwrap().unwrap();
    assert_eq!(d.shape, AdapterShape::Linear);
    assert_eq!(d.root, "ribbon");
    for pir in ["mock", "mock-lanes"] {
        let v = r.evaluate(ConstructionKind::Linear, pir, &full, m).unwrap();
        assert_eq!(v.cell, Cell::Ok, "{pir}: {v}");
    }
    // written explicitly, the lane entry works too
    let explicit =
        leaf("ribbon-lane", "beta", 128).wrap("hashlane", ParamMap::new().with("lanes", 64));
    assert!(
        r.evaluate(ConstructionKind::Linear, "mock", &explicit, m)
            .unwrap()
            .is_valid()
    );
    // everywhere else `ribbon` stays the probe adapter
    let il = leaf("ribbon", "beta", 32).wrap("interleave", ParamMap::new());
    assert_eq!(
        r.resolve(&il, m).unwrap().unwrap().shape,
        AdapterShape::Probe
    );
    for pir in ["mock", "mock-lanes"] {
        let v = r
            .evaluate(ConstructionKind::Homomorphic, pir, &il, m)
            .unwrap();
        assert_eq!(v.code, Some(Code::MergeCoef), "{pir}");
    }
    // bff has no lane twin: a clear `no`
    let bad = leaf("bff", "arity", 3).wrap("anylane", ParamMap::new());
    let v = r
        .evaluate(ConstructionKind::Linear, "mock", &bad, m)
        .unwrap();
    assert_eq!(v.cell, Cell::No);
    assert!(
        v.detail.contains("no lane twin") && v.detail.contains("anylane"),
        "{}",
        v.detail
    );
}

//! The compilers of the catalogue as functors on adapter descriptions (`07` section 1.3). Each declaration lists
//! witness pairs (the compiler applied to a concrete adapter); the declared signature must equal what the type
//! system and the autoref probe say about every pair.
use keyword_pir_bff::Bff;
use keyword_pir_bins::HashBins;
use keyword_pir_compose::{Interleave, LanePlacement, OneLane, Stack, WholeRows};
use keyword_pir_core::Result;
use keyword_pir_mphf::Mphf;
use keyword_pir_pla::Pla;
use keyword_pir_registry::{
    Cite, Maturity, ParamChoice, ParamDefault, ParamSpec, ParamTy, Predicate, Registry, ShapeHint,
    declare_compiler,
};
use keyword_pir_ribbon::{Ribbon, RibbonLanes};
use keyword_pir_scf::Scf;

const NOCITE: &[Cite] = &[];
const COMPOSE: &str = "keyword-pir-compose";
const NONE: &[ParamSpec] = &[];

const ANYLANE: &[ParamSpec] = &[
    ParamSpec {
        name: "eta",
        ty: ParamTy::Int,
        default: ParamDefault::Int(4),
        range: Some((1, 4096)),
        doc: "lanes offered a key before a new lane opens",
        suggest: &[],
    },
    ParamSpec {
        name: "l0",
        ty: ParamTy::Int,
        default: ParamDefault::Int(0),
        range: Some((0, 4096)),
        doc: "initial lanes (0 grows the lanes as keys arrive); omitted in a recipe or on the command line it is `auto`: 0 for simple, 4 for frodo",
        suggest: &[],
    },
    ParamSpec {
        name: "rho",
        ty: ParamTy::Str,
        default: ParamDefault::Str("fit_square(0.99)"),
        range: None,
        doc: "row policy: fit_square(fill), target_load(load,step,max_retries) or explicit(rho); omitted in a recipe or on the command line it is `auto`: fit_square(0.99) for simple, target_load(0.99,0.0025,8) for frodo",
        suggest: &[],
    },
];
const HASHLANE: &[ParamSpec] = &[ParamSpec {
    name: "lanes",
    ty: ParamTy::Int,
    default: ParamDefault::Required,
    range: Some((1, 1 << 20)),
    doc: "number of lanes L; the lane is a public hash of the key",
    suggest: &[ParamChoice::Int(4), ParamChoice::Int(66)],
}];
const FIRSTFIT: &[ParamSpec] = &[ParamSpec {
    name: "cap",
    ty: ParamTy::Int,
    default: ParamDefault::Int(0),
    range: Some((0, 1 << 20)),
    doc: "largest number of lanes; 0 is no cap",
    suggest: &[],
}];
const WHOLEROWS: &[ParamSpec] = &[
    ParamSpec {
        name: "shape",
        ty: ParamTy::Str,
        default: ParamDefault::Required,
        range: None,
        doc: "kpir (KPIR-index's rows) or tight",
        suggest: &[ParamChoice::Str("kpir"), ParamChoice::Str("tight")],
    },
    ParamSpec {
        name: "slack",
        ty: ParamTy::Int,
        default: ParamDefault::Int(-1),
        range: Some((-1, 64)),
        doc: "repeat beyond d-1; -1 is derived from the shape (1 for kpir, 0 for tight, D46)",
        suggest: &[],
    },
];

declare_compiler! {
    module: interleave_decl,
    id: "interleave", name: "Interleave", maturity: Maturity::Reference, cites: NOCITE,
    summary: "interleaved partitioning: a windowed adapter becomes d-partite (Fig. 4, Prop. 1)",
    notes: "Keeps the decode kind; the result is no longer windowed.",
    crate_name: COMPOSE,
    input: Probe, output: Probe,
    requires: [Windowed], provides: [Partite], preserves: [PickDecode, SumDecode, Mergeable],
    predicates: &[], params: NONE,
    refine: |_, d| d.tau = None,
    witnesses: [Bff => Interleave<Bff>, Ribbon<u128> => Interleave<Ribbon<u128>>, Pla => Interleave<Pla>,
                HashBins => Interleave<HashBins>, Mphf => Interleave<Mphf>],
}

declare_compiler! {
    module: stack_decl,
    id: "stack", name: "Stack", maturity: Maturity::Reference, cites: NOCITE,
    summary: "one part: the relaxed database stays a single array",
    notes: "Keeps the decode kind; drops the partite property.",
    crate_name: COMPOSE,
    input: Probe, output: Probe,
    requires: [], provides: [], preserves: [PickDecode, SumDecode, Mergeable],
    predicates: &[], params: NONE,
    refine: |_, d| d.tau = None,
    witnesses: [Bff => Stack<Bff>, Ribbon<u128> => Stack<Ribbon<u128>>, Scf => Stack<Scf>, Pla => Stack<Pla>,
                HashBins => Stack<HashBins>],
}

declare_compiler! {
    module: onelane_decl,
    id: "onelane", name: "OneLane", maturity: Maturity::Reference, cites: NOCITE,
    summary: "a sum-decode adapter as a linear adapter with one lane (ChalametPIR's layout)",
    notes: "The matrix is tall (rho = N): it runs on SimplePIR but loses the square shape.",
    crate_name: COMPOSE,
    input: Probe, output: Linear,
    requires: [SumDecode], provides: [], preserves: [],
    predicates: &[], params: NONE,
    refine: |_, d| { d.tau = None; d.hint = Some(ShapeHint::Tall); },
    witnesses: [Bff => OneLane<Bff>, Ribbon<u128> => OneLane<Ribbon<u128>>, HashBins => OneLane<HashBins>,
                Mphf => OneLane<Mphf>],
}

declare_compiler! {
    module: wholerows_decl,
    id: "wholerows", name: "WholeRows", maturity: Maturity::Reference, cites: NOCITE,
    summary: "whole matrix rows of a unit-window adapter (KPIR-index's layout)",
    notes: "Needs tau = 1. With shape kpir the rows are wide: they run on FrodoPIR but lose the one-record-per-row shape.",
    crate_name: COMPOSE,
    input: Probe, output: Linear,
    requires: [Windowed, UnitWindowed], provides: [], preserves: [],
    predicates: &[Predicate::UnitTau], params: WHOLEROWS,
    refine: |p, d| {
        d.tau = None;
        d.hint = Some(if p.str("shape") == Some("kpir") { ShapeHint::Wide } else { ShapeHint::Square });
    },
    witnesses: [Pla => WholeRows<Pla>, Ribbon<u128> => WholeRows<Ribbon<u128>>, HashBins => WholeRows<HashBins>,
                Mphf => WholeRows<Mphf>],
}

declare_compiler! {
    module: anylane_decl,
    id: "anylane", name: "AnyLane", maturity: Maturity::Reference, cites: NOCITE,
    summary: "any-lane placement: the server picks the lane, the query is a vector over all lanes (Sec. V)",
    notes: "Takes a lane structure; `ribbon` under it means `ribbon-lane` (D99).",
    crate_name: COMPOSE,
    input: LaneStructure, output: Linear,
    requires: [], provides: [], preserves: [],
    predicates: &[], params: ANYLANE,
    refine: |_, d| d.hint = Some(ShapeHint::Square),
    witnesses: [RibbonLanes<u128> => LanePlacement<RibbonLanes<u128>>],
}

declare_compiler! {
    module: hashlane_decl,
    id: "hashlane", name: "HashLane", maturity: Maturity::Reference, cites: NOCITE,
    summary: "hash-lane placement: the lane is a public hash of the key (the comparison arm)",
    notes: "Takes a lane structure; `ribbon` under it means `ribbon-lane` (D99).",
    crate_name: COMPOSE,
    input: LaneStructure, output: Linear,
    requires: [], provides: [], preserves: [],
    predicates: &[], params: HASHLANE,
    refine: |_, d| d.hint = Some(ShapeHint::Square),
    witnesses: [RibbonLanes<u128> => LanePlacement<RibbonLanes<u128>>],
}

declare_compiler! {
    module: firstfit_decl,
    id: "firstfit", name: "FirstFit", maturity: Maturity::Experimental, cites: NOCITE,
    summary: "ascending first-fit placement, optionally capped",
    notes: "A diagnostic placement policy; not on the paper path.",
    crate_name: COMPOSE,
    input: LaneStructure, output: Linear,
    requires: [], provides: [], preserves: [],
    predicates: &[], params: FIRSTFIT,
    refine: |_, d| d.hint = Some(ShapeHint::Square),
    witnesses: [RibbonLanes<u128> => LanePlacement<RibbonLanes<u128>>],
}

declare_compiler! {
    module: single_decl,
    id: "single", name: "Single", maturity: Maturity::Experimental, cites: NOCITE,
    summary: "plain Ribbon placement: one lane",
    notes: "A diagnostic placement policy; not on the paper path.",
    crate_name: COMPOSE,
    input: LaneStructure, output: Linear,
    requires: [], provides: [], preserves: [],
    predicates: &[], params: NONE,
    refine: |_, d| d.hint = Some(ShapeHint::Tall),
    witnesses: [RibbonLanes<u128> => LanePlacement<RibbonLanes<u128>>],
}

/// Add the compilers.
///
/// # Errors
/// [`keyword_pir_core::Error::InvalidParams`] on a duplicate id.
pub fn register(r: &mut Registry) -> Result<()> {
    interleave_decl::register(r)?;
    stack_decl::register(r)?;
    onelane_decl::register(r)?;
    wholerows_decl::register(r)?;
    anylane_decl::register(r)?;
    hashlane_decl::register(r)?;
    firstfit_decl::register(r)?;
    single_decl::register(r)
}

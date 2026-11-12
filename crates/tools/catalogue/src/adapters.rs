//! The leaf adapters of the catalogue: `bff`, `ribbon` (and its lane twin `ribbon-lane`, D99), `scf`, `pla`,
//! `hashbins`, `mphf`. Each is one `declare_adapter!` block: the over-claim bound checks, the autoref probe test
//! and the conformance hook of the declared capabilities.
//!
//! Layer 1 of D33 on a real plugin type. The control declares what `Ribbon<u128>` implements and compiles; the
//! next block adds `Mergeable`, which the Ribbon does not implement (its coefficients depend on the key, D26), and
//! must not compile.
//!
//! ```
//! use keyword_pir_registry::*;
//! use keyword_pir_ribbon::Ribbon;
//! declare_adapter! {
//!     module: honest, ty: Ribbon<u128>, shape: Probe,
//!     id: "ribbon", name: "r", maturity: Maturity::Reference, cites: &[], summary: "s", notes: "", crate_name: "c",
//!     caps: [Windowed, UnitWindowed, SumDecode], flags: AdapterCaps::NONE, lane_twin: None,
//!     decode: DecodeKind::Sum,
//!     typical_e: ExpansionInfo { lo: 1.0, hi: 1.0, basis: "" }, pp_r: PpRClass::Seeds,
//!     probes: ProbeRule::Fixed(1), tau: TauRule::Const(1), params: &[],
//!     build: |_| Err(keyword_pir_registry::kp_core::Error::unsupported("build")),
//!     ctor: Ribbon::<u128>::new(16).unwrap(),
//!     conformance: [],
//! }
//! fn main() {}
//! ```
//!
//! ```compile_fail
//! use keyword_pir_registry::*;
//! use keyword_pir_ribbon::Ribbon;
//! declare_adapter! {
//!     module: lie, ty: Ribbon<u128>, shape: Probe,
//!     id: "ribbon", name: "r", maturity: Maturity::Reference, cites: &[], summary: "s", notes: "", crate_name: "c",
//!     caps: [Windowed, UnitWindowed, SumDecode, Mergeable], flags: AdapterCaps::NONE, lane_twin: None,
//!     decode: DecodeKind::Sum,
//!     typical_e: ExpansionInfo { lo: 1.0, hi: 1.0, basis: "" }, pp_r: PpRClass::Seeds,
//!     probes: ProbeRule::Fixed(1), tau: TauRule::Const(1), params: &[],
//!     build: |_| Err(keyword_pir_registry::kp_core::Error::unsupported("build")),
//!     ctor: Ribbon::<u128>::new(16).unwrap(),
//!     conformance: [],
//! }
//! fn main() {}
//! ```
use crate::convert::{segment_rule, uint};
use keyword_pir_bff::Bff;
use keyword_pir_bins::HashBins;
use keyword_pir_core::{Error, Result};
use keyword_pir_erased::{DynAdapterAny, DynLaneStructure, erase_adapter};
use keyword_pir_mphf::{Mphf, MphfAlgo};
use keyword_pir_pla::Pla;
use keyword_pir_registry::{
    AdapterCaps, Cite, DecodeKind, ExpansionInfo, Maturity, ParamDefault, ParamMap, ParamSpec,
    ParamTy, PpRClass, ProbeRule, Registry, TauRule, declare_adapter,
};
use keyword_pir_ribbon::{BandWord, Ribbon, RibbonLanes, U256};
use keyword_pir_scf::Scf;
#[cfg(test)]
use keyword_pir_testkit::{
    mergeable_conformance, partite_conformance, pick_decode_conformance, sum_decode_conformance,
    unit_windowed_conformance, windowed_conformance,
};

const NOCITE: &[Cite] = &[];

const fn int(name: &'static str, default: i64, lo: i64, hi: i64, doc: &'static str) -> ParamSpec {
    ParamSpec {
        name,
        ty: ParamTy::Int,
        default: ParamDefault::Int(default),
        range: Some((lo, hi)),
        doc,
        suggest: &[],
    }
}

const F: ParamSpec = int("f", 64, 1, 64, "fingerprint bits");

/// The window length `tau` of the BFF: about `4.8 m^0.58` (the cell counts here are far below 2^53).
#[allow(clippy::cast_precision_loss)]
fn bff_tau(m: u64) -> f64 {
    4.8 * (m as f64).powf(0.58)
}

const BFF_PARAMS: &[ParamSpec] = &[int("arity", 3, 3, 4, "probes per key (3 or 4)"), F];
const RIBBON_PARAMS: &[ParamSpec] = &[
    int(
        "beta",
        128,
        32,
        256,
        "band width: one of 32, 64, 128 and 256 (32 only under a lane compiler; the range shown is the smallest and the largest)",
    ),
    F,
];
const PLA_PARAMS: &[ParamSpec] = &[
    int(
        "eps",
        4,
        0,
        4096,
        "position error bound; the window has 2*eps+3 cells",
    ),
    F,
];
const MPHF_PARAMS: &[ParamSpec] = &[
    ParamSpec {
        name: "algo",
        ty: ParamTy::Str,
        default: ParamDefault::Str("phast"),
        range: None,
        doc: "phast or fmph",
        suggest: &[],
    },
    F,
];

// `scf` and `hashbins` have a required parameter (D45, D49: there is no default for the sizing rule or the mean
// load). The generated test `build_matches_declared` builds the declaration's instance from the parameter
// defaults, so the declaration carries a default (the paper point) and `register` swaps in the required specs.
const SCF_GROW: ParamSpec = ParamSpec {
    name: "grow",
    ty: ParamTy::Bool,
    default: ParamDefault::Bool(false),
    range: None,
    doc: "opt-in grow_on_fail: after 16 failed reseeds double the segment (e doubles; the plan keeps the base sizing), at most 3 times",
    suggest: &[],
};
const SCF_DECL: &[ParamSpec] = &[
    int("arity", 4, 2, 8, "candidate buckets per key (segments)"),
    int("bucket", 1, 1, 4, "slots per bucket"),
    ParamSpec {
        name: "sizing",
        ty: ParamTy::Str,
        default: ParamDefault::Str("pow2_load(0.96)"),
        range: None,
        doc: "segment sizing: pow2_load(load) or from_num_items",
        suggest: &[],
    },
    F,
    SCF_GROW,
];
const SCF_PARAMS: &[ParamSpec] = &[
    SCF_DECL[0],
    SCF_DECL[1],
    ParamSpec {
        name: "sizing",
        ty: ParamTy::Str,
        default: ParamDefault::Required,
        range: None,
        doc: "segment sizing: pow2_load(load) or from_num_items (required: e = 2.10 never appears silently, D45)",
        suggest: &[],
    },
    F,
    SCF_GROW,
];
const BINS_DECL: &[ParamSpec] = &[
    ParamSpec {
        name: "mean_load",
        ty: ParamTy::Float,
        default: ParamDefault::Float(8.0),
        range: None,
        doc: "target keys per bin",
        suggest: &[],
    },
    F,
];
const BINS_PARAMS: &[ParamSpec] = &[
    ParamSpec {
        name: "mean_load",
        ty: ParamTy::Float,
        default: ParamDefault::Required,
        range: None,
        doc: "target keys per bin (required, D49; the paper recipes use Hao et al.'s sqrt(m/w), D112)",
        suggest: &[],
    },
    F,
];

fn ribbon_w<W: BandWord + 'static>(f: u32) -> Result<DynAdapterAny> {
    Ok(DynAdapterAny::Probe(
        erase_adapter(Ribbon::<W>::new(f)?)
            .windowed()
            .unit_windowed()
            .sum_decode()
            .finish(),
    ))
}

fn ribbon_build(p: &ParamMap) -> Result<DynAdapterAny> {
    let f = uint(p, "f")?;
    match uint(p, "beta")? {
        32 => ribbon_w::<u32>(f),
        64 => ribbon_w::<u64>(f),
        128 => ribbon_w::<u128>(f),
        256 => ribbon_w::<U256>(f),
        _ => Err(Error::invalid("ribbon beta must be 32, 64, 128 or 256")),
    }
}

fn ribbon_lane_build(p: &ParamMap) -> Result<DynAdapterAny> {
    Ok(DynAdapterAny::Lane(match uint(p, "beta")? {
        32 => DynLaneStructure::new(RibbonLanes::<u32>::new()),
        64 => DynLaneStructure::new(RibbonLanes::<u64>::new()),
        128 => DynLaneStructure::new(RibbonLanes::<u128>::new()),
        256 => DynLaneStructure::new(RibbonLanes::<U256>::new()),
        _ => return Err(Error::invalid("ribbon beta must be 32, 64, 128 or 256")),
    }))
}

fn mphf_algo(p: &ParamMap) -> Result<MphfAlgo> {
    match p.str("algo") {
        Some("phast") => Ok(MphfAlgo::Phast),
        Some("fmph") => Ok(MphfAlgo::Fmph),
        _ => Err(Error::invalid("mphf algo must be phast or fmph")),
    }
}

declare_adapter! {
    module: bff_decl, ty: Bff, shape: Probe,
    id: "bff", name: "Binary fuse filter", maturity: Maturity::Reference, cites: NOCITE,
    summary: "binary fuse filter: d = 3 or 4 probes in consecutive segments, sum decode with all coefficients 1",
    notes: "Windowed with segment length tau about 4.8*m^0.58. Mergeable, so Interleave<Bff> works under Sigma_hom.",
    crate_name: "keyword-pir-bff",
    caps: [Windowed, SumDecode, Mergeable], flags: AdapterCaps::NONE, lane_twin: None,
    decode: DecodeKind::Sum,
    typical_e: ExpansionInfo { lo: 1.075, hi: 1.13, basis: "formula, m = 10^6 (arity 4 to 3)" },
    pp_r: PpRClass::Seeds, probes: ProbeRule::Param("arity"),
    tau: TauRule::Formula("4.8*m^0.58", bff_tau),
    params: BFF_PARAMS,
    build: |p| {
        let a = Bff::new(uint(p, "arity")?, uint(p, "f")?)?;
        Ok(DynAdapterAny::Probe(erase_adapter(a).windowed().sum_decode().mergeable().finish()))
    },
    ctor: Bff::new(3, 16).unwrap(),
    conformance: [windowed_conformance as bff_windowed, sum_decode_conformance as bff_sum,
                  mergeable_conformance as bff_merge],
}

declare_adapter! {
    module: ribbon_decl, ty: Ribbon<u128>, shape: Probe,
    id: "ribbon", name: "Ribbon filter", maturity: Maturity::Reference, cites: NOCITE,
    summary: "plain Ribbon: one array, beta probes at a band, sum decode with key-dependent coefficients",
    notes: "Unit window (tau = 1). Not mergeable (the coefficients depend on the key, D26). Under anylane, hashlane, firstfit and single the same id means its lane twin `ribbon-lane` (D99).",
    crate_name: "keyword-pir-ribbon",
    caps: [Windowed, UnitWindowed, SumDecode], flags: AdapterCaps::NONE, lane_twin: Some("ribbon-lane"),
    decode: DecodeKind::Sum,
    typical_e: ExpansionInfo { lo: 1.037, hi: 1.037, basis: "formula, load 1/1.037 (beta >= 64)" },
    pp_r: PpRClass::SeedsPlusInts, probes: ProbeRule::Param("beta"),
    tau: TauRule::Const(1),
    params: RIBBON_PARAMS,
    build: ribbon_build,
    ctor: Ribbon::<u128>::new(16).unwrap(),
    // The sum decode runs in the ribbon crate's own conformance tests (it needs the crate's lane digest and sizes).
    conformance: [windowed_conformance as ribbon_windowed, unit_windowed_conformance as ribbon_unit],
    covered_elsewhere: [SumDecode => "keyword-pir-ribbon: tests/conformance.rs (sum_decode_conformance!)"],
}

declare_adapter! {
    module: ribbon_lane_decl, ty: RibbonLanes<u128>, shape: LaneStructure,
    id: "ribbon-lane", name: "Ribbon lane structure", maturity: Maturity::Reference, cites: NOCITE,
    summary: "the Ribbon as a lane structure for the placement compilers (any-lane, hash-lane, first-fit, single)",
    notes: "Written `ribbon{..}` in expressions; the registry resolves it to this entry directly under a lane compiler (D99). The fingerprint width f belongs to the placement.",
    crate_name: "keyword-pir-ribbon",
    caps: [], flags: AdapterCaps::NONE, lane_twin: None,
    decode: DecodeKind::LaneSumPick,
    typical_e: ExpansionInfo { lo: 1.008, hi: 1.013, basis: "measured, 4+ lanes" },
    pp_r: PpRClass::SeedsPlusInts, probes: ProbeRule::Fixed(1),
    tau: TauRule::NotWindowed,
    params: RIBBON_PARAMS,
    build: ribbon_lane_build,
    ctor: RibbonLanes::<u128>::new(),
    // The lane laws T1 to T4 need a lane digest and run in the ribbon crate.
    conformance: [],
}

declare_adapter! {
    module: scf_decl, ty: Scf, shape: Probe,
    id: "scf", name: "Segmented cuckoo filter", maturity: Maturity::Reference, cites: NOCITE,
    summary: "d-ary segmented cuckoo filter (RisePIR's layout): natively d-partite, pick decode",
    notes: "The sizing rule has no default (D45). pow2_load(0.96) gives e = 1.0486 at m = 10^6. With grow=true a failed build doubles the segment (e doubles, at most 3 times); the plan and the typical e show the base sizing.",
    crate_name: "keyword-pir-scf",
    caps: [Partite, PickDecode], flags: AdapterCaps::NONE, lane_twin: None,
    decode: DecodeKind::Pick,
    typical_e: ExpansionInfo { lo: 1.0486, hi: 1.0486, basis: "formula, pow2_load(0.96), m = 10^6" },
    pp_r: PpRClass::SeedsPlusInts, probes: ProbeRule::Param("arity"),
    tau: TauRule::NotWindowed,
    params: SCF_DECL,
    build: |p| {
        let rule = segment_rule(p.str("sizing").ok_or_else(|| Error::invalid("scf needs `sizing`"))?)?;
        let grow = matches!(p.get("grow"), Some(keyword_pir_registry::ParamValue::Bool(true)));
        let a = Scf::new(uint(p, "arity")?, uint(p, "bucket")?, uint(p, "f")?, rule)?.with_grow(grow);
        Ok(DynAdapterAny::Probe(erase_adapter(a).partite().pick_decode().finish()))
    },
    ctor: Scf::new(4, 1, 16, keyword_pir_scf::SegmentRule::Pow2AtMostLoad(0.9)).unwrap(),
    conformance: [partite_conformance as scf_partite, pick_decode_conformance as scf_pick],
}

declare_adapter! {
    module: pla_decl, ty: Pla, shape: Probe,
    id: "pla", name: "Piecewise-linear approximation", maturity: Maturity::Reference, cites: NOCITE,
    summary: "learned map from key digest to rank (KPIR-index's layout): a window of 2*eps+3 cells, pick decode",
    notes: "Unit window; the client map is part of pp_R (about 2.5 bits per key at eps = 4).",
    crate_name: "keyword-pir-pla",
    caps: [Windowed, UnitWindowed, PickDecode], flags: AdapterCaps::NEEDS_MAP, lane_twin: None,
    decode: DecodeKind::Pick,
    typical_e: ExpansionInfo { lo: 1.0, hi: 1.0, basis: "exact: m cells" },
    pp_r: PpRClass::Map { bits_per_key: 2.49 },
    probes: ProbeRule::Formula("2*eps+3", |p| u32::try_from(2 * p.int("eps").unwrap_or(4) + 3).unwrap_or(0)),
    tau: TauRule::Const(1),
    params: PLA_PARAMS,
    build: |p| {
        let a = Pla::new(uint(p, "eps")?, uint(p, "f")?)?;
        Ok(DynAdapterAny::Probe(erase_adapter(a).windowed().unit_windowed().pick_decode().finish()))
    },
    ctor: Pla::new(4, 16).unwrap(),
    conformance: [windowed_conformance as pla_windowed, unit_windowed_conformance as pla_unit,
                  pick_decode_conformance as pla_pick],
}

declare_adapter! {
    module: hashbins_decl, ty: HashBins, shape: Probe,
    id: "hashbins", name: "Hash to bins", maturity: Maturity::Reference, cites: NOCITE,
    summary: "hash-to-bins (Hao et al.'s KPIR^hash): one probe, every bin padded to the largest load",
    notes: "d = 1, so generic, partite and homomorphic coincide. mean_load has no default (D49); the paper recipes follow Hao et al. (D112).",
    crate_name: "keyword-pir-bins",
    caps: [Partite, Windowed, UnitWindowed, PickDecode, SumDecode, Mergeable], flags: AdapterCaps::NONE,
    lane_twin: None,
    decode: DecodeKind::Pick,
    typical_e: ExpansionInfo { lo: 1.10, hi: 9.0, basis: "formula (Poisson median), m = 10^6, mean_load 1024 to 1" },
    pp_r: PpRClass::SeedsPlusInts, probes: ProbeRule::Fixed(1),
    tau: TauRule::Const(1),
    params: BINS_DECL,
    build: |p| {
        let load = p.float("mean_load").ok_or_else(|| Error::invalid("hashbins needs `mean_load`"))?;
        let a = HashBins::new(load, uint(p, "f")?)?;
        Ok(DynAdapterAny::Probe(
            erase_adapter(a).partite().windowed().unit_windowed().pick_decode().mergeable().finish(),
        ))
    },
    ctor: HashBins::new(8.0, 16).unwrap(),
    // sum_decode and mergeable are checked by hand in the bins crate (the merged cell is b_max * w wide, D92/D98).
    conformance: [partite_conformance as bins_partite, windowed_conformance as bins_windowed,
                  unit_windowed_conformance as bins_unit, pick_decode_conformance as bins_pick],
    covered_elsewhere: [SumDecode => "keyword-pir-bins: tests/conformance.rs (sum_decode_conformance!)",
                        Mergeable => "keyword-pir-bins: checked by hand, the merged cell is b_max * w wide (D92/D98)"],
}

declare_adapter! {
    module: mphf_decl, ty: Mphf, shape: Probe,
    id: "mphf", name: "Minimal perfect hash", maturity: Maturity::Reference, cites: NOCITE,
    summary: "minimal perfect hash function over key digests (Liang et al.'s layout): one probe, no slack",
    notes: "d = 1, expansion exactly 1. The function ships in pp_R (about 2.1 bits per key).",
    crate_name: "keyword-pir-mphf",
    caps: [Partite, Windowed, UnitWindowed, PickDecode, SumDecode, Mergeable], flags: AdapterCaps::NEEDS_MAP,
    lane_twin: None,
    decode: DecodeKind::Pick,
    typical_e: ExpansionInfo { lo: 1.0, hi: 1.0, basis: "exact: m cells" },
    pp_r: PpRClass::Map { bits_per_key: 2.12 }, probes: ProbeRule::Fixed(1),
    tau: TauRule::Const(1),
    params: MPHF_PARAMS,
    build: |p| {
        let a = Mphf::new(mphf_algo(p)?, uint(p, "f")?)?;
        Ok(DynAdapterAny::Probe(
            erase_adapter(a).partite().windowed().unit_windowed().pick_decode().mergeable().finish(),
        ))
    },
    ctor: Mphf::new(MphfAlgo::Phast, 16).unwrap(),
    conformance: [partite_conformance as mphf_partite, windowed_conformance as mphf_windowed,
                  unit_windowed_conformance as mphf_unit, pick_decode_conformance as mphf_pick,
                  sum_decode_conformance as mphf_sum, mergeable_conformance as mphf_merge],
}

/// Add the leaf adapters. `scf` and `hashbins` are registered with their required parameters.
///
/// # Errors
/// [`Error::InvalidParams`] on a duplicate id.
pub fn register(r: &mut Registry) -> Result<()> {
    bff_decl::register(r)?;
    ribbon_decl::register(r)?;
    ribbon_lane_decl::register(r)?;
    r.register_adapter(keyword_pir_registry::AdapterEntry {
        params: SCF_PARAMS,
        ..scf_decl::entry()
    })?;
    pla_decl::register(r)?;
    r.register_adapter(keyword_pir_registry::AdapterEntry {
        params: BINS_PARAMS,
        ..hashbins_decl::entry()
    })?;
    mphf_decl::register(r)
}

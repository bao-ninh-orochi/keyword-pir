//! Entry types of the registry (1.3): metadata, PIR, adapter, compiler and construction
//! entries, the compiler signature with its functor rule, and the facts the matrix evaluator reads.
use crate::params::{ParamMap, ParamSpec};
use keyword_pir_core::{Caps, ConstructionKind, DbShape, Plan, Result};
use keyword_pir_erased::{AdapterCaps, DynAdapterAny, DynPir};

/// What an entry describes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EntryKind {
    /// An index PIR.
    Pir,
    /// A leaf adapter.
    Adapter,
    /// A compiler (adapter functor).
    Compiler,
    /// A reduction.
    Construction,
}

/// How far an entry is trusted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Maturity {
    /// On the paper path, with full conformance.
    Reference,
    /// Runs, but is not paper-backed.
    Experimental,
    /// Insecure by design (MockPir): `run` refuses it without `--allow-insecure` and stamps results `insecure`.
    InsecureTest,
}

/// A citation key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cite {
    /// The key in the bibliography.
    pub key: &'static str,
}

/// Metadata shared by every entry.
#[derive(Clone, Copy, Debug)]
pub struct EntryMeta {
    /// Catalogue id, as spelled in recipes and expressions.
    pub id: &'static str,
    /// Display name.
    pub name: &'static str,
    /// What it describes.
    pub kind: EntryKind,
    /// Trust level.
    pub maturity: Maturity,
    /// Citations.
    pub cites: &'static [Cite],
    /// One line.
    pub summary: &'static str,
    /// Longer notes.
    pub notes: &'static str,
    /// The crate that provides it.
    pub crate_name: &'static str,
}

/// The matrix shapes a linear-answer PIR serves well.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShapeSupport(u8);

impl ShapeSupport {
    /// No shape.
    pub const NONE: ShapeSupport = ShapeSupport(0);
    /// Tall matrices (`rho >> L`).
    pub const TALL: ShapeSupport = ShapeSupport(1);
    /// Wide matrices (`L >> rho`).
    pub const WIDE: ShapeSupport = ShapeSupport(2);
    /// Near-square matrices.
    pub const SQUARE: ShapeSupport = ShapeSupport(4);
    /// Every shape.
    pub const ALL: ShapeSupport = ShapeSupport(7);

    /// Union.
    #[must_use]
    pub const fn union(self, o: ShapeSupport) -> ShapeSupport {
        ShapeSupport(self.0 | o.0)
    }

    /// True if every shape of `o` is served.
    pub const fn contains(self, o: ShapeSupport) -> bool {
        self.0 & o.0 == o.0
    }
}

/// The matrix shape a linear adapter produces.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShapeHint {
    /// `rho >> L` (OneLane).
    Tall,
    /// `L >> rho` (WholeRows with the KPIR shape).
    Wide,
    /// Near square (the lane placements fit `rho` for it).
    Square,
}

impl ShapeHint {
    /// The [`ShapeSupport`] flag that serves this hint.
    pub const fn support(self) -> ShapeSupport {
        match self {
            ShapeHint::Tall => ShapeSupport::TALL,
            ShapeHint::Wide => ShapeSupport::WIDE,
            ShapeHint::Square => ShapeSupport::SQUARE,
        }
    }
}

/// An index PIR in the catalogue.
#[derive(Clone, Copy, Debug)]
pub struct PirEntry {
    /// Metadata.
    pub meta: EntryMeta,
    /// Capability flags (`info().caps` of the declared type).
    pub caps: Caps,
    /// The matrix shapes it serves well (read by the matrix for `linear`).
    pub serves: ShapeSupport,
    /// Parameters (`kappa`, `n`, `shape`, ...).
    pub params: &'static [ParamSpec],
    /// Analytic plan; always present, because `estimate` needs it.
    pub plan: fn(&ParamMap, &DbShape) -> Result<Plan>,
    /// Build the erased PIR; `None` for a plan-only model.
    pub build: Option<fn(&ParamMap) -> Result<DynPir>>,
}

/// The three shapes of adapter-expression values.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AdapterShape {
    /// An `Adapter` with probes.
    Probe,
    /// A `LinearAdapter`.
    Linear,
    /// A `LaneStructure`.
    LaneStructure,
}

impl AdapterShape {
    /// The shape whose probe was true; `None` unless exactly one was.
    pub fn from_probes(probe: bool, linear: bool, lane: bool) -> Option<AdapterShape> {
        match (probe, linear, lane) {
            (true, false, false) => Some(AdapterShape::Probe),
            (false, true, false) => Some(AdapterShape::Linear),
            (false, false, true) => Some(AdapterShape::LaneStructure),
            _ => None,
        }
    }
}

/// How an adapter decodes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DecodeKind {
    /// Pick one candidate slot.
    Pick,
    /// A sum of coefficient-weighted cells.
    Sum,
    /// Sum for the lane, pick across lanes.
    LaneSumPick,
}

/// Typical expansion `e = N / m` and where the number comes from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ExpansionInfo {
    /// Low end.
    pub lo: f64,
    /// High end.
    pub hi: f64,
    /// `"measured, 4+ lanes"`, `"formula"`, ...
    pub basis: &'static str,
}

/// What `pp_R` contains.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PpRClass {
    /// Seeds only.
    Seeds,
    /// Seeds and a few integers.
    SeedsPlusInts,
    /// A map that grows with the store.
    Map {
        /// Bits per key.
        bits_per_key: f64,
    },
}

/// Probes per key.
#[derive(Clone, Copy, Debug)]
pub enum ProbeRule {
    /// A constant.
    Fixed(u32),
    /// The value of a parameter.
    Param(&'static str),
    /// A formula (text for the docs) and its evaluation.
    Formula(&'static str, fn(&ParamMap) -> u32),
}

impl ProbeRule {
    /// The probes for these parameters; `None` if the parameter is missing.
    pub fn eval(&self, p: &ParamMap) -> Option<u32> {
        match self {
            ProbeRule::Fixed(n) => Some(*n),
            ProbeRule::Param(name) => p.int(name).and_then(|v| u32::try_from(v).ok()),
            ProbeRule::Formula(_, f) => Some(f(p)),
        }
    }
}

/// The segment length `tau` of a windowed adapter.
#[derive(Clone, Copy, Debug)]
pub enum TauRule {
    /// A constant (1 for unit-windowed adapters).
    Const(u32),
    /// A formula in the store size `m` (text for the docs) and its evaluation.
    Formula(&'static str, fn(u64) -> f64),
    /// Not a windowed adapter.
    NotWindowed,
}

impl TauRule {
    /// `tau` at store size `m`.
    pub fn eval(&self, m: u64) -> Option<f64> {
        match self {
            TauRule::Const(c) => Some(f64::from(*c)),
            TauRule::Formula(_, f) => Some(f(m)),
            TauRule::NotWindowed => None,
        }
    }
}

/// A leaf adapter in the catalogue.
#[derive(Clone, Copy, Debug)]
pub struct AdapterEntry {
    /// Metadata.
    pub meta: EntryMeta,
    /// Probe, linear or lane structure.
    pub shape: AdapterShape,
    /// Marker capabilities (`NEEDS_MAP` is metadata only).
    pub caps: AdapterCaps,
    /// How it decodes.
    pub decode: DecodeKind,
    /// Typical expansion.
    pub typical_e: ExpansionInfo,
    /// What `pp_R` holds.
    pub pp_r: PpRClass,
    /// Probes per key.
    pub probes: ProbeRule,
    /// Segment length.
    pub tau: TauRule,
    /// The id of the entry that stands for this adapter when it sits directly under a compiler whose input is a
    /// lane structure (`ribbon` under `anylane` is `ribbon-lane`, D99). Data, not a special case in the resolver.
    pub lane_twin: Option<&'static str>,
    /// Parameters.
    pub params: &'static [ParamSpec],
    /// Build the erased adapter.
    pub build: fn(&ParamMap) -> Result<DynAdapterAny>,
}

/// A parametric fact a compiler needs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Predicate {
    /// `tau == 1` (WholeRows).
    UnitTau,
    /// `d >= n` probes (RowMajor).
    DAtLeast(u32),
}

/// The signature of a compiler, a functor on adapter descriptions: `out = (in & preserves) | provides`.
#[derive(Clone, Copy, Debug)]
pub struct CompilerSig {
    /// Input shape.
    pub input: AdapterShape,
    /// Capabilities the input must have.
    pub requires: AdapterCaps,
    /// Parametric facts the input must satisfy.
    pub predicates: &'static [Predicate],
    /// Output shape.
    pub output: AdapterShape,
    /// Capabilities the output has whatever the input.
    pub provides: AdapterCaps,
    /// Input capabilities the output keeps.
    pub preserves: AdapterCaps,
}

impl CompilerSig {
    /// `(input & preserves) | provides`.
    pub const fn out_caps(&self, input: AdapterCaps) -> AdapterCaps {
        AdapterCaps::union(self.provides, input.intersection(self.preserves))
    }
}

/// A compiler in the catalogue.
#[derive(Clone, Copy, Debug)]
pub struct CompilerEntry {
    /// Metadata.
    pub meta: EntryMeta,
    /// Signature.
    pub sig: CompilerSig,
    /// Parameters.
    pub params: &'static [ParamSpec],
    /// Updates the facts the signature does not carry (probes, `tau`, matrix shape, spelling is added by the
    /// registry).
    pub refine: fn(&ParamMap, &mut crate::matrix::AdapterDesc),
}

/// What a construction needs from its adapter.
#[derive(Clone, Copy, Debug)]
pub struct AdapterRequirement {
    /// The shape.
    pub shape: AdapterShape,
    /// The capabilities.
    pub caps: AdapterCaps,
}

/// A reduction in the catalogue.
#[derive(Clone, Copy, Debug)]
pub struct ConstructionEntry {
    /// Metadata.
    pub meta: EntryMeta,
    /// Which reduction.
    pub kind: ConstructionKind,
    /// Capabilities the PIR must have.
    pub pir_requires: Caps,
    /// What the adapter must be.
    pub adapter_requires: AdapterRequirement,
    /// Theorem label.
    pub theorem: &'static str,
    /// Figure label.
    pub figure: &'static str,
}

fn construction_meta(id: &'static str, name: &'static str, summary: &'static str) -> EntryMeta {
    EntryMeta {
        id,
        name,
        kind: EntryKind::Construction,
        maturity: Maturity::Reference,
        cites: &[],
        summary,
        notes: "",
        crate_name: "keyword-pir-compose",
    }
}

/// The four reductions with the requirements of the compatibility matrix (`docs/compat-matrix.md`). They are framework entries, not
/// plugins, so the registry itself can supply them.
pub fn standard_constructions() -> [ConstructionEntry; 4] {
    let probe = |caps| AdapterRequirement {
        shape: AdapterShape::Probe,
        caps,
    };
    [
        ConstructionEntry {
            meta: construction_meta(
                "generic",
                "Sigma_gen",
                "d runs of the PIR on one relaxed database",
            ),
            kind: ConstructionKind::Generic,
            pir_requires: Caps::NONE,
            adapter_requires: probe(AdapterCaps::NONE),
            theorem: "Thm 1",
            figure: "Fig. 2",
        },
        ConstructionEntry {
            meta: construction_meta("partite", "Sigma_part", "one PIR instance per part"),
            kind: ConstructionKind::Partite,
            pir_requires: Caps::NONE,
            adapter_requires: probe(AdapterCaps::PARTITE),
            theorem: "Thm 2",
            figure: "Fig. 3",
        },
        ConstructionEntry {
            meta: construction_meta(
                "homomorphic",
                "Sigma_hom",
                "d partial answers summed before the modulus switch",
            ),
            kind: ConstructionKind::Homomorphic,
            pir_requires: Caps::ADDITIVE,
            adapter_requires: probe(AdapterCaps::PARTITE.union(AdapterCaps::MERGEABLE)),
            theorem: "Thm 3",
            figure: "Fig. 3 (shaded lines)",
        },
        ConstructionEntry {
            meta: construction_meta(
                "linear",
                "Sigma_lane",
                "one query vector against a linear-answer PIR",
            ),
            kind: ConstructionKind::Linear,
            pir_requires: Caps::LINEAR_ANSWER,
            adapter_requires: AdapterRequirement {
                shape: AdapterShape::Linear,
                caps: AdapterCaps::NONE,
            },
            theorem: "Thm 4",
            figure: "Fig. 5",
        },
    ]
}

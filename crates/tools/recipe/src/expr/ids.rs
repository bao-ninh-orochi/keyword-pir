//! The static table of known ids and parameters.

use super::tree::*;
use super::values::*;

/// Whether an id is a leaf adapter or a compiler.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IdKind {
    /// Takes structure parameters, no inner expression.
    LeafAdapter,
    /// Takes policy parameters and exactly one inner expression.
    Compiler,
}

/// The type a parameter must have.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ParamTy {
    /// An integer in `lo..=hi`.
    Int(i64, i64),
    /// An integer from a fixed set (sorted), such as the Ribbon band widths the build supports.
    OneOf(&'static [i64]),
    /// A positive int or float.
    Number,
    /// One of the listed identifiers (empty list: any identifier).
    Ident(&'static [&'static str]),
    /// A rho policy call.
    Rho,
    /// A segment-sizing value.
    Sizing,
    /// `true` or `false`.
    Bool,
}

/// What happens when a parameter is not written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ParamDefault {
    /// An error.
    Required,
    /// The parameter stays absent.
    Optional,
    /// An integer default.
    Int(i64),
    /// An identifier default.
    Ident(&'static str),
    /// `auto`: resolved per PIR flavor ([`Flavor`]); `auto` may also be written.
    Auto,
    /// `wholerows`: 1 for `shape=kpir`, 0 for `shape=tight` (D46). Writing `-1` (the registry's
    /// sentinel for this) means the same and resolves to that value.
    SlackFromShape,
    /// The parameter stays absent; writing the given integer (the registry's "off" value) is the
    /// same as omitting it, so `resolve` drops it (`firstfit{cap=0}` is `firstfit`).
    OptionalOff(i64),
}

impl ParamTy {
    /// The smallest and largest integer this type accepts; `None` for a non-integer type.
    #[must_use]
    pub fn int_range(&self) -> Option<(i64, i64)> {
        match *self {
            ParamTy::Int(lo, hi) => Some((lo, hi)),
            ParamTy::OneOf(set) => Some((*set.first()?, *set.last()?)),
            _ => None,
        }
    }
}

/// One parameter of a known id.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ParamDef {
    /// Name.
    pub name: &'static str,
    /// Type.
    pub ty: ParamTy,
    /// Default.
    pub default: ParamDefault,
}

/// A known id with its parameter set.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IdDef {
    /// Catalogue id.
    pub id: &'static str,
    /// Leaf or compiler.
    pub kind: IdKind,
    /// Parameters in canonical order.
    pub params: &'static [ParamDef],
}

const fn p(name: &'static str, ty: ParamTy, default: ParamDefault) -> ParamDef {
    ParamDef { name, ty, default }
}

const F: ParamDef = p("f", ParamTy::Int(1, 64), ParamDefault::Int(64));

/// The Ribbon band widths the build supports (`ribbon_build`). The toy lane structure ignores `beta` and keeps
/// the wide range.
const BETAS: &[i64] = &[32, 64, 128, 256];

static IDS: &[IdDef] = &[
    IdDef {
        id: "bff",
        kind: IdKind::LeafAdapter,
        params: &[p("arity", ParamTy::Int(3, 4), ParamDefault::Int(3)), F],
    },
    IdDef {
        id: "ribbon",
        kind: IdKind::LeafAdapter,
        params: &[p("beta", ParamTy::OneOf(BETAS), ParamDefault::Int(128)), F],
    },
    IdDef {
        id: "scf",
        kind: IdKind::LeafAdapter,
        params: &[
            p("arity", ParamTy::Int(2, 8), ParamDefault::Int(4)),
            p("bucket", ParamTy::Int(1, 4), ParamDefault::Int(1)),
            p("sizing", ParamTy::Sizing, ParamDefault::Required),
            F,
            // opt-in `grow_on_fail`: absent means off, and `grow=false` is dropped by `resolve`,
            // so the canonical form (and hash) of every recipe without growth is unchanged
            p("grow", ParamTy::Bool, ParamDefault::Optional),
        ],
    },
    IdDef {
        id: "pla",
        kind: IdKind::LeafAdapter,
        params: &[p("eps", ParamTy::Int(0, 4096), ParamDefault::Int(4)), F],
    },
    IdDef {
        id: "hashbins",
        kind: IdKind::LeafAdapter,
        params: &[p("mean_load", ParamTy::Number, ParamDefault::Required), F],
    },
    IdDef {
        id: "mphf",
        kind: IdKind::LeafAdapter,
        params: &[
            p(
                "algo",
                ParamTy::Ident(&["phast", "fmph"]),
                ParamDefault::Ident("phast"),
            ),
            F,
        ],
    },
    IdDef {
        id: "toy-bff",
        kind: IdKind::LeafAdapter,
        params: &[p("arity", ParamTy::Int(3, 4), ParamDefault::Int(3)), F],
    },
    IdDef {
        id: "toy-ribbon-lane",
        kind: IdKind::LeafAdapter,
        params: &[p("beta", ParamTy::Int(1, 4096), ParamDefault::Int(128)), F],
    },
    IdDef {
        id: "interleave",
        kind: IdKind::Compiler,
        params: &[],
    },
    IdDef {
        id: "stack",
        kind: IdKind::Compiler,
        params: &[],
    },
    IdDef {
        id: "onelane",
        kind: IdKind::Compiler,
        params: &[],
    },
    IdDef {
        id: "wholerows",
        kind: IdKind::Compiler,
        params: &[
            p(
                "shape",
                ParamTy::Ident(&["kpir", "tight"]),
                ParamDefault::Required,
            ),
            p("slack", ParamTy::Int(-1, 64), ParamDefault::SlackFromShape),
        ],
    },
    IdDef {
        id: "anylane",
        kind: IdKind::Compiler,
        params: &[
            p("eta", ParamTy::Int(1, 4096), ParamDefault::Int(4)),
            p("l0", ParamTy::Int(0, 4096), ParamDefault::Auto),
            p("rho", ParamTy::Rho, ParamDefault::Auto),
        ],
    },
    IdDef {
        id: "hashlane",
        kind: IdKind::Compiler,
        params: &[p("lanes", ParamTy::Int(1, 1 << 20), ParamDefault::Required)],
    },
    IdDef {
        id: "firstfit",
        kind: IdKind::Compiler,
        params: &[p(
            "cap",
            ParamTy::Int(0, 1 << 20),
            ParamDefault::OptionalOff(0),
        )],
    },
    IdDef {
        id: "single",
        kind: IdKind::Compiler,
        params: &[],
    },
];

/// Every known id and its parameter set (leaves first, then compilers).
#[must_use]
pub fn known_ids() -> &'static [IdDef] {
    IDS
}

/// Look an id up in the static table.
#[must_use]
pub fn lookup(id: &str) -> Option<&'static IdDef> {
    IDS.iter().find(|d| d.id == id)
}

/// The PIR flavor that decides what `auto` means (D24).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Flavor {
    /// `SimplePIR` (square matrix): `rho=fit_square(0.99), l0=0`. Also used for `mock`.
    Simple,
    /// `FrodoPIR` (tall matrix): `rho=target_load(0.99,0.0025,8), l0=4`.
    Frodo,
}

impl Flavor {
    /// The flavor of a PIR catalogue id (`frodo`, `simple`, `mock`, `rms24`, `spiral`, `respire`, `ypir`). `rms24` answers
    /// one cell per row, `spiral` one item per row, `respire` one record per row and `ypir` one bit-packed row of cells (tall
    /// arrangements, no linear answer), so `auto` resolves as for `frodo`: `Flavor` only picks the defaults of the lane
    /// adapters (`l0`, `rho`), and a PIR without `LinearAnswerPir` never meets a lane placement.
    #[must_use]
    pub fn from_pir_id(id: &str) -> Option<Self> {
        match id {
            "frodo" | "rms24" | "spiral" | "respire" | "ypir" => Some(Flavor::Frodo),
            "simple" | "mock" => Some(Flavor::Simple),
            _ => None,
        }
    }

    pub(super) fn auto_value(self, param: &str) -> Option<Value> {
        match (self, param) {
            (Flavor::Simple, "l0") => Some(Value::Int(0)),
            (Flavor::Frodo, "l0") => Some(Value::Int(4)),
            (Flavor::Simple, "rho") => {
                Some(Value::Call("fit_square".into(), vec![Value::Float(0.99)]))
            }
            (Flavor::Frodo, "rho") => Some(Value::Call(
                "target_load".into(),
                vec![Value::Float(0.99), Value::Float(0.0025), Value::Int(8)],
            )),
            _ => None,
        }
    }
}

fn owners_of(param: &str) -> Vec<&'static IdDef> {
    IDS.iter()
        .filter(|d| d.params.iter().any(|q| q.name == param))
        .collect()
}

pub(super) fn misplaced_message(id: &IdDef, param: &str) -> String {
    let owners = owners_of(param);
    if owners.is_empty() {
        let names: Vec<&str> = id.params.iter().map(|q| q.name).collect();
        let takes = if names.is_empty() {
            "takes no parameters".to_string()
        } else {
            format!("takes {}", names.join(", "))
        };
        return format!("`{param}` is not a parameter of `{}` (it {takes})", id.id);
    }
    let list = if owners.iter().all(|o| o.kind == IdKind::LeafAdapter) && owners.len() > 2 {
        "the leaf adapters".to_string()
    } else {
        owners
            .iter()
            .map(|o| format!("`{}`", o.id))
            .collect::<Vec<_>>()
            .join(", ")
    };
    let hint = match owners[0].kind {
        IdKind::Compiler => "put it on the compiler",
        IdKind::LeafAdapter => "put it on the leaf adapter",
    };
    format!(
        "`{param}` belongs to {list}, not to `{}`; {hint} (policy parameters go on the \
         compiler, structure parameters on the leaf)",
        id.id
    )
}

/// The compilers that place lane structures; only under one of them is the id of a leaf read as its lane twin.
const LANE_COMPILERS: &[&str] = &["anylane", "hashlane", "firstfit", "single"];

/// A value that is valid for the leaf only below some compilers. The plain Ribbon has no default load for a band
/// of 32 (D80 (3)); its lane structure has none to choose.
pub(super) fn check_context(id: &str, parent: Option<&str>, pm: &Param) -> Result<(), ExprError> {
    if id == "ribbon"
        && pm.name == "beta"
        && pm.value.as_int() == Some(32)
        && !parent.is_some_and(|p| LANE_COMPILERS.contains(&p))
    {
        return Err(ExprError::new(
            format!(
                "`beta=32` of `ribbon` needs a lane compiler above it ({}); the plain Ribbon has no \
                 default load for a band of 32, so use 64, 128 or 256",
                LANE_COMPILERS.join(", ")
            ),
            pm.span,
        ));
    }
    Ok(())
}

pub(super) fn check_param(id: &IdDef, def: &ParamDef, pm: &Param) -> Result<(), ExprError> {
    let err = |m: String| Err(ExprError::new(m, pm.span));
    let name = def.name;
    match &pm.value {
        Value::Hole => return Ok(()),
        Value::Auto => {
            if def.default == ParamDefault::Auto {
                return Ok(());
            }
            return err(format!("`{name}` of `{}` cannot be `auto`", id.id));
        }
        _ => {}
    }
    match def.ty {
        ParamTy::Int(lo, hi) => match pm.value.as_int() {
            Some(i) if (lo..=hi).contains(&i) => Ok(()),
            _ => err(format!(
                "`{name}` of `{}` must be an integer in {lo}..={hi}",
                id.id
            )),
        },
        ParamTy::OneOf(set) => match pm.value.as_int() {
            Some(i) if set.contains(&i) => Ok(()),
            _ => {
                let list: Vec<String> = set.iter().map(i64::to_string).collect();
                err(format!(
                    "`{name}` of `{}` must be one of {}",
                    id.id,
                    list.join(", ")
                ))
            }
        },
        ParamTy::Number => match pm.value.as_f64() {
            Some(x) if x > 0.0 && x.is_finite() => Ok(()),
            _ => err(format!("`{name}` of `{}` must be a positive number", id.id)),
        },
        ParamTy::Ident(allowed) => match pm.value.as_ident() {
            Some(s) if allowed.is_empty() || allowed.contains(&s) => Ok(()),
            _ => err(format!(
                "`{name}` of `{}` must be {}",
                id.id,
                if allowed.is_empty() {
                    "an identifier".to_string()
                } else {
                    format!("one of {}", allowed.join(", "))
                }
            )),
        },
        ParamTy::Rho => RhoPolicy::from_value(&pm.value)
            .map(|_| ())
            .or_else(|e| err(e.to_string())),
        ParamTy::Sizing => SegmentRule::from_value(&pm.value)
            .map(|_| ())
            .or_else(|e| err(e.to_string())),
        ParamTy::Bool => match pm.value {
            Value::Bool(_) => Ok(()),
            _ => err(format!("`{name}` of `{}` must be `true` or `false`", id.id)),
        },
    }
}

//! The compatibility matrix. Evaluation never builds a scheme: an adapter expression is folded
//! through the compiler functors over the leaf's facts at a reference store size, then checked against the
//! construction and the PIR.
use crate::entry::{AdapterShape, DecodeKind, ShapeHint};
use crate::params::ParamMap;
use crate::registry::Registry;
use keyword_pir_core::{Caps, ConstructionKind, Error, MISALIGNED_TEXT, Result};
use keyword_pir_erased::AdapterCaps;
use std::fmt;

/// An adapter expression `ident{params}(inner)` as the registry folds it: a leaf adapter, or a compiler applied to
/// `inner`. (The text grammar and its parser belong to the recipe crate, whose `ExprNode` is the parsed text;
/// this is the registry's form, with parameters as a [`ParamMap`].)
#[derive(Clone, Debug, PartialEq)]
pub struct ExprNode {
    /// Entry id.
    pub id: String,
    /// Parameters as written.
    pub params: ParamMap,
    /// The argument of a compiler.
    pub inner: Option<Box<ExprNode>>,
}

/// The name of [`ExprNode`] before it was renamed to tell it from the recipe crate's `AdapterExpr`.
#[deprecated(
    since = "0.1.0",
    note = "renamed `ExprNode`; `keyword_pir_recipe::AdapterExpr` is the parsed text"
)]
pub type AdapterExpr = ExprNode;

impl ExprNode {
    /// A leaf adapter.
    pub fn leaf(id: &str, params: ParamMap) -> Self {
        ExprNode {
            id: id.to_string(),
            params,
            inner: None,
        }
    }

    /// Apply the compiler `id` to `self`.
    #[must_use]
    pub fn wrap(self, id: &str, params: ParamMap) -> Self {
        ExprNode {
            id: id.to_string(),
            params,
            inner: Some(Box::new(self)),
        }
    }

    /// The innermost expression (the leaf).
    pub fn root(&self) -> &ExprNode {
        self.inner.as_deref().map_or(self, ExprNode::root)
    }

    /// The nodes from outermost to innermost, each spelled without its argument.
    pub fn chain(&self) -> Vec<String> {
        let mut v = vec![self.node()];
        if let Some(i) = &self.inner {
            v.extend(i.chain());
        }
        v
    }

    fn node(&self) -> String {
        if self.params.is_empty() {
            self.id.clone()
        } else {
            format!("{}{{{}}}", self.id, self.params)
        }
    }
}

impl fmt::Display for ExprNode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.node())?;
        if let Some(i) = &self.inner {
            write!(f, "({i})")?;
        }
        Ok(())
    }
}

/// The facts the matrix reads about an adapter expression.
#[derive(Clone, Debug, PartialEq)]
pub struct AdapterDesc {
    /// Canonical spelling.
    pub spelling: String,
    /// The leaf adapter's id.
    pub root: String,
    /// Shape of the value.
    pub shape: AdapterShape,
    /// Marker capabilities.
    pub caps: AdapterCaps,
    /// Decode kind.
    pub decode: DecodeKind,
    /// Probes per key, if known.
    pub d: Option<u32>,
    /// Segment length at the reference size, if windowed.
    pub tau: Option<f64>,
    /// True if all `d` probes of every key land in one slot of a multi-record answer (always false in v1).
    pub slot_aligned: bool,
    /// The matrix shape a linear adapter produces.
    pub hint: Option<ShapeHint>,
}

/// The stable codes of the compatibility matrix (`docs/compat-matrix.md`). `ProbeNeeded` is this implementation's name for the cell the table
/// prints as a bare `no` when a linear adapter meets a probe construction.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Code {
    /// `E-PARTITE-NEEDED`.
    PartiteNeeded,
    /// `E-LINEAR-NEEDED`.
    LinearNeeded,
    /// `E-PROBE-NEEDED`.
    ProbeNeeded,
    /// `E-ADDITIVE-NEEDED`.
    AdditiveNeeded,
    /// `E-MERGE-PICK`: the decode picks.
    MergePick,
    /// `E-MERGE-COEF`: the coefficients depend on the key (D26).
    MergeCoef,
    /// `E-ALIGN`: the text of `Error::Misaligned`.
    Align,
    /// `E-TAU`: a window (of one cell) is needed.
    Tau,
    /// `E-SUMDECODE`.
    SumDecode,
    /// `E-SHAPE`: a matrix shape the PIR serves badly.
    Shape,
    /// `E-UNSERVABLE`.
    Unservable,
}

impl Code {
    /// The stable spelling.
    pub const fn as_str(self) -> &'static str {
        match self {
            Code::PartiteNeeded => "E-PARTITE-NEEDED",
            Code::LinearNeeded => "E-LINEAR-NEEDED",
            Code::ProbeNeeded => "E-PROBE-NEEDED",
            Code::AdditiveNeeded => "E-ADDITIVE-NEEDED",
            Code::MergePick => "E-MERGE-PICK",
            Code::MergeCoef => "E-MERGE-COEF",
            Code::Align => "E-ALIGN",
            Code::Tau => "E-TAU",
            Code::SumDecode => "E-SUMDECODE",
            Code::Shape => "E-SHAPE",
            Code::Unservable => "E-UNSERVABLE",
        }
    }
}

impl fmt::Display for Code {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// A matrix cell.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cell {
    /// Valid, and a zoo recipe exists.
    Ok,
    /// Valid, no zoo recipe.
    OkStar,
    /// Valid with a caveat (the verdict carries the code).
    Cond,
    /// Invalid (the verdict carries the code).
    No,
}

/// The result of evaluating one triple.
#[derive(Clone, Debug, PartialEq)]
pub struct Verdict {
    /// The cell.
    pub cell: Cell,
    /// The code of a `Cond` or `No`.
    pub code: Option<Code>,
    /// Human-readable reason; for `E-ALIGN` exactly `keyword_pir_core::MISALIGNED_TEXT`.
    pub detail: String,
    /// The zoo recipe of an `Ok` cell.
    pub recipe: Option<String>,
    /// True for a `d = 1` adapter, where generic, partite and homomorphic coincide.
    pub degenerate: bool,
}

impl Verdict {
    /// True for every cell except `No`.
    pub fn is_valid(&self) -> bool {
        self.cell != Cell::No
    }

    fn no(code: Code, detail: String) -> Self {
        Verdict {
            cell: Cell::No,
            code: Some(code),
            detail,
            recipe: None,
            degenerate: false,
        }
    }
}

impl fmt::Display for Verdict {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match (self.cell, self.code) {
            (Cell::Ok, _) => f.write_str("ok"),
            (Cell::OkStar, _) => f.write_str("ok*"),
            (Cell::Cond, Some(c)) => write!(f, "cond {c}"),
            (Cell::No, Some(c)) => write!(f, "no {c}"),
            (Cell::Cond, None) => f.write_str("cond"),
            (Cell::No, None) => f.write_str("no"),
        }
    }
}

/// A compiler requirement the input does not meet: the code and its text.
type Failure = (Code, String);

/// The text of a refusal. `who` names what imposes the requirement, in the words of the sentence: a compiler
/// (`` `interleave` ``) or a construction (``the `generic` construction``); only `E-PROBE-NEEDED` uses it.
fn detail_for(code: Code, d: &AdapterDesc, who: &str) -> String {
    let s = &d.spelling;
    match code {
        Code::PartiteNeeded => {
            format!(
                "the construction needs a Partite adapter; `{s}` is not (wrap a windowed adapter in interleave)"
            )
        }
        Code::LinearNeeded => format!("Sigma_lane needs a LinearAdapter; `{s}` is not one"),
        Code::ProbeNeeded => {
            let what = match d.shape {
                AdapterShape::Probe => "a probe adapter",
                AdapterShape::Linear => "a linear adapter",
                AdapterShape::LaneStructure => "a lane structure",
            };
            format!("{who} needs a probe adapter; `{s}` is {what}")
        }
        Code::AdditiveNeeded => "Sigma_hom needs an additive PIR (Agg and Recover*)".to_string(),
        Code::MergePick => format!("Sigma_hom needs a key-free Merge; `{s}` decodes by a pick"),
        Code::MergeCoef => {
            format!(
                "Sigma_hom needs a key-free Merge (all coefficients 1); the coefficients of `{s}` depend on the key"
            )
        }
        Code::Align => MISALIGNED_TEXT.to_string(),
        Code::Tau => format!(
            "a window with tau = 1 (or any window, for interleave) is needed; `{s}` has tau {:?}",
            d.tau
        ),
        Code::SumDecode => format!("`{s}` does not decode by a sum"),
        Code::Shape => format!(
            "the matrix `{s}` produces is a shape this PIR serves badly (it runs, but loses its advantage)"
        ),
        Code::Unservable => "the PIR cannot serve this combination".to_string(),
    }
}

/// The code of a missing adapter capability (`name` as `AdapterCaps::first_missing` spells it). `pick_decode` is
/// true when the adapter decodes by a pick: a missing `mergeable` is then `E-MERGE-PICK`, else `E-MERGE-COEF`. The
/// matrix reads it from the entry's `DecodeKind`, the erased build from the adapter's `PICK_DECODE` flag; this is
/// the one rule both apply.
pub fn code_for_missing(name: &str, pick_decode: bool) -> Code {
    match name {
        "partite" => Code::PartiteNeeded,
        "windowed" | "unit-windowed" => Code::Tau,
        "sum-decode" => Code::SumDecode,
        "mergeable" if pick_decode => Code::MergePick,
        "mergeable" => Code::MergeCoef,
        _ => Code::Unservable,
    }
}

/// The code of an input that is not of the shape a compiler or construction wants.
pub fn shape_code(wanted: AdapterShape) -> Code {
    match wanted {
        AdapterShape::Probe => Code::ProbeNeeded,
        AdapterShape::Linear => Code::LinearNeeded,
        AdapterShape::LaneStructure => Code::Unservable,
    }
}

impl Registry {
    /// Fold `expr` through the compiler functors. A compiler whose requirements the input does not meet is
    /// `Ok(Err((code, detail)))`, which the matrix prints as `no`.
    ///
    /// # Errors
    /// [`Error::InvalidParams`] for an unknown id or an invalid parameter.
    pub fn resolve(
        &self,
        expr: &ExprNode,
        ref_m: u64,
    ) -> Result<std::result::Result<AdapterDesc, Failure>> {
        self.resolve_in(expr, ref_m, None)
    }

    /// `resolve`, knowing the input shape of the compiler directly above. A leaf that is not of that shape but
    /// names a `lane_twin` resolves to the twin (D99); the canonical spelling is unchanged.
    fn resolve_in(
        &self,
        expr: &ExprNode,
        ref_m: u64,
        above: Option<AdapterShape>,
    ) -> Result<std::result::Result<AdapterDesc, Failure>> {
        let spelling = expr.to_string();
        let Some(inner) = &expr.inner else {
            let mut e = self
                .adapter(&expr.id)
                .ok_or_else(|| Error::invalid(format!("unknown adapter `{}`", expr.id)))?;
            if above == Some(AdapterShape::LaneStructure) && e.shape != AdapterShape::LaneStructure
            {
                if let Some(twin) = e.lane_twin {
                    e = self.adapter(twin).ok_or_else(|| {
                        Error::invalid(format!("unknown lane twin `{twin}` of `{}`", expr.id))
                    })?;
                }
            }
            let p = expr.params.resolve(e.params)?;
            return Ok(Ok(AdapterDesc {
                spelling,
                root: expr.id.clone(),
                shape: e.shape,
                caps: e.caps,
                decode: e.decode,
                d: e.probes.eval(&p),
                tau: e.tau.eval(ref_m),
                slot_aligned: false,
                hint: None,
            }));
        };
        let c = self
            .compiler(&expr.id)
            .ok_or_else(|| Error::invalid(format!("unknown compiler `{}`", expr.id)))?;
        let p = expr.params.resolve(c.params)?;
        let mut d = match self.resolve_in(inner, ref_m, Some(c.sig.input))? {
            Ok(d) => d,
            Err(f) => return Ok(Err(f)),
        };
        let who = format!("`{}`", expr.id);
        let fail = |code: Code, d: &AdapterDesc| Ok(Err((code, detail_for(code, d, &who))));
        if d.shape != c.sig.input {
            if c.sig.input == AdapterShape::LaneStructure {
                let detail = format!(
                    "`{}` needs a lane structure; `{}` is not one and has no lane twin",
                    expr.id, d.spelling
                );
                return Ok(Err((Code::Unservable, detail)));
            }
            return fail(shape_code(c.sig.input), &d);
        }
        if let Some(name) = d.caps.first_missing(c.sig.requires) {
            return fail(code_for_missing(name, d.decode == DecodeKind::Pick), &d);
        }
        for pr in c.sig.predicates {
            let holds = match pr {
                crate::entry::Predicate::UnitTau => d.caps.contains(AdapterCaps::UNIT_WINDOWED),
                crate::entry::Predicate::DAtLeast(n) => d.d.is_some_and(|v| v >= *n),
            };
            if !holds {
                let code = match pr {
                    crate::entry::Predicate::UnitTau => Code::Tau,
                    crate::entry::Predicate::DAtLeast(_) => Code::Unservable,
                };
                return fail(code, &d);
            }
        }
        d.caps = c.sig.out_caps(d.caps);
        d.shape = c.sig.output;
        d.spelling = spelling;
        (c.refine)(&p, &mut d);
        Ok(Ok(d))
    }

    /// Evaluate one triple `(construction, PIR id, adapter expression)` at the reference store size `ref_m`.
    ///
    /// # Errors
    /// [`Error::InvalidParams`] for a construction that is not registered, an unknown PIR id, or what
    /// [`Registry::resolve`] returns; a refused combination is `Ok` with a `no` verdict.
    pub fn evaluate(
        &self,
        kind: ConstructionKind,
        pir: &str,
        expr: &ExprNode,
        ref_m: u64,
    ) -> Result<Verdict> {
        let cons = self
            .construction(kind)
            .ok_or_else(|| Error::invalid(format!("construction {kind:?} is not registered")))?;
        let pir_e = self
            .pir(pir)
            .ok_or_else(|| Error::invalid(format!("unknown PIR `{pir}`")))?;
        let d = match self.resolve(expr, ref_m)? {
            Ok(d) => d,
            Err((code, detail)) => return Ok(Verdict::no(code, detail)),
        };
        let who = format!("the `{}` construction", cons.meta.id);
        let no = |code: Code| Ok(Verdict::no(code, detail_for(code, &d, &who)));
        if !pir_e.caps.contains(cons.pir_requires) {
            return no(
                if cons.pir_requires.contains(Caps::ADDITIVE)
                    && !pir_e.caps.contains(Caps::ADDITIVE)
                {
                    Code::AdditiveNeeded
                } else {
                    Code::Unservable
                },
            );
        }
        if d.shape != cons.adapter_requires.shape {
            return no(shape_code(cons.adapter_requires.shape));
        }
        if let Some(name) = d.caps.first_missing(cons.adapter_requires.caps) {
            return no(code_for_missing(name, d.decode == DecodeKind::Pick));
        }
        if kind == ConstructionKind::Homomorphic
            && pir_e.caps.contains(Caps::SAME_SLOT_MERGE)
            && !d.slot_aligned
        {
            return no(Code::Align);
        }
        let degenerate = d.d == Some(1) && kind != ConstructionKind::Linear;
        if kind == ConstructionKind::Linear {
            if let Some(h) = d.hint {
                if !pir_e.serves.contains(h.support()) {
                    return Ok(Verdict {
                        cell: Cell::Cond,
                        code: Some(Code::Shape),
                        detail: detail_for(Code::Shape, &d, &who),
                        recipe: None,
                        degenerate,
                    });
                }
            }
        }
        let spelling = d.spelling.clone();
        let recipe = self
            .zoo()
            .iter()
            .find(|z| z.construction == kind && z.pir == pir && z.expr == spelling)
            .map(|z| z.recipe.clone());
        Ok(Verdict {
            cell: if recipe.is_some() {
                Cell::Ok
            } else {
                Cell::OkStar
            },
            code: None,
            detail: String::new(),
            recipe,
            degenerate,
        })
    }
}

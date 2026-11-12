//! `assemble` (`07` section 2.3): build a keyword PIR from a construction, an erased PIR and an adapter
//! expression, at run time.
//!
//! The expression is evaluated through the compiler functors: a compiler applied to an erased adapter is the typed
//! compiler over the matching checked newtype (`Interleave<DynWindowedMergeable>`, ...), re-erased with the
//! capabilities its signature gives. The pair is then wrapped in the reduction the construction names. Nothing
//! here consults the compatibility matrix: a combination the matrix calls `no` fails inside the erased build,
//! with the same stable code (layer 4 of D33 compares the two).
//!
//! # Decode kinds
//!
//! The checked newtypes of the erased crate carry at most one decode kind next to `Windowed` or `Partite`. An
//! adapter with both pick and sum decode (`hashbins`, `mphf`) is therefore wrapped by a compiler on its sum side,
//! and the result does not declare `PickDecode`. No compiler and no construction requires `PickDecode`, so no
//! combination is lost; the declared capabilities of such a result are a subset of the functor rule.
use crate::construction_kind;
use crate::convert::{rho_policy, to_registry_expr, uint};
use keyword_pir_compose::{
    GenericReduction, HomomorphicReduction, Interleave, LanePlacement, LanePublic, LinearReduction,
    OneLane, OneLanePublic, PartiteReduction, RowShape, Stack, StackPublic, WholeRows,
    WholeRowsPublic,
};
use keyword_pir_core::lane::RhoPolicy;
use keyword_pir_core::{
    Adapter, AdditivePir, ConstructionKind, Error, ErrorKind, LinearAnswerPir, Result,
    UnitWindowed, Windowed,
};
use keyword_pir_erased::{
    AdapterCaps, AsDynAdapter, DynAdapter, DynAdapterAny, DynLaneStructure, DynLinearAdapter,
    DynMergeable, DynPartite, DynPartiteMergeable, DynPartitePick, DynPir, DynPublic, DynSum,
    DynUnitWindowedPick, DynUnitWindowedSum, DynWindowed, DynWindowedMergeable, DynWindowedPick,
    DynWindowedSum, EraseBound, ErasedKeywordPir, erase_adapter,
};
use keyword_pir_recipe::{PirKind, Profile, ResolvedRecipe};
use keyword_pir_registry::{
    AdapterExpr, AdapterShape, Code, ParamMap, Registry, code_for_missing, shape_code,
};
use std::fmt;

/// The row policy of the hash-lane, first-fit (capped) and single-lane arms, which carry no `rho`: the fit starts
/// at 95 percent load and grows by half a percent, up to 16 times, until no key is left unplaced (the zoo's
/// `HASHLANE_RHO`, D98).
pub const FIXED_LANE_RHO: RhoPolicy = RhoPolicy::TargetLoadNoBump {
    load: 0.95,
    step: 0.005,
    max_retries: 16,
};

/// The capability named by the refusal of `profile = "fast"` (no recipe path selects `KernelProfile::Fast`).
const FAST_PROFILE: &str = "profile fast (no path from a recipe to the fast kernel)";

/// Why an assembly failed: the underlying error and, when the failure is one of the matrix's refusals, its stable
/// code.
#[derive(Debug)]
pub struct AssembleError {
    /// The matrix code of a refused combination (`None` for a bad parameter or a build failure).
    pub code: Option<Code>,
    /// The error.
    pub source: Error,
}

impl AssembleError {
    fn coded(code: Code, source: Error) -> Self {
        AssembleError {
            code: Some(code),
            source,
        }
    }
}

impl From<Error> for AssembleError {
    fn from(source: Error) -> Self {
        AssembleError { code: None, source }
    }
}

impl fmt::Display for AssembleError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.code {
            Some(c) => write!(f, "{c}: {}", self.source),
            None => write!(f, "{}", self.source),
        }
    }
}

impl std::error::Error for AssembleError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&self.source)
    }
}

type Res<T> = std::result::Result<T, AssembleError>;

/// An evaluated adapter expression.
#[derive(Clone, Debug)]
pub enum AdapterValue {
    /// An adapter with probes.
    Probe(DynAdapter),
    /// A linear adapter.
    Linear(DynLinearAdapter),
    /// A lane structure and the fingerprint width its placement will use (the leaf's `f`).
    Lane(DynLaneStructure, u32),
}

impl AdapterValue {
    fn shape(&self) -> AdapterShape {
        match self {
            AdapterValue::Probe(_) => AdapterShape::Probe,
            AdapterValue::Linear(_) => AdapterShape::Linear,
            AdapterValue::Lane(..) => AdapterShape::LaneStructure,
        }
    }
}

/// The code of a missing adapter capability: the matrix's rule, applied to the erased adapter's flags.
fn cap_code(missing: &str, have: AdapterCaps) -> Code {
    code_for_missing(missing, have.contains(AdapterCaps::PICK_DECODE))
}

/// Run a checked conversion; its `Unsupported{capability}` becomes the matrix code.
fn checked<T>(have: AdapterCaps, r: Result<T>) -> Res<T> {
    r.map_err(|e| match e {
        Error::Unsupported { capability } => AssembleError::coded(cap_code(capability, have), e),
        e => AssembleError::from(e),
    })
}

fn wrong_shape(wanted: AdapterShape, got: &AdapterValue, who: &str) -> AssembleError {
    let text = match wanted {
        AdapterShape::LaneStructure => {
            format!("`{who}` needs a lane structure; the argument is not one and has no lane twin")
        }
        _ => format!(
            "`{who}` needs a {wanted:?} adapter; the argument is a {:?}",
            got.shape()
        ),
    };
    AssembleError::coded(shape_code(wanted), Error::invalid(text))
}

fn probe(v: AdapterValue, who: &str) -> Res<DynAdapter> {
    match v {
        AdapterValue::Probe(a) => Ok(a),
        other => Err(wrong_shape(AdapterShape::Probe, &other, who)),
    }
}

// ---- binding the parts of a public ----
//
// A compiler's `Public` nests the `DynPublic` of the adapter it wraps (`Wire::decode` leaves it raw), so the
// erased adapter built over it carries a hook that binds that part with the inner adapter, and the keyword-level
// object a hook that binds the adapter's and the PIR's parts (`EraseBound`). That is what makes
// `ErasedKeywordPir::bind_public` work on an assembled scheme.

fn bind_interleave<W>(a: &Interleave<W>, pp: &mut DynPublic) -> Result<()>
where
    W: Windowed + AsDynAdapter + Adapter<Public = DynPublic>,
{
    *pp = a.inner().dyn_adapter().bind(pp)?;
    Ok(())
}

fn bind_stack<W>(a: &Stack<W>, pp: &mut StackPublic<DynPublic>) -> Result<()>
where
    W: AsDynAdapter + Adapter<Public = DynPublic>,
{
    pp.inner = a.inner().dyn_adapter().bind(&pp.inner)?;
    Ok(())
}

fn bind_onelane<W>(a: &OneLane<W>, pp: &mut OneLanePublic<DynPublic>) -> Result<()>
where
    W: AsDynAdapter + keyword_pir_core::SumDecode<Public = DynPublic>,
{
    pp.inner = a.inner().dyn_adapter().bind(&pp.inner)?;
    Ok(())
}

fn bind_wholerows<W>(a: &WholeRows<W>, pp: &mut WholeRowsPublic<DynPublic>) -> Result<()>
where
    W: AsDynAdapter + UnitWindowed + Adapter<Public = DynPublic>,
{
    pp.inner = a.inner().dyn_adapter().bind(&pp.inner)?;
    Ok(())
}

fn bind_laneplace(
    a: &LanePlacement<DynLaneStructure>,
    pp: &mut LanePublic<DynPublic>,
) -> Result<()> {
    pp.inner = a.structure().bind(&pp.inner)?;
    Ok(())
}

fn bind_all(pir: &DynPir, pps: &mut [DynPublic]) -> Result<()> {
    for pp in pps {
        *pp = pir.bind(pp)?;
    }
    Ok(())
}

// ---- the compilers over the erased adapters ----

fn interleave(a: DynAdapter) -> Res<DynAdapter> {
    let c = a.caps();
    Ok(if c.contains(AdapterCaps::MERGEABLE) {
        let w = checked(c, DynWindowedMergeable::try_new(a))?;
        erase_adapter(Interleave::new(w))
            .bind_parts(bind_interleave)
            .partite()
            .mergeable()
            .finish()
    } else if c.contains(AdapterCaps::SUM_DECODE) {
        let w = checked(c, DynWindowedSum::try_new(a))?;
        erase_adapter(Interleave::new(w))
            .bind_parts(bind_interleave)
            .partite()
            .sum_decode()
            .finish()
    } else if c.contains(AdapterCaps::PICK_DECODE) {
        let w = checked(c, DynWindowedPick::try_new(a))?;
        erase_adapter(Interleave::new(w))
            .bind_parts(bind_interleave)
            .partite()
            .pick_decode()
            .finish()
    } else {
        let w = checked(c, DynWindowed::try_new(a))?;
        erase_adapter(Interleave::new(w))
            .bind_parts(bind_interleave)
            .partite()
            .finish()
    })
}

fn stack(a: DynAdapter) -> Res<DynAdapter> {
    let c = a.caps();
    Ok(if c.contains(AdapterCaps::MERGEABLE) {
        let w = checked(c, DynMergeable::try_new(a))?;
        erase_adapter(Stack::new(w))
            .bind_parts(bind_stack)
            .mergeable()
            .finish()
    } else if c.contains(AdapterCaps::SUM_DECODE) {
        let w = checked(c, DynSum::try_new(a))?;
        erase_adapter(Stack::new(w))
            .bind_parts(bind_stack)
            .sum_decode()
            .finish()
    } else if c.contains(AdapterCaps::PICK_DECODE) {
        // A pick-decode adapter is partite (scf) or windowed (pla) in v1; the erased crate has newtypes for both.
        if c.contains(AdapterCaps::PARTITE) {
            let w = checked(c, DynPartitePick::try_new(a))?;
            erase_adapter(Stack::new(w))
                .bind_parts(bind_stack)
                .pick_decode()
                .finish()
        } else {
            let w = checked(c, DynWindowedPick::try_new(a))?;
            erase_adapter(Stack::new(w))
                .bind_parts(bind_stack)
                .pick_decode()
                .finish()
        }
    } else {
        erase_adapter(Stack::new(a)).bind_parts(bind_stack).finish()
    })
}

fn onelane(a: DynAdapter) -> Res<DynLinearAdapter> {
    let c = a.caps();
    let s = checked(c, DynSum::try_new(a))?;
    Ok(DynLinearAdapter::with_parts(OneLane::new(s), bind_onelane))
}

fn wholerows(a: DynAdapter, p: &ParamMap) -> Res<DynLinearAdapter> {
    let c = a.caps();
    let shape = match p.str("shape") {
        Some("kpir") => RowShape::Kpir,
        Some("tight") => RowShape::Tight,
        other => {
            return Err(
                Error::invalid(format!("wholerows shape {other:?} is not kpir or tight")).into(),
            );
        }
    };
    let slack = match p.int("slack") {
        Some(s) if s >= 0 => u32::try_from(s).map_err(|_| Error::invalid("wholerows slack"))?,
        _ => u32::from(shape == RowShape::Kpir),
    };
    Ok(if c.contains(AdapterCaps::PICK_DECODE) {
        let w = checked(c, DynUnitWindowedPick::try_new(a))?;
        DynLinearAdapter::with_parts(WholeRows::new(w, shape, slack)?, bind_wholerows)
    } else {
        let w = checked(c, DynUnitWindowedSum::try_new(a))?;
        DynLinearAdapter::with_parts(WholeRows::new(w, shape, slack)?, bind_wholerows)
    })
}

fn lane_placement(id: &str, p: &ParamMap, s: DynLaneStructure, f: u32) -> Res<DynLinearAdapter> {
    let placed = match id {
        "anylane" => {
            let rho = rho_policy(p.str("rho").unwrap_or("fit_square(0.99)"))?;
            LanePlacement::any_lane(s, uint(p, "eta")?, uint(p, "l0")?, rho)?
        }
        "hashlane" => LanePlacement::hash_lane(s, uint(p, "lanes")?, FIXED_LANE_RHO)?,
        "firstfit" => match uint(p, "cap")? {
            0 => LanePlacement::first_fit(s, None, RhoPolicy::FitSquare { fill: 0.99 })?,
            cap => LanePlacement::first_fit(s, Some(cap), FIXED_LANE_RHO)?,
        },
        "single" => LanePlacement::single(s, FIXED_LANE_RHO)?,
        other => return Err(Error::invalid(format!("`{other}` is not a lane compiler")).into()),
    };
    Ok(DynLinearAdapter::with_parts(
        placed.with_fingerprint_bits(f)?,
        bind_laneplace,
    ))
}

/// Evaluate `expr` through the registry's entries. `above` is the compiler directly above and its input shape (it
/// selects a leaf's lane twin, D99).
fn eval(
    reg: &Registry,
    expr: &AdapterExpr,
    above: Option<(&str, AdapterShape)>,
) -> Res<AdapterValue> {
    let Some(inner) = &expr.inner else {
        let mut e = reg
            .adapter(&expr.id)
            .ok_or_else(|| Error::invalid(format!("unknown adapter `{}`", expr.id)))?;
        if let Some((who, AdapterShape::LaneStructure)) = above {
            if e.shape == AdapterShape::LaneStructure {
                // already a lane structure
            } else if let Some(twin) = e.lane_twin {
                e = reg
                    .adapter(twin)
                    .ok_or_else(|| Error::invalid(format!("unknown lane twin `{twin}`")))?;
            } else {
                return Err(AssembleError::coded(
                    Code::Unservable,
                    Error::invalid(format!(
                        "`{who}` needs a lane structure; `{}` has no lane twin",
                        expr.id
                    )),
                ));
            }
        }
        let p = expr.params.resolve(e.params)?;
        return Ok(match (e.build)(&p)? {
            DynAdapterAny::Probe(a) => AdapterValue::Probe(a),
            DynAdapterAny::Linear(l) => AdapterValue::Linear(l),
            DynAdapterAny::Lane(s) => {
                let f = match p.int("f") {
                    None => 64,
                    Some(f) => u32::try_from(f)
                        .map_err(|_| Error::invalid(format!("fingerprint width f = {f}")))?,
                };
                AdapterValue::Lane(s, f)
            }
        });
    };
    let c = reg
        .compiler(&expr.id)
        .ok_or_else(|| Error::invalid(format!("unknown compiler `{}`", expr.id)))?;
    let p = expr.params.resolve(c.params)?;
    let v = eval(reg, inner, Some((&expr.id, c.sig.input)))?;
    if v.shape() != c.sig.input {
        return Err(wrong_shape(c.sig.input, &v, &expr.id));
    }
    Ok(match (expr.id.as_str(), v) {
        ("interleave", AdapterValue::Probe(a)) => AdapterValue::Probe(interleave(a)?),
        ("stack", AdapterValue::Probe(a)) => AdapterValue::Probe(stack(a)?),
        ("onelane", AdapterValue::Probe(a)) => AdapterValue::Linear(onelane(a)?),
        ("wholerows", AdapterValue::Probe(a)) => AdapterValue::Linear(wholerows(a, &p)?),
        (id @ ("anylane" | "hashlane" | "firstfit" | "single"), AdapterValue::Lane(s, f)) => {
            AdapterValue::Linear(lane_placement(id, &p, s, f)?)
        }
        (id, v) => {
            return Err(Error::invalid(format!(
                "the compiler `{id}` is not wired for a {:?} argument",
                v.shape()
            ))
            .into());
        }
    })
}

/// Evaluate an adapter expression into an erased adapter, without a PIR.
///
/// # Errors
/// [`AssembleError`] with the matrix code when a compiler's requirement is not met, or an invalid parameter.
pub fn assemble_adapter(reg: &Registry, expr: &AdapterExpr) -> Res<AdapterValue> {
    eval(reg, expr, None)
}

fn reduction_error(e: Error) -> AssembleError {
    match e.kind() {
        ErrorKind::Misaligned => AssembleError::coded(Code::Align, e),
        ErrorKind::Unsupported => {
            let code = match &e {
                Error::Unsupported {
                    capability: "additive",
                } => Code::AdditiveNeeded,
                _ => Code::Unservable,
            };
            AssembleError::coded(code, e)
        }
        _ => AssembleError::from(e),
    }
}

fn kind_name(k: ConstructionKind) -> &'static str {
    match k {
        ConstructionKind::Generic => "generic",
        ConstructionKind::Partite => "partite",
        ConstructionKind::Homomorphic => "homomorphic",
        ConstructionKind::Linear => "linear",
        _ => "construction",
    }
}

/// Assemble the keyword PIR of `(kind, pir, expr)`.
///
/// # Errors
/// [`AssembleError`]: the matrix's code for a refused combination (the erased build refuses it with the same
/// code the matrix predicts), or the underlying error of an invalid parameter.
pub fn assemble(
    reg: &Registry,
    kind: ConstructionKind,
    pir: DynPir,
    expr: &AdapterExpr,
) -> Res<Box<dyn ErasedKeywordPir>> {
    let v = eval(reg, expr, None)?;
    let who = kind_name(kind);
    Ok(match kind {
        ConstructionKind::Generic => {
            let a = probe(v, who)?;
            Box::new(EraseBound::new(GenericReduction::new(pir, a), |k, pp| {
                pp.adapter = k.adapter().bind(&pp.adapter)?;
                pp.pir = k.pir().bind(&pp.pir)?;
                Ok(())
            }))
        }
        ConstructionKind::Partite => {
            let a = probe(v, who)?;
            let have = a.caps();
            let a = checked(have, DynPartite::try_new(a))?;
            Box::new(EraseBound::new(PartiteReduction::new(pir, a), |k, pp| {
                pp.adapter = k.adapter().dyn_adapter().bind(&pp.adapter)?;
                bind_all(k.pir(), &mut pp.pirs)
            }))
        }
        ConstructionKind::Homomorphic => {
            let a = probe(v, who)?;
            let have = a.caps();
            pir.additive_available().map_err(reduction_error)?;
            // `A: Partite + Mergeable`: name the first of these two that is missing (`try_new` also asks for the
            // sum decode that `Mergeable` implies, which would hide a pick adapter's `E-MERGE-PICK`).
            if let Some(name) =
                have.first_missing(AdapterCaps::PARTITE.union(AdapterCaps::MERGEABLE))
            {
                return Err(AssembleError::coded(
                    cap_code(name, have),
                    Error::unsupported(name),
                ));
            }
            let a = checked(have, DynPartiteMergeable::try_new(a))?;
            Box::new(EraseBound::new(
                HomomorphicReduction::new(pir, a).map_err(reduction_error)?,
                |k, pp| {
                    pp.adapter = k.adapter().dyn_adapter().bind(&pp.adapter)?;
                    bind_all(k.pir(), &mut pp.pirs)
                },
            ))
        }
        ConstructionKind::Linear => {
            let AdapterValue::Linear(l) = v else {
                return Err(wrong_shape(AdapterShape::Linear, &v, who));
            };
            pir.linear_available().map_err(reduction_error)?;
            Box::new(EraseBound::new(
                LinearReduction::new(pir, l).map_err(reduction_error)?,
                |k, pp| {
                    pp.adapter = k.adapter().bind(&pp.adapter)?;
                    pp.pir = k.pir().bind(&pp.pir)?;
                    Ok(())
                },
            ))
        }
        other => {
            return Err(Error::invalid(format!("construction {other:?} is not assembled")).into());
        }
    })
}

/// Build the erased PIR a catalogue entry names.
///
/// # Errors
/// [`Error::InvalidParams`] for an unknown id, a plan-only model (no `Setup`) or a bad parameter.
pub fn build_pir(reg: &Registry, id: &str, params: &ParamMap) -> Result<DynPir> {
    let e = reg
        .pir(id)
        .ok_or_else(|| Error::invalid(format!("unknown PIR `{id}`")))?;
    let build = e
        .build
        .ok_or_else(|| Error::invalid(format!("`{id}` is a plan-only model: it has no Setup")))?;
    build(&params.resolve(e.params)?)
}

/// The PIR parameters of a resolved recipe, as a registry map.
///
/// # Errors
/// [`Error::InvalidParams`] for a sweep. [`Error::Unsupported`] for `profile = "fast"`: nothing maps the
/// recipe's profile onto the LWE kernel, so a `fast` recipe would run the reference kernel under a `fast` label.
pub fn pir_params(r: &ResolvedRecipe) -> Result<ParamMap> {
    if r.profile == Profile::Fast {
        return Err(Error::unsupported(FAST_PROFILE));
    }
    let p = r
        .pir
        .as_ref()
        .ok_or_else(|| Error::invalid("a sweep has no PIR"))?;
    let mut m = ParamMap::new().with("kappa", i64::from(p.kappa));
    if p.kind != PirKind::Mock {
        m = m
            .with("n", i64::from(p.n.unwrap_or(0)))
            .with("shape", p.shape.to_string().as_str());
    }
    Ok(m)
}

/// Assemble the keyword PIR a resolved recipe names (the erased path, `path = dyn`).
///
/// # Errors
/// [`AssembleError`] as [`assemble()`]; a recipe with a hole (`?`) is an invalid-parameters error.
pub fn assemble_recipe(reg: &Registry, r: &ResolvedRecipe) -> Res<Box<dyn ErasedKeywordPir>> {
    let kind = construction_kind(
        r.construction
            .ok_or_else(|| Error::invalid("a sweep has no construction"))?,
    );
    let pir_id = r
        .pir
        .as_ref()
        .ok_or_else(|| Error::invalid("a sweep has no PIR"))?
        .kind
        .as_str();
    let expr = to_registry_expr(
        r.adapter
            .as_ref()
            .ok_or_else(|| Error::invalid("a sweep has no adapter expression"))?,
    )?;
    let pir = build_pir(reg, pir_id, &pir_params(r)?)?;
    assemble(reg, kind, pir, &expr)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::error::Error as _;

    #[test]
    fn the_additive_code_follows_the_capability_not_the_text() {
        let e = reduction_error(Error::unsupported("additive"));
        assert_eq!(e.code, Some(Code::AdditiveNeeded));
        // A message that merely mentions "additive" is not the additive capability.
        let e = reduction_error(Error::unsupported("non-additive hint"));
        assert_eq!(e.code, Some(Code::Unservable));
        let e = reduction_error(Error::unsupported("linear-answer"));
        assert_eq!(e.code, Some(Code::Unservable));
        let e = reduction_error(Error::invalid("additive"));
        assert_eq!(e.code, None);
    }

    #[test]
    fn the_assemble_error_exposes_its_source() {
        let e = AssembleError::coded(Code::Unservable, Error::unsupported("linear-answer"));
        let src = e.source().expect("source");
        assert!(src.to_string().contains("linear-answer"));
        assert!(AssembleError::from(Error::invalid("x")).source().is_some());
    }
}

//! The index PIRs of the catalogue: `frodo` and `simple`, both `LwePir` (params `kappa`, `n`, `shape`).
use crate::convert::uint;
use keyword_pir_core::{Caps, DbShape, Error, IndexPir, PlainSpace, Plan, Result};
use keyword_pir_erased::{DynPir, erase};
use keyword_pir_lwe::{Frodo, LwePir, LweScheme, ShapePolicy as LweShape, Simple};
use keyword_pir_recipe::{ShapePolicy, ValueError};
use keyword_pir_registry::{
    Cite, Maturity, ParamDefault, ParamMap, ParamSpec, ParamTy, Registry, ShapeSupport,
    declare_index_pir,
};
#[cfg(test)]
use keyword_pir_testkit::{additive_conformance, index_pir_conformance, linear_answer_conformance};

const LWE: &str = "keyword-pir-lwe";

/// Parameters of `frodo` and `simple` (the recipe's `[pir]` table). `kappa` is always explicit in a recipe
/// (D50); the default here is the paper's 9.
pub const LWE_PARAMS: &[ParamSpec] = &[
    ParamSpec {
        name: "kappa",
        ty: ParamTy::Int,
        default: ParamDefault::Int(9),
        range: Some((1, 16)),
        doc: "bits per matrix element; the plaintext space is Z_{2^kappa}",
        suggest: &[],
    },
    ParamSpec {
        name: "n",
        ty: ParamTy::Int,
        default: ParamDefault::Int(0),
        range: Some((0, 8192)),
        doc: "LWE dimension, at most 8192 (the LWE crate's limit); 0 is the scheme default (frodo 1566, simple 1275)",
        suggest: &[],
    },
    ParamSpec {
        name: "shape",
        ty: ParamTy::Str,
        default: ParamDefault::Str("auto"),
        range: None,
        doc: "matrix arrangement: auto (the flavor's default), one_per_row, square or lanes(L)",
        suggest: &[],
    },
];

/// The LWE PIR of a parameter map.
///
/// # Errors
/// [`Error::InvalidParams`] for a parameter outside its range.
pub fn lwe_pir<S: LweScheme>(p: &ParamMap) -> Result<LwePir<S>> {
    let p = p.resolve(LWE_PARAMS)?;
    let mut pir = LwePir::<S>::new(PlainSpace::pow2(uint(&p, "kappa")?)?)?;
    let n = uint(&p, "n")?;
    if n != 0 {
        pir = pir.with_lwe_dim(n);
    }
    let shape: ShapePolicy = p
        .str("shape")
        .unwrap_or("auto")
        .parse()
        .map_err(|e: ValueError| Error::invalid(e.to_string()))?;
    Ok(match shape {
        ShapePolicy::Auto => pir,
        ShapePolicy::OnePerRow => pir.with_shape(LweShape::OnePerRow),
        ShapePolicy::Square => pir.with_shape(LweShape::Square),
        ShapePolicy::Lanes(l) => pir.with_shape(LweShape::Lanes(l)),
    })
}

fn plan_lwe<S: LweScheme>(p: &ParamMap, shape: &DbShape) -> Result<Plan> {
    lwe_pir::<S>(p)?.plan(shape)
}

fn build_lwe<S: LweScheme>(p: &ParamMap) -> Result<DynPir> {
    Ok(erase(lwe_pir::<S>(p)?).additive().linear().finish())
}

/// The conformance instance: `n = 64` at the default `kappa`, so the zero-failure statistics apply.
#[cfg(test)]
fn tiny<S: LweScheme>() -> LwePir<S> {
    let space = PlainSpace::pow2(9).expect("kappa 9 is valid");
    LwePir::<S>::new(space)
        .expect("defaults are valid")
        .with_lwe_dim(64)
}

const FRODO_CITES: &[Cite] = &[Cite {
    key: "davidson2023frodopir",
}];
const SIMPLE_CITES: &[Cite] = &[Cite {
    key: "henzinger2023onesimple",
}];

declare_index_pir! {
    module: frodo_decl, ty: LwePir<Frodo>,
    id: "frodo", name: "FrodoPIR", maturity: Maturity::Reference, cites: FRODO_CITES,
    summary: "LWE index PIR with ternary secret and error; one record per matrix row by default",
    notes: "Additive and linear-answer. The default arrangement answers one record, so Sigma_hom needs no slot alignment.",
    crate_name: LWE,
    caps: [Additive, LinearAnswer], flags: Caps::NONE,
    serves: ShapeSupport::TALL.union(ShapeSupport::SQUARE),
    params: LWE_PARAMS, plan: plan_lwe::<Frodo>, build: Some(build_lwe::<Frodo>),
    ctor: tiny::<Frodo>(),
    conformance: [index_pir_conformance as frodo_index, additive_conformance as frodo_additive,
                  linear_answer_conformance as frodo_linear],
}

declare_index_pir! {
    module: simple_decl, ty: LwePir<Simple>,
    id: "simple", name: "SimplePIR", maturity: Maturity::Reference, cites: SIMPLE_CITES,
    summary: "LWE index PIR with Gaussian error; a near-square matrix by default",
    notes: "Additive and linear-answer. The default arrangement packs several records per answer, so Sigma_hom is refused with E-ALIGN.",
    crate_name: LWE,
    caps: [Additive, LinearAnswer], flags: Caps::SAME_SLOT_MERGE,
    serves: ShapeSupport::WIDE.union(ShapeSupport::SQUARE),
    params: LWE_PARAMS, plan: plan_lwe::<Simple>, build: Some(build_lwe::<Simple>),
    ctor: tiny::<Simple>(),
    conformance: [index_pir_conformance as simple_index, additive_conformance as simple_additive,
                  linear_answer_conformance as simple_linear],
}

/// Add `frodo` and `simple`.
///
/// # Errors
/// [`Error::InvalidParams`] on a duplicate id.
pub fn register(r: &mut Registry) -> Result<()> {
    frodo_decl::register(r)?;
    simple_decl::register(r)
}

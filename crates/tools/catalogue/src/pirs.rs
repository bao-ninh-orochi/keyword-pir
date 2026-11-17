//! The index PIRs of the catalogue: `frodo` and `simple`, both `LwePir` (params `kappa`, `n`, `shape`), and `rms24`
//! (params `kappa`, `lambda`, `backup_hints`).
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

/// The `rms24` entry. It lives in its own module so that its conformance hook (a local `index_pir_conformance!`
/// with the knobs of a stateful PIR) does not clash with the testkit macro the LWE declarations above import.
pub mod rms24 {
    use super::uint;
    use keyword_pir_core::{Caps, DbShape, IndexPir, Plan, Result};
    use keyword_pir_erased::{DynPir, erase};
    use keyword_pir_registry::{
        Cite, Maturity, ParamDefault, ParamMap, ParamSpec, ParamTy, ShapeSupport, declare_index_pir,
    };
    use keyword_pir_rms24::Rms24Pir;

    const RMS24: &str = "keyword-pir-rms24";

    /// Parameters of `rms24` (the recipe's `[pir]` table). A `0` means the scheme's default.
    pub const RMS24_PARAMS: &[ParamSpec] = &[
        ParamSpec {
            name: "kappa",
            ty: ParamTy::Int,
            default: ParamDefault::Int(9),
            range: Some((1, 16)),
            doc: "bits per cell element; the plaintext space is Z_{2^kappa}, a cell is the bit string of its elements",
            suggest: &[],
        },
        ParamSpec {
            name: "lambda",
            ty: ParamTy::Int,
            default: ParamDefault::Int(0),
            range: Some((0, 4096)),
            doc: "statistical parameter: regular hints = lambda * block size, per-query failure about e^(-lambda/2); 0 is the default (178, failure <= 2^-128); 80 is the paper's implementation, 128 the spec's default",
            suggest: &[],
        },
        ParamSpec {
            name: "backup_hints",
            ty: ParamTy::Int,
            default: ParamDefault::Int(0),
            range: Some((0, 1 << 30)),
            doc: "backup hints = queries per offline phase; 0 is the paper's default, half the regular hints (0.5 * lambda * block size)",
            suggest: &[],
        },
    ];

    /// The RMS24 PIR of a parameter map.
    ///
    /// # Errors
    /// [`keyword_pir_core::Error::InvalidParams`] for a parameter outside its range.
    pub fn rms24_pir(p: &ParamMap) -> Result<Rms24Pir> {
        let p = p.resolve(RMS24_PARAMS)?;
        let mut pir = Rms24Pir::new(uint(&p, "kappa")?)?;
        let lambda = uint(&p, "lambda")?;
        if lambda != 0 {
            pir = pir.with_lambda(lambda);
        }
        let backup = uint(&p, "backup_hints")?;
        if backup != 0 {
            pir = pir.with_backup_hints(backup);
        }
        Ok(pir)
    }

    fn plan_rms24(p: &ParamMap, shape: &DbShape) -> Result<Plan> {
        rms24_pir(p)?.plan(shape)
    }

    fn build_rms24(p: &ParamMap) -> Result<DynPir> {
        Ok(erase(rms24_pir(p)?).finish())
    }

    /// The conformance instance: the default `kappa`, `lambda` and budget.
    #[cfg(test)]
    fn tiny_rms24() -> Rms24Pir {
        Rms24Pir::new(9).expect("kappa 9 is valid")
    }

    /// The conformance hook of `rms24`: the testkit's `index_pir_conformance!` with the budget of a stateful PIR and
    /// the Tiny tier. The budget is that of the 7-cell database of the budget law, `ceil(lambda * block_size / 2)`
    /// with `lambda = 178` and `block_size = 4`. The tier is capped because the keyed client-secret law compares the
    /// first queries of two clients on that 7-cell database, where an RMS24 query has only 8 values: whether it passes
    /// depends on the seed of the tier (it passes at Tiny, see `crates/pir/rms24/tests/conformance.rs`). The macro
    /// has the testkit macro's name so that the declaration below finds it in its `conformance` list.
    #[cfg(test)]
    macro_rules! index_pir_conformance {
        ($suite:ident, $ctor:expr) => {
            keyword_pir_testkit::index_pir_conformance!(
                $suite,
                $ctor,
                stateful = 356,
                cap = keyword_pir_testkit::Tier::Tiny
            );
        };
    }

    const RMS24_CITES: &[Cite] = &[Cite {
        key: "ren2024rms24",
    }];

    declare_index_pir! {
        module: rms24_decl, ty: Rms24Pir,
        id: "rms24", name: "RMS24", maturity: Maturity::Experimental, cites: RMS24_CITES,
        summary: "Single-server client-preprocessing index PIR from a PRF: the client keeps hints, each query is sublinear",
        notes: "Stateful client: the offline phase streams the database once (not counted in the sizes) and serves a fixed number of queries, then returns Exhausted. Not additive, not linear-answer. A keyword query spends one hint per probe. Per-query failure <= 2^-128 at the default lambda 178.",
        crate_name: RMS24,
        caps: [], flags: Caps::STATEFUL_CLIENT,
        serves: ShapeSupport::TALL,
        params: RMS24_PARAMS, plan: plan_rms24, build: Some(build_rms24),
        ctor: tiny_rms24(),
        conformance: [index_pir_conformance as rms24_index],
    }
}

/// Add `frodo`, `simple` and `rms24`.
///
/// # Errors
/// [`Error::InvalidParams`] on a duplicate id.
pub fn register(r: &mut Registry) -> Result<()> {
    frodo_decl::register(r)?;
    simple_decl::register(r)?;
    rms24::rms24_decl::register(r)
}

//! The index PIRs of the catalogue: `frodo` and `simple`, both `LwePir` (params `kappa`, `n`, `shape`), `rms24`
//! (params `kappa`, `lambda`, `backup_hints`), `spiral` and `respire` (param `preset`) and `ypir` (params `kappa`, `preset`).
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

    /// The conformance hook of `rms24`: the testkit's `index_pir_conformance!` with the budget of a stateful PIR. The
    /// budget is that of the 7-cell database of the budget law, `ceil(lambda * block_size / 2)` with `lambda = 178` and
    /// `block_size = 4`. The macro has the testkit macro's name so that the declaration below finds it in its
    /// `conformance` list.
    #[cfg(test)]
    macro_rules! index_pir_conformance {
        ($suite:ident, $ctor:expr) => {
            keyword_pir_testkit::index_pir_conformance!(
                $suite,
                $ctor,
                stateful = 356,
                cap = keyword_pir_testkit::Tier::Small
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

/// The `spiral` entry: the client-keyed PIR of D144. It lives in its own module so that its conformance hook does
/// not clash with the testkit macro the LWE declarations above import.
pub mod spiral {
    use keyword_pir_core::{Caps, DbShape, Error, IndexPir, Plan, Result};
    use keyword_pir_erased::{DynPir, erase};
    use keyword_pir_registry::{
        Cite, Maturity, ParamDefault, ParamMap, ParamSpec, ParamTy, ShapeSupport, declare_index_pir,
    };
    use keyword_pir_spiral::SpiralPir;
    #[cfg(test)]
    use keyword_pir_testkit::index_pir_conformance;

    const SPIRAL: &str = "keyword-pir-spiral";

    /// Parameters of `spiral` (the recipe's `[pir]` table). There is no `kappa`: it is a field of the named
    /// configuration (`SpiralConfig::kappa`, with the gadget lengths and `q2` chosen for it), so a `kappa` of its own
    /// could not vary independently of `preset`.
    pub const SPIRAL_PARAMS: &[ParamSpec] = &[ParamSpec {
        name: "preset",
        ty: ParamTy::Str,
        default: ParamDefault::Str("l256"),
        range: None,
        doc: "named configuration: l256 (cells of 256 bytes, kappa 4), l1024 (cells of 1024 bytes, kappa 5) or tiny (a test set, kappa 8, not a deployment set)",
        suggest: &[],
    }];

    /// The Spiral PIR of a parameter map.
    ///
    /// # Errors
    /// [`Error::InvalidParams`] for a `preset` that is not `l256`, `l1024` or `tiny`.
    pub fn spiral_pir(p: &ParamMap) -> Result<SpiralPir> {
        let p = p.resolve(SPIRAL_PARAMS)?;
        match p.str("preset").unwrap_or("l256") {
            "l256" => Ok(SpiralPir::l256()),
            "l1024" => Ok(SpiralPir::l1024()),
            "tiny" => Ok(SpiralPir::tiny()),
            other => Err(Error::invalid(format!(
                "unknown spiral preset `{other}` (l256, l1024 or tiny)"
            ))),
        }
    }

    fn plan_spiral(p: &ParamMap, shape: &DbShape) -> Result<Plan> {
        spiral_pir(p)?.plan(shape)
    }

    fn build_spiral(p: &ParamMap) -> Result<DynPir> {
        Ok(erase(spiral_pir(p)?).finish())
    }

    const SPIRAL_CITES: &[Cite] = &[Cite {
        key: "menon2022spiral",
    }];

    // The conformance instance is the default preset (`l256`), not `tiny`: the declaration's wiring test plans with the
    // default parameters over the plain space of the instance, and `tiny` has `kappa = 8` against `l256`'s 4. The
    // crate's own `tests/conformance.rs` runs the laws on `tiny`; here they run on `l256` (about 3 s).
    declare_index_pir! {
        module: spiral_decl, ty: SpiralPir,
        id: "spiral", name: "Spiral", maturity: Maturity::Experimental, cites: SPIRAL_CITES,
        summary: "Single-server RLWE index PIR with no hint: the client uploads its evaluation keys once, each query is one ciphertext",
        notes: "Client-keyed (D144): setup draws the client's secret key and the server stores the evaluation keys derived from it, uploaded once and counted as upload_bytes, not in the public parameters. Hintless. Not additive and not linear-answer: no AdditivePir until a shared key exists. Ring degree d = 4096: a 128-bit claim from the full lattice estimator (D145), 244.8 bits for this lattice; the parameter sets are the ones of the d = 4096 study and meet 2^-40 in both correctness bounds.",
        crate_name: SPIRAL,
        caps: [], flags: Caps::HINTLESS.union(Caps::CLIENT_KEYS),
        serves: ShapeSupport::TALL,
        params: SPIRAL_PARAMS, plan: plan_spiral, build: Some(build_spiral),
        ctor: SpiralPir::l256(),
        conformance: [index_pir_conformance as spiral_index],
    }
}

/// The `ypir` entry: YPIR with a SimplePIR first pass, stateless and hintless (P9). It lives in its own module so that its
/// conformance hook does not clash with the testkit macro the LWE declarations above import.
pub mod ypir {
    use super::uint;
    use keyword_pir_core::{Caps, DbShape, Error, IndexPir, Plan, Result};
    use keyword_pir_erased::{DynPir, erase};
    use keyword_pir_registry::{
        Cite, Maturity, ParamDefault, ParamMap, ParamSpec, ParamTy, ShapeSupport, declare_index_pir,
    };
    use keyword_pir_spiral::YpirSp;
    #[cfg(test)]
    use keyword_pir_testkit::index_pir_conformance;

    const YPIR: &str = "keyword-pir-spiral";

    /// Parameters of `ypir` (the recipe's `[pir]` table). `kappa` is the plaintext space `Z_{2^kappa}` (cells are packed
    /// tightly into 14-bit digits, so any `kappa` serves); `preset` picks the ring.
    pub const YPIR_PARAMS: &[ParamSpec] = &[
        ParamSpec {
            name: "kappa",
            ty: ParamTy::Int,
            default: ParamDefault::Int(9),
            range: Some((1, 16)),
            doc: "bits per cell element; the plaintext space is Z_{2^kappa}, a cell is the bit string of its elements packed into 14-bit digits",
            suggest: &[],
        },
        ParamSpec {
            name: "preset",
            ty: ParamTy::Str,
            default: ParamDefault::Str("reference"),
            range: None,
            doc: "the ring: reference (the reference implementation's lattice, d = 2048; no 128-bit claim yet) or tiny (a test ring of degree 128, not a deployment set)",
            suggest: &[],
        },
    ];

    /// The YPIR+SP PIR of a parameter map.
    ///
    /// # Errors
    /// [`Error::InvalidParams`] for a `kappa` outside `1..=16` or a `preset` that is not `reference` or `tiny`.
    pub fn ypir_pir(p: &ParamMap) -> Result<YpirSp> {
        let p = p.resolve(YPIR_PARAMS)?;
        let kappa = uint(&p, "kappa")?;
        match p.str("preset").unwrap_or("reference") {
            "reference" => YpirSp::new(kappa),
            "tiny" => YpirSp::tiny_ring(kappa),
            other => Err(Error::invalid(format!(
                "unknown ypir preset `{other}` (reference or tiny)"
            ))),
        }
    }

    fn plan_ypir(p: &ParamMap, shape: &DbShape) -> Result<Plan> {
        ypir_pir(p)?.plan(shape)
    }

    fn build_ypir(p: &ParamMap) -> Result<DynPir> {
        Ok(erase(ypir_pir(p)?).finish())
    }

    const YPIR_CITES: &[Cite] = &[Cite {
        key: "menon2024ypir",
    }];

    // The conformance instance is the test ring at the default `kappa` (9): the declaration's wiring test plans with the
    // default parameters over the plain space of the instance. The laws run in about a second on it.
    declare_index_pir! {
        module: ypir_decl, ty: YpirSp,
        id: "ypir", name: "YPIR+SP", maturity: Maturity::Experimental, cites: YPIR_CITES,
        summary: "Single-server RLWE index PIR with silent preprocessing: no hint, no client upload at setup, one query of the row selector and fresh packing keys",
        notes: "Stateless (P9): every query draws a fresh secret and fresh packing keys, which travel in the query and count in its size (about 0.47 MB of keys at d = 2048). Hintless, not additive, not linear-answer. A cell is bit-packed into a row of 14-bit digits and the whole row comes back, so one answer holds several cells and Sigma_hom would need slot alignment. The parameters are the reference implementation's (ring degree 2048, p = 2^14) with the paper's discrete Gaussian secret in place of the code's sparse ternary one (P16): a 128-bit claim from the full lattice estimator, 131.5 bits (D145); the correctness bound carries a factor 2 on the noise variance (measured spread) and is about 2^-47 to 2^-49 for 256 to 1024-byte cells.",
        crate_name: YPIR,
        caps: [], flags: Caps::HINTLESS,
        serves: ShapeSupport::TALL,
        params: YPIR_PARAMS, plan: plan_ypir, build: Some(build_ypir),
        ctor: YpirSp::tiny(),
        conformance: [index_pir_conformance as ypir_index],
    }
}

/// The `respire` entry. It lives in its own module so that its conformance hook (a local `index_pir_conformance!`
/// capped at the Tiny tier) does not clash with the testkit macro the LWE declarations above import.
pub mod respire {
    use keyword_pir_core::{Caps, DbShape, Error, IndexPir, Plan, Result};
    use keyword_pir_erased::{DynPir, erase};
    use keyword_pir_registry::{
        Cite, Maturity, ParamDefault, ParamMap, ParamSpec, ParamTy, ShapeSupport, declare_index_pir,
    };
    use keyword_pir_respire::presets::{
        DevShape, L256D3Full, L256D4Full, L1024D3Full, L1024D4Full, PRESET_LIMITS,
    };
    use keyword_pir_respire::{RespirePir, RespireShape};

    const RESPIRE: &str = "keyword-pir-respire";

    /// The preset names, in the order of `ParamSpec::doc` below.
    pub const RESPIRE_PRESETS: [&str; 5] = ["l256d3", "l256d4", "l1024d3", "l1024d4", "dev"];

    /// Parameters of `respire` (the recipe's `[pir]` table). `kappa` is not one: the plaintext space is `Z_32`
    /// (`kappa = 5`), fixed by every shape of the crate.
    pub const RESPIRE_PARAMS: &[ParamSpec] = &[ParamSpec {
        name: "preset",
        ty: ParamTy::Str,
        default: ParamDefault::Str("l256d3"),
        range: None,
        doc: "shape and parameter set (the lattice widths are P10's, the gadget lengths the study's): l256d3 and l256d4 for 256-byte cells (about 1.1 M records, d = 3 and 4), l1024d3 and l1024d4 for 1024-byte cells (needs a 17 GiB allocation ceiling), dev (4096 records, development set)",
        suggest: &[],
    }];

    /// The PIR of one shape type; the 1024-byte shapes (17.25 GiB of processed database) get the preset ceiling.
    fn typed<S: RespireShape>(paper_scale: bool) -> Result<RespirePir<S>> {
        let pir = RespirePir::<S>::new()?;
        Ok(if paper_scale {
            pir.with_limits(PRESET_LIMITS)
        } else {
            pir
        })
    }

    /// Dispatch on the preset name: the shapes are Rust types (design 14, `by_name`), so every arm instantiates the
    /// body with its own `S` and its ceiling flag.
    macro_rules! on_preset {
        ($p:expr, $s:ident, $big:ident => $body:expr) => {{
            let p = $p.resolve(RESPIRE_PARAMS)?;
            match p.str("preset").unwrap_or("l256d3") {
                "l256d3" => {
                    type $s = L256D3Full;
                    let $big = false;
                    $body
                }
                "l256d4" => {
                    type $s = L256D4Full;
                    let $big = false;
                    $body
                }
                "l1024d3" => {
                    type $s = L1024D3Full;
                    let $big = true;
                    $body
                }
                "l1024d4" => {
                    type $s = L1024D4Full;
                    let $big = true;
                    $body
                }
                "dev" => {
                    type $s = DevShape;
                    let $big = false;
                    $body
                }
                other => Err(Error::invalid(format!(
                    "unknown respire preset `{other}` (one of {})",
                    RESPIRE_PRESETS.join(", ")
                ))),
            }
        }};
    }

    fn plan_respire(p: &ParamMap, shape: &DbShape) -> Result<Plan> {
        on_preset!(p, S, big => typed::<S>(big)?.plan(shape))
    }

    fn build_respire(p: &ParamMap) -> Result<DynPir> {
        on_preset!(p, S, big => Ok(erase(typed::<S>(big)?).finish()))
    }

    /// The conformance instance: the crate's toy shape (64 records), which is conformance-only and not a preset.
    #[cfg(test)]
    fn tiny_respire() -> RespirePir<keyword_pir_respire::ToyShape> {
        RespirePir::tiny()
    }

    /// The conformance hook of `respire`: the testkit's `index_pir_conformance!` capped at the Tiny tier, because
    /// the toy shape holds 64 records, the largest size of that tier (see `crates/pir/respire/tests/conformance.rs`).
    /// The macro has the testkit macro's name so that the declaration below finds it in its `conformance` list.
    #[cfg(test)]
    macro_rules! index_pir_conformance {
        ($suite:ident, $ctor:expr) => {
            keyword_pir_testkit::index_pir_conformance!(
                $suite,
                $ctor,
                cap = keyword_pir_testkit::Tier::Tiny
            );
        };
    }

    const RESPIRE_CITES: &[Cite] = &[Cite {
        key: "burton2024respire",
    }];

    declare_index_pir! {
        module: respire_decl, ty: RespirePir<L256D3Full>,
        id: "respire", name: "Respire", maturity: Maturity::Experimental, cites: RESPIRE_CITES,
        summary: "RLWE index PIR for small records: the client uploads evaluation keys once, then each query is a few KB",
        notes: "Client-keyed (D144): a one-time upload of the evaluation keys, 10.3 MB as serialized (the paper's 5.15 MB is a seed-compressed form that upstream never implemented). The plaintext space is fixed at Z_32 (kappa 5). One record per row. Not additive until a shared key exists. Error widths follow the security ruling P10 (RLWE, full lattice estimator >= 128.5 bits, the lattice part only); the gadget lengths are the parameter study's and the sets stay provisional.",
        crate_name: RESPIRE,
        caps: [], flags: Caps::HINTLESS.union(Caps::CLIENT_KEYS),
        serves: ShapeSupport::TALL,
        params: RESPIRE_PARAMS, plan: plan_respire, build: Some(build_respire),
        ctor: tiny_respire(),
        conformance: [index_pir_conformance as respire_index],
    }
}

/// Add `frodo`, `simple`, `rms24`, `spiral`, `respire` and `ypir`.
///
/// # Errors
/// [`Error::InvalidParams`] on a duplicate id.
pub fn register(r: &mut Registry) -> Result<()> {
    frodo_decl::register(r)?;
    simple_decl::register(r)?;
    rms24::rms24_decl::register(r)?;
    spiral::spiral_decl::register(r)?;
    respire::respire_decl::register(r)?;
    ypir::ypir_decl::register(r)
}

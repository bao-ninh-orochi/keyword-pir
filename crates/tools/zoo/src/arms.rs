//! The typed dispatcher: one monomorphic arm per (construction id, PIR id, adapter chain) of the zoo (D34, D65).
//!
//! `typed_arms!` turns the table below into [`ARMS`] (the keys) and [`dispatch`] (the match). Parameters are
//! runtime values read from the resolved recipe and never select an arm; a value an arm cannot represent (a
//! Ribbon band width other than 128) makes `dispatch` return `None`, so the caller falls back to the erased layer.

use crate::params::{
    HASHLANE_RHO, TYPED_BETA, adapter, float, ident, lwe, rho_policy, segment_rule, uint, value,
};
use keyword_pir_bff::Bff;
use keyword_pir_bins::HashBins;
use keyword_pir_compose::{
    GenericReduction, HomomorphicReduction, Interleave, LanePlacement, LinearReduction, OneLane,
    PartiteReduction, RowShape, WholeRows,
};
use keyword_pir_core::{
    Adapter, AdditivePir, Error, IndexPir, KeywordPir, LinearAdapter, LinearAnswerPir, Partite,
    Result,
};
use keyword_pir_lwe::{Frodo, LwePir, LweScheme, Simple};
use keyword_pir_mphf::{Mphf, MphfAlgo};
use keyword_pir_pla::Pla;
use keyword_pir_recipe::{Construction, PirKind, ResolvedRecipe};
use keyword_pir_ribbon::RibbonLanes;
use keyword_pir_scf::Scf;
use std::any::Any;

/// The key of an arm: construction id, PIR id and the adapter chain from the outermost compiler to the leaf,
/// ids joined by `/` and written without parameters (D65).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ArmKey {
    /// `generic`, `partite`, `homomorphic` or `linear`.
    pub construction: &'static str,
    /// `frodo`, `simple` or `mock`.
    pub pir: &'static str,
    /// For example `interleave/bff`.
    pub chain: &'static str,
    /// True for the MockPir arms (rows carry `insecure = 1`).
    pub insecure: bool,
}

/// What the visitor learns about the arm it was called for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ArmInfo {
    /// The construction.
    pub construction: Construction,
    /// The PIR.
    pub pir: PirKind,
    /// The adapter chain, ids joined by `/`.
    pub chain: String,
    /// True for MockPir arms.
    pub insecure: bool,
}

impl ArmInfo {
    /// The execution path column of the CSV: always `typed` for a value `dispatch` built.
    pub fn path(&self) -> &'static str {
        "typed"
    }
}

/// A keyword PIR the bench and the end-to-end tests can drive. Blanket-like impls exist for the four reductions.
pub trait BenchKeyword: KeywordPir {
    /// Sigma_hom only: a probe that lets the bench time the aggregation alone (`agg_*` columns). `None` for the
    /// other constructions.
    fn agg_probe<'a>(
        &'a self,
        _pp: &'a Self::Public,
        _db: &'a Self::ServerDb,
        _q: &'a Self::Query,
    ) -> Option<AggProbe<'a>> {
        None
    }
}

/// The two halves of an aggregation measurement: `prepare` computes the `d` partial answers (untimed), `run`
/// aggregates them (timed) and returns the payload length of the aggregate.
pub struct AggProbe<'a> {
    /// Builds a fresh input for one timed call.
    pub prepare: Box<dyn FnMut() -> Result<Box<dyn Any + Send>> + 'a>,
    /// Consumes one prepared input.
    pub run: Box<dyn FnMut(Box<dyn Any + Send>) -> Result<usize> + 'a>,
}

impl<P: IndexPir, A: Adapter> BenchKeyword for GenericReduction<P, A> {}
impl<P: IndexPir, A: Adapter + Partite> BenchKeyword for PartiteReduction<P, A> {}
impl<P: LinearAnswerPir, A: LinearAdapter> BenchKeyword for LinearReduction<P, A> {}

impl<P, A> BenchKeyword for HomomorphicReduction<P, A>
where
    P: AdditivePir,
    A: Adapter + Partite + keyword_pir_core::Mergeable,
{
    fn agg_probe<'a>(
        &'a self,
        pp: &'a Self::Public,
        db: &'a Self::ServerDb,
        q: &'a Self::Query,
    ) -> Option<AggProbe<'a>> {
        let pir = self.pir();
        Some(AggProbe {
            prepare: Box::new(move || {
                let partials = pp
                    .pirs
                    .iter()
                    .zip(&db.pirs)
                    .zip(q)
                    .map(|((p, d), qq)| pir.answer_partial(p, d, qq))
                    .collect::<Result<Vec<P::Partial>>>()?;
                let boxed: Box<dyn Any + Send> = Box::new(partials);
                Ok(boxed)
            }),
            run: Box::new(move |input| {
                let partials = input
                    .downcast::<Vec<P::Partial>>()
                    .map_err(|_| Error::invariant("agg probe input of the wrong type"))?;
                let pps: Vec<&P::Public> = pp.pirs.iter().collect();
                let ans = pir.aggregate(&pps, *partials)?;
                Ok(keyword_pir_core::Wire::payload_len(&ans))
            }),
        })
    }
}

/// The consumer of a dispatched value: the bench, the end-to-end tests, the CLI. `visit` is called once, with the
/// monomorphic scheme.
pub trait KeywordVisitor {
    /// What the visit returns.
    type Out;
    /// Run on the typed scheme built from the recipe.
    fn visit<K: BenchKeyword>(self, scheme: K, arm: &ArmInfo, recipe: &ResolvedRecipe)
    -> Self::Out;
}

/// The key a recipe selects, or `None` for a sweep.
pub fn arm_key_of(r: &ResolvedRecipe) -> Option<(Construction, PirKind, String)> {
    let c = r.construction?;
    let p = r.pir.as_ref()?.kind;
    let chain = r.adapter.as_ref()?.chain_ids().join("/");
    Some((c, p, chain))
}

/// True if `dispatch` has an arm for the recipe's key (it may still return `None` for an unsupported value, for
/// example `ribbon{beta=64}`).
pub fn has_arm(r: &ResolvedRecipe) -> bool {
    let Some((c, p, chain)) = arm_key_of(r) else {
        return false;
    };
    ARMS.iter()
        .any(|a| a.construction == c.as_str() && a.pir == p.as_str() && a.chain == chain)
}

// ---------------------------------------------------------------------------------------------------------
// Adapter builders (recipe values to plugin constructors)
// ---------------------------------------------------------------------------------------------------------

fn bff(r: &ResolvedRecipe) -> Result<Bff> {
    let e = adapter(r)?;
    Bff::new(uint(e, "bff", "arity")?, uint(e, "bff", "f")?)
}

fn scf(r: &ResolvedRecipe) -> Result<Scf> {
    let e = adapter(r)?;
    Scf::new(
        uint(e, "scf", "arity")?,
        uint(e, "scf", "bucket")?,
        uint(e, "scf", "f")?,
        segment_rule(value(e, "scf", "sizing")?)?,
    )
}

fn whole_rows(r: &ResolvedRecipe) -> Result<WholeRows<Pla>> {
    let e = adapter(r)?;
    let pla = Pla::new(uint(e, "pla", "eps")?, uint(e, "pla", "f")?)?;
    let shape = match ident(e, "wholerows", "shape")? {
        "kpir" => RowShape::Kpir,
        "tight" => RowShape::Tight,
        other => return Err(Error::invalid(format!("wholerows shape `{other}`"))),
    };
    WholeRows::new(pla, shape, uint(e, "wholerows", "slack")?)
}

fn hash_bins(r: &ResolvedRecipe) -> Result<HashBins> {
    let e = adapter(r)?;
    HashBins::new(
        float(e, "hashbins", "mean_load")?,
        uint(e, "hashbins", "f")?,
    )
}

fn mphf(r: &ResolvedRecipe) -> Result<Mphf> {
    let e = adapter(r)?;
    let algo = match ident(e, "mphf", "algo")? {
        "phast" => MphfAlgo::Phast,
        "fmph" => MphfAlgo::Fmph,
        other => return Err(Error::invalid(format!("mphf algo `{other}`"))),
    };
    Mphf::new(algo, uint(e, "mphf", "f")?)
}

/// `None` unless the Ribbon band width is the typed one (`beta = 128`).
fn typed_ribbon(r: &ResolvedRecipe) -> Result<Option<RibbonLanes<u128>>> {
    let e = adapter(r)?;
    Ok((uint(e, "ribbon", "beta")? == TYPED_BETA).then(RibbonLanes::<u128>::new))
}

type LaneAdapter = LanePlacement<RibbonLanes<u128>>;

fn any_lane(r: &ResolvedRecipe) -> Result<Option<LaneAdapter>> {
    let Some(s) = typed_ribbon(r)? else {
        return Ok(None);
    };
    let e = adapter(r)?;
    let a = LanePlacement::any_lane(
        s,
        uint(e, "anylane", "eta")?,
        uint(e, "anylane", "l0")?,
        rho_policy(value(e, "anylane", "rho")?)?,
    )?;
    a.with_fingerprint_bits(uint(e, "ribbon", "f")?).map(Some)
}

fn hash_lane(r: &ResolvedRecipe) -> Result<Option<LaneAdapter>> {
    let Some(s) = typed_ribbon(r)? else {
        return Ok(None);
    };
    let e = adapter(r)?;
    let a = LanePlacement::hash_lane(s, uint(e, "hashlane", "lanes")?, HASHLANE_RHO)?;
    a.with_fingerprint_bits(uint(e, "ribbon", "f")?).map(Some)
}

// ---------------------------------------------------------------------------------------------------------
// Reduction builders
// ---------------------------------------------------------------------------------------------------------

type Built<K> = Option<Result<K>>;

fn generic<S: LweScheme, A: Adapter>(
    r: &ResolvedRecipe,
    a: Result<A>,
) -> Built<GenericReduction<LwePir<S>, A>> {
    Some(a.and_then(|a| Ok(GenericReduction::new(lwe::<S>(r)?, a))))
}

fn partite<S: LweScheme, A: Adapter + Partite>(
    r: &ResolvedRecipe,
    a: Result<A>,
) -> Built<PartiteReduction<LwePir<S>, A>> {
    Some(a.and_then(|a| Ok(PartiteReduction::new(lwe::<S>(r)?, a))))
}

fn homomorphic<S: LweScheme, A: Adapter + Partite + keyword_pir_core::Mergeable>(
    r: &ResolvedRecipe,
    a: Result<A>,
) -> Built<HomomorphicReduction<LwePir<S>, A>> {
    Some(a.and_then(|a| HomomorphicReduction::new(lwe::<S>(r)?, a)))
}

fn linear<S: LweScheme, A: LinearAdapter>(
    r: &ResolvedRecipe,
    a: Result<A>,
) -> Built<LinearReduction<LwePir<S>, A>> {
    Some(a.and_then(|a| LinearReduction::new(lwe::<S>(r)?, a)))
}

/// A lane arm: `None` when the adapter builder says the value has no typed arm.
fn lanes<S: LweScheme>(
    r: &ResolvedRecipe,
    a: Result<Option<LaneAdapter>>,
) -> Built<LinearReduction<LwePir<S>, LaneAdapter>> {
    match a {
        Ok(None) => None,
        Ok(Some(a)) => linear::<S, _>(r, Ok(a)),
        Err(e) => Some(Err(e)),
    }
}

#[cfg(feature = "mock")]
mod mock {
    use super::*;
    use keyword_pir_core::PlainSpace;
    use keyword_pir_testkit::MockPir;
    use keyword_pir_testkit::toys::{ToyBff, ToyRibbonLane};

    pub(super) fn pir(r: &ResolvedRecipe) -> Result<MockPir> {
        let p = r
            .pir
            .as_ref()
            .ok_or_else(|| Error::invalid("a sweep has no PIR"))?;
        PlainSpace::pow2(p.kappa)?;
        Ok(MockPir::new(p.kappa))
    }

    pub(super) fn toy_bff(r: &ResolvedRecipe) -> Result<ToyBff> {
        let e = adapter(r)?;
        // The toy keeps fingerprints of at most 32 bits, and long segments (`tau = 64`) so that its hypergraph
        // peels at the smoke scale m = 8192 (the toy default `tau = 8` suits only m below a few hundred).
        let mut toy = ToyBff::new(
            uint(e, "toy-bff", "arity")?,
            uint(e, "toy-bff", "f")?.min(32),
        );
        toy.tau = 64;
        Ok(toy)
    }

    pub(super) fn lane(r: &ResolvedRecipe) -> Result<LanePlacement<ToyRibbonLane>> {
        let e = adapter(r)?;
        LanePlacement::any_lane(
            ToyRibbonLane::new(),
            uint(e, "anylane", "eta")?,
            uint(e, "anylane", "l0")?,
            rho_policy(value(e, "anylane", "rho")?)?,
        )
    }

    pub(super) fn generic(
        r: &ResolvedRecipe,
    ) -> Built<GenericReduction<keyword_pir_testkit::MockPir, ToyBff>> {
        Some(toy_bff(r).and_then(|a| Ok(GenericReduction::new(pir(r)?, a))))
    }

    pub(super) fn partite(
        r: &ResolvedRecipe,
    ) -> Built<PartiteReduction<keyword_pir_testkit::MockPir, Interleave<ToyBff>>> {
        Some(toy_bff(r).and_then(|a| Ok(PartiteReduction::new(pir(r)?, Interleave::new(a)))))
    }

    pub(super) fn hom(
        r: &ResolvedRecipe,
    ) -> Built<HomomorphicReduction<keyword_pir_testkit::MockPir, Interleave<ToyBff>>> {
        Some(toy_bff(r).and_then(|a| HomomorphicReduction::new(pir(r)?, Interleave::new(a))))
    }

    pub(super) fn linear(
        r: &ResolvedRecipe,
    ) -> Built<LinearReduction<keyword_pir_testkit::MockPir, LanePlacement<ToyRibbonLane>>> {
        Some(lane(r).and_then(|a| LinearReduction::new(pir(r)?, a)))
    }
}

macro_rules! typed_arms {
    ($( $(#[$m:meta])* ($cons:ident, $pir:ident, $chain:literal, $insecure:literal) => $make:expr ;)*) => {
        /// Every arm key, in table order (the order of `agents/kpir/prep/s9-recipes-zoo.md` section (c)).
        pub const ARMS: &[ArmKey] = &[
            $( $(#[$m])* ArmKey {
                construction: stringify_cons!($cons),
                pir: stringify_pir!($pir),
                chain: $chain,
                insecure: $insecure,
            }, )*
        ];

        /// Build the typed scheme of `recipe` and hand it to `visitor`.
        ///
        /// Returns `None` when no typed arm exists (a sweep, a PIR or adapter chain outside the table, MockPir
        /// without feature `mock`, or a value a typed arm cannot represent such as `ribbon{beta=64}`), so the
        /// caller can fall back to the erased layer. `Some(Err(_))` is a construction failure: invalid parameters,
        /// or `Misaligned` for `ibff-hom-s`.
        pub fn dispatch<V: KeywordVisitor>(
            recipe: &ResolvedRecipe,
            visitor: V,
        ) -> Option<Result<V::Out>> {
            let (c, p, chain) = arm_key_of(recipe)?;
            $(
                $(#[$m])*
                if c == Construction::$cons && p == PirKind::$pir && chain == $chain {
                    let make = $make;
                    let scheme = match make(recipe) {
                        None => return None,
                        Some(Err(e)) => return Some(Err(e)),
                        Some(Ok(k)) => k,
                    };
                    let info = ArmInfo {
                        construction: c,
                        pir: p,
                        chain,
                        insecure: $insecure,
                    };
                    return Some(Ok(visitor.visit(scheme, &info, recipe)));
                }
            )*
            None
        }
    };
}

macro_rules! stringify_cons {
    (Generic) => {
        "generic"
    };
    (Partite) => {
        "partite"
    };
    (Homomorphic) => {
        "homomorphic"
    };
    (Linear) => {
        "linear"
    };
}

macro_rules! stringify_pir {
    (Frodo) => {
        "frodo"
    };
    (Simple) => {
        "simple"
    };
    (Mock) => {
        "mock"
    };
}

typed_arms! {
    (Generic, Simple, "bff", false) => |r: &ResolvedRecipe| generic::<Simple, _>(r, bff(r));
    (Generic, Frodo, "bff", false) => |r: &ResolvedRecipe| generic::<Frodo, _>(r, bff(r));
    (Partite, Simple, "interleave/bff", false) =>
        |r: &ResolvedRecipe| partite::<Simple, _>(r, bff(r).map(Interleave::new));
    (Partite, Frodo, "interleave/bff", false) =>
        |r: &ResolvedRecipe| partite::<Frodo, _>(r, bff(r).map(Interleave::new));
    (Homomorphic, Frodo, "interleave/bff", false) =>
        |r: &ResolvedRecipe| homomorphic::<Frodo, _>(r, bff(r).map(Interleave::new));
    (Homomorphic, Simple, "interleave/bff", false) =>
        |r: &ResolvedRecipe| homomorphic::<Simple, _>(r, bff(r).map(Interleave::new));
    (Linear, Frodo, "onelane/bff", false) =>
        |r: &ResolvedRecipe| linear::<Frodo, _>(r, bff(r).map(OneLane::new));
    (Linear, Simple, "wholerows/pla", false) =>
        |r: &ResolvedRecipe| linear::<Simple, _>(r, whole_rows(r));
    (Partite, Simple, "scf", false) => |r: &ResolvedRecipe| partite::<Simple, _>(r, scf(r));
    (Partite, Frodo, "scf", false) => |r: &ResolvedRecipe| partite::<Frodo, _>(r, scf(r));
    (Linear, Simple, "anylane/ribbon", false) =>
        |r: &ResolvedRecipe| lanes::<Simple>(r, any_lane(r));
    (Linear, Frodo, "anylane/ribbon", false) =>
        |r: &ResolvedRecipe| lanes::<Frodo>(r, any_lane(r));
    (Linear, Simple, "hashlane/ribbon", false) =>
        |r: &ResolvedRecipe| lanes::<Simple>(r, hash_lane(r));
    (Linear, Frodo, "hashlane/ribbon", false) =>
        |r: &ResolvedRecipe| lanes::<Frodo>(r, hash_lane(r));
    (Generic, Simple, "hashbins", false) =>
        |r: &ResolvedRecipe| generic::<Simple, _>(r, hash_bins(r));
    (Generic, Frodo, "hashbins", false) =>
        |r: &ResolvedRecipe| generic::<Frodo, _>(r, hash_bins(r));
    (Generic, Simple, "mphf", false) => |r: &ResolvedRecipe| generic::<Simple, _>(r, mphf(r));
    (Generic, Frodo, "mphf", false) => |r: &ResolvedRecipe| generic::<Frodo, _>(r, mphf(r));
    #[cfg(feature = "mock")]
    (Generic, Mock, "toy-bff", true) => |r: &ResolvedRecipe| mock::generic(r);
    #[cfg(feature = "mock")]
    (Partite, Mock, "interleave/toy-bff", true) => |r: &ResolvedRecipe| mock::partite(r);
    #[cfg(feature = "mock")]
    (Homomorphic, Mock, "interleave/toy-bff", true) => |r: &ResolvedRecipe| mock::hom(r);
    #[cfg(feature = "mock")]
    (Linear, Mock, "anylane/toy-ribbon-lane", true) => |r: &ResolvedRecipe| mock::linear(r);
}

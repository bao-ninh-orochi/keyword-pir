//! The typed dispatcher: one monomorphic arm per (construction id, PIR id, adapter chain) of the zoo (D34, D65).
//!
//! `typed_arms!` turns the table below into [`ARMS`] (the keys) and [`dispatch`] (the match). Parameters are
//! runtime values read from the resolved recipe and never select an arm; a value an arm cannot represent (a
//! Ribbon band width other than 128) makes `dispatch` return `None`, so the caller falls back to the erased layer.

use crate::params::{
    HASHLANE_RHO, TYPED_BETA, adapter, float, ident, lwe, node, rho_policy, segment_rule, uint,
    value,
};
use keyword_pir_bff::Bff;
use keyword_pir_bins::HashBins;
use keyword_pir_compose::{
    GenericReduction, HomomorphicReduction, Interleave, LanePlacement, LinearReduction, OneLane,
    PartiteReduction, RowShape, WholeRows,
};
use keyword_pir_core::{
    Adapter, AdditivePir, BuildCtx, Error, IndexPir, KeywordPir, KvSource, LinearAdapter,
    LinearAnswerPir, Partite, PayloadCodec, PirInfo, PlainSpace, Result, StoreShape,
};
use keyword_pir_lwe::{Frodo, LwePir, LweScheme, Simple};
use keyword_pir_mphf::{Mphf, MphfAlgo};
use keyword_pir_pla::Pla;
use keyword_pir_recipe::{Construction, PirKind, ResolvedRecipe, Value};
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

/// The shape of a store as the adapter alone fixes it, found without a PIR (fit, place, solve, peel only): what
/// `keyword-pir-bench pins` records and `answer` re-checks. The values are those of the built cost report.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShapeProbe {
    /// Cells `N` of the relaxed database (summed over parts).
    pub n_cells: u64,
    /// Rows `rho` of the adapter's matrix (linear adapters only).
    pub rho: Option<u32>,
    /// Lanes `L` of the adapter's matrix (linear adapters only).
    pub lanes: Option<u32>,
    /// Elements per record `w`.
    pub w: u32,
    /// Bytes of the part of `pp_R` that grows with the store.
    pub map_bytes: u64,
    /// Expansion `e = N / m`.
    pub expansion: f64,
    /// SHA-256 of the encoded relaxed database (`sha256:<hex>`, D83): a pure function of the configuration, the
    /// store and the seed, so equal across trials and machines.
    pub db_digest: [u8; 32],
}

/// SHA-256 over the cell arrays of a database: each array as `le64(cells)`, `le32(width)` and its elements as
/// little-endian `u16`.
fn digest_arrays<'a>(arrays: impl IntoIterator<Item = (u64, u32, &'a [u16])>) -> [u8; 32] {
    use sha2::{Digest, Sha256};
    let mut h = Sha256::new();
    for (cells, width, data) in arrays {
        h.update(cells.to_le_bytes());
        h.update(width.to_le_bytes());
        for x in data {
            h.update(x.to_le_bytes());
        }
    }
    h.finalize().into()
}

fn store_shape(kv: &dyn KvSource) -> Result<StoreShape> {
    Ok(StoreShape {
        m: u64::try_from(kv.len()).map_err(|_| Error::invalid("m"))?,
        value_bytes: u32::try_from(kv.value_len()).map_err(|_| Error::invalid("value length"))?,
    })
}

fn probe_adapter<A: Adapter>(
    a: &A,
    space: PlainSpace,
    kv: &dyn KvSource,
    ctx: &mut BuildCtx,
) -> Result<ShapeProbe> {
    let store = store_shape(kv)?;
    let codec = PayloadCodec::new(a.fingerprint_bits(), store.value_bytes, space)?;
    let mut child = ctx.child("adapter");
    let enc = a.encode(kv, &codec, &mut child)?;
    ctx.absorb(child, None);
    let (geo, built) = (a.geometry(&enc.public), a.codec(&enc.public));
    let plan = a.plan(store, &codec);
    let slots = u64::from(geo.cell_width / built.width().max(1)).max(1);
    let n_cells = geo.total_cells();
    // m and N are far below 2^53: the ratio is exact to f64 precision (as in compose).
    #[allow(clippy::cast_precision_loss)]
    let expansion = n_cells.saturating_mul(slots) as f64 / store.m.max(1) as f64;
    Ok(ShapeProbe {
        n_cells,
        rho: None,
        lanes: None,
        w: built.width(),
        map_bytes: plan.map_bytes,
        expansion,
        db_digest: digest_arrays(
            enc.db
                .parts()
                .iter()
                .map(|p| (p.len(), p.width(), p.as_slice())),
        ),
    })
}

fn probe_linear<L: LinearAdapter>(
    l: &L,
    space: PlainSpace,
    kv: &dyn KvSource,
    ctx: &mut BuildCtx,
) -> Result<ShapeProbe> {
    let store = store_shape(kv)?;
    let codec = PayloadCodec::new(l.fingerprint_bits(), store.value_bytes, space)?;
    let mut child = ctx.child("adapter");
    let enc = l.encode(kv, &codec, &mut child)?;
    ctx.absorb(child, None);
    let (g, built) = (l.geometry(&enc.public), l.codec(&enc.public));
    let plan = l.plan(store, &codec);
    let n_cells = u64::from(g.rows) * u64::from(g.lanes);
    #[allow(clippy::cast_precision_loss)]
    let expansion = n_cells as f64 / store.m.max(1) as f64;
    Ok(ShapeProbe {
        n_cells,
        rho: Some(g.rows),
        lanes: Some(g.lanes),
        w: built.width(),
        map_bytes: plan.map_bytes,
        expansion,
        db_digest: digest_arrays([(n_cells, enc.db.width(), enc.db.as_slice())]),
    })
}

/// A keyword PIR the bench and the end-to-end tests can drive: implemented by the four reductions.
pub trait BenchKeyword: KeywordPir {
    /// The catalogue metadata of the index PIR under the reduction, so that a bench can tell whether the
    /// parameters carry a security claim (`PirInfo::security`; an LWE dimension or centering other than the
    /// default has none).
    fn pir_info(&self) -> PirInfo;

    /// Run the adapter alone (fit, place, solve, peel; no PIR setup) and report the shape it fixes. The adapter's
    /// phases are appended to `ctx`.
    ///
    /// # Errors
    /// Whatever the adapter's `encode` reports.
    fn probe_shape(&self, kv: &dyn KvSource, ctx: &mut BuildCtx) -> Result<ShapeProbe>;

    /// Sigma_lane only: the PIR's own `Answer` on the same database and query, without the reduction layer, so
    /// `kernel_parity` can compare it with the typed `answer` (the construction must add no work). The call
    /// returns the payload length of the answer; the answer itself is passed through [`std::hint::black_box`]
    /// inside the call, as the typed side's caller does with the whole answer it gets, so the compiler cannot
    /// reduce the PIR's work to the length.
    fn pir_answer<'a>(
        &'a self,
        _pp: &'a Self::Public,
        _db: &'a Self::ServerDb,
        _q: &'a Self::Query,
    ) -> Option<Box<dyn FnMut() -> Result<usize> + 'a>> {
        None
    }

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
///
/// `prepare` recomputes the partial answers for every input on purpose: the published `Agg` time (the paper's
/// 0.80 us, `agg_mean_ns`) was measured on inputs that a full `Answer` had just produced. Cloning one set of
/// partials instead would leave the timed `run` unchanged but warm its caches differently, which changes the
/// number (F-BENA-20, `docs/paper-numbers.md` `HOM-AGG`), so it is not done.
pub struct AggProbe<'a> {
    /// Builds a fresh input for one timed call.
    pub prepare: Box<dyn FnMut() -> Result<Box<dyn Any + Send>> + 'a>,
    /// Consumes one prepared input.
    pub run: Box<dyn FnMut(Box<dyn Any + Send>) -> Result<usize> + 'a>,
}

impl<P: IndexPir, A: Adapter> BenchKeyword for GenericReduction<P, A> {
    fn pir_info(&self) -> PirInfo {
        self.pir().info()
    }

    fn probe_shape(&self, kv: &dyn KvSource, ctx: &mut BuildCtx) -> Result<ShapeProbe> {
        probe_adapter(self.adapter(), self.pir().plain_space(), kv, ctx)
    }
}

impl<P: IndexPir, A: Adapter + Partite> BenchKeyword for PartiteReduction<P, A> {
    fn pir_info(&self) -> PirInfo {
        self.pir().info()
    }

    fn probe_shape(&self, kv: &dyn KvSource, ctx: &mut BuildCtx) -> Result<ShapeProbe> {
        probe_adapter(self.adapter(), self.pir().plain_space(), kv, ctx)
    }
}

impl<P: LinearAnswerPir, A: LinearAdapter> BenchKeyword for LinearReduction<P, A> {
    fn pir_info(&self) -> PirInfo {
        self.pir().info()
    }

    fn pir_answer<'a>(
        &'a self,
        pp: &'a Self::Public,
        db: &'a Self::ServerDb,
        q: &'a Self::Query,
    ) -> Option<Box<dyn FnMut() -> Result<usize> + 'a>> {
        let pir = self.pir();
        Some(Box::new(move || {
            pir.answer(&pp.pir, &db.pir, q).map(|a| {
                let len = keyword_pir_core::Wire::payload_len(&a);
                std::hint::black_box(a);
                len
            })
        }))
    }

    fn probe_shape(&self, kv: &dyn KvSource, ctx: &mut BuildCtx) -> Result<ShapeProbe> {
        probe_linear(self.adapter(), self.pir().plain_space(), kv, ctx)
    }
}

impl<P, A> BenchKeyword for HomomorphicReduction<P, A>
where
    P: AdditivePir,
    A: Adapter + Partite + keyword_pir_core::Mergeable,
{
    fn pir_info(&self) -> PirInfo {
        self.pir().info()
    }

    fn probe_shape(&self, kv: &dyn KvSource, ctx: &mut BuildCtx) -> Result<ShapeProbe> {
        probe_adapter(self.adapter(), self.pir().plain_space(), kv, ctx)
    }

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
    // `grow` is optional (absent = false), like the catalogue's `scf` entry (D107).
    let grow = matches!(node(e, "scf")?.param("grow"), Some(Value::Bool(true)));
    Ok(Scf::new(
        uint(e, "scf", "arity")?,
        uint(e, "scf", "bucket")?,
        uint(e, "scf", "f")?,
        segment_rule(value(e, "scf", "sizing")?)?,
    )?
    .with_grow(grow))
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
        /// `Unsupported` for `profile = "fast"`, or `Misaligned` for `ibff-hom-s`.
        pub fn dispatch<V: KeywordVisitor>(
            recipe: &ResolvedRecipe,
            visitor: V,
        ) -> Option<Result<V::Out>> {
            let (c, p, chain) = arm_key_of(recipe)?;
            if let Err(e) = crate::params::require_reference(recipe) {
                return Some(Err(e));
            }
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

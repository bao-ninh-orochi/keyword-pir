//! Erased [`LinearAdapter`] and [`LaneStructure`] (D63, spike (a)): [`DynLinearAdapter`], [`DynLaneStructure`] and
//! [`DynAdapterAny`].
//!
//! What had to be erased beyond the probe adapters:
//!
//! - `LaneStructure::Item: Clone`: [`DynItem`] is a boxed value with a `clone_box` method; `solve` takes
//!   `&[Self::Item]`, which cannot be rebuilt from boxes, so the erased side clones the items into a typed `Vec`
//!   (pitfall 5; this is why the trait requires `Item: Clone`).
//! - `LaneStructure::Lane`: a `Box<dyn Any + Send>`, reborrowed with `&mut **b` (P2).
//! - `LinearAdapter::locate` returns an owned [`QueryVector`] (D19), so it crosses the boundary unchanged.
//! - There is no RNG argument anywhere on these two traits (D60: `solve` derives its stream from a seed), so no
//!   `&mut dyn CryptoRng` is needed here.
//!
//! As for the probe adapters, a call with an unbound or foreign `Public` degrades and never panics.
use crate::adapter::{DynAdapter, PrivateBox};
use crate::wire::{DynPublic, bind_as};
use keyword_pir_core::lane::{Insertion, LaneRecords, LaneStructure};
use keyword_pir_core::{
    AdapterBounds, Basis, BuildCtx, CellMatrix, EncodeReport, Error, KvSource, LinearAdapter,
    LinearEncoded, LinearGeometry, LinearPlan, Log2Prob, PayloadCodec, QueryVector, Result, Seed,
    StoreShape,
};
use std::any::Any;
use std::sync::Arc;

/// What an erased linear `encode` returns.
pub struct ErasedLinearEncoded {
    /// The `rho x L x w` matrix.
    pub db: CellMatrix,
    /// `pp_R`, bound.
    pub public: DynPublic,
    /// Server-only data.
    pub private: PrivateBox,
    /// Attempts and counters.
    pub report: EncodeReport,
}

impl std::fmt::Debug for ErasedLinearEncoded {
    /// The public and the report; the database and the server-only data are not printed.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ErasedLinearEncoded")
            .field("public", &self.public)
            .field("report", &self.report)
            .finish_non_exhaustive()
    }
}

/// Generic-free twin of [`LinearAdapter`].
pub trait ErasedLinearAdapter: Send + Sync {
    /// [`LinearAdapter::name`].
    fn name(&self) -> String;
    /// [`LinearAdapter::fingerprint_bits`].
    fn fingerprint_bits(&self) -> u32;
    /// [`LinearAdapter::cell_width`].
    fn cell_width(&self, codec: &PayloadCodec) -> u32;
    /// [`LinearAdapter::encode`].
    ///
    /// # Errors
    /// As [`LinearAdapter::encode`].
    fn encode(
        &self,
        kv: &dyn KvSource,
        codec: &PayloadCodec,
        ctx: &mut BuildCtx,
    ) -> Result<ErasedLinearEncoded>;
    /// Decode and validate the inner encoding of a `pp_R` once.
    ///
    /// # Errors
    /// [`Error::Wire`] for a corrupt or truncated encoding, [`Error::Mismatch`] for one of another type.
    fn bind_public(&self, bytes: &[u8]) -> Result<DynPublic>;
    /// [`LinearAdapter::codec`].
    ///
    /// # Errors
    /// As [`LinearAdapter::codec`], and [`Error::Mismatch`] for a public of another type.
    fn codec(&self, pp: &DynPublic) -> Result<PayloadCodec>;
    /// [`LinearAdapter::geometry`].
    ///
    /// # Errors
    /// As [`LinearAdapter::geometry`], and [`Error::Mismatch`] for a public of another type.
    fn geometry(&self, pp: &DynPublic) -> Result<LinearGeometry>;
    /// [`LinearAdapter::locate`].
    ///
    /// # Errors
    /// As [`LinearAdapter::locate`], and [`Error::Mismatch`] for a public of another type.
    fn locate(&self, pp: &DynPublic, key: &[u8]) -> Result<QueryVector>;
    /// [`LinearAdapter::decode`].
    ///
    /// # Errors
    /// As [`LinearAdapter::decode`], and [`Error::Mismatch`] for a public of another type.
    fn decode(&self, pp: &DynPublic, key: &[u8], y: &[u16]) -> Result<Option<Vec<u8>>>;
    /// [`LinearAdapter::bounds`].
    ///
    /// # Errors
    /// As [`LinearAdapter::bounds`], and [`Error::Mismatch`] for a public of another type.
    fn bounds(&self, pp: &DynPublic) -> Result<AdapterBounds>;
    /// [`LinearAdapter::plan`].
    fn plan(&self, shape: StoreShape, codec: &PayloadCodec) -> LinearPlan;
}

/// Binds the `DynPublic`s that a freshly decoded `A::Public` nests (see [`DynLinearAdapter::with_parts`]).
pub type BindLinearParts<A> = fn(&A, &mut <A as LinearAdapter>::Public) -> Result<()>;

struct LinImpl<A: LinearAdapter> {
    a: A,
    parts: Option<BindLinearParts<A>>,
}

impl<A: LinearAdapter> ErasedLinearAdapter for LinImpl<A> {
    fn name(&self) -> String {
        self.a.name()
    }
    fn fingerprint_bits(&self) -> u32 {
        self.a.fingerprint_bits()
    }
    fn cell_width(&self, codec: &PayloadCodec) -> u32 {
        self.a.cell_width(codec)
    }
    fn encode(
        &self,
        kv: &dyn KvSource,
        codec: &PayloadCodec,
        ctx: &mut BuildCtx,
    ) -> Result<ErasedLinearEncoded> {
        let LinearEncoded {
            db,
            public,
            private,
            report,
        } = self.a.encode(kv, codec, ctx)?;
        Ok(ErasedLinearEncoded {
            db,
            public: DynPublic::bound(public),
            private: Box::new(private),
            report,
        })
    }
    fn bind_public(&self, bytes: &[u8]) -> Result<DynPublic> {
        bind_as::<A::Public>(
            bytes,
            |pp| self.parts.map_or(Ok(()), |f| f(&self.a, pp)),
            |pp| {
                let g = self.a.geometry(pp);
                if g.rows == 0 || g.lanes == 0 || g.cell_width == 0 {
                    return Err(Error::Mismatch {
                        what: "public parameters describe an empty matrix",
                    });
                }
                Ok(())
            },
        )
    }
    fn codec(&self, pp: &DynPublic) -> Result<PayloadCodec> {
        Ok(self.a.codec(pp.borrow::<A::Public>()?))
    }
    fn geometry(&self, pp: &DynPublic) -> Result<LinearGeometry> {
        Ok(self.a.geometry(pp.borrow::<A::Public>()?))
    }
    fn locate(&self, pp: &DynPublic, key: &[u8]) -> Result<QueryVector> {
        Ok(self.a.locate(pp.borrow::<A::Public>()?, key))
    }
    fn decode(&self, pp: &DynPublic, key: &[u8], y: &[u16]) -> Result<Option<Vec<u8>>> {
        Ok(self.a.decode(pp.borrow::<A::Public>()?, key, y))
    }
    fn bounds(&self, pp: &DynPublic) -> Result<AdapterBounds> {
        Ok(self.a.bounds(pp.borrow::<A::Public>()?))
    }
    fn plan(&self, shape: StoreShape, codec: &PayloadCodec) -> LinearPlan {
        self.a.plan(shape, codec)
    }
}

/// An erased [`LinearAdapter`] (`Public = DynPublic`).
#[derive(Clone)]
pub struct DynLinearAdapter(Arc<dyn ErasedLinearAdapter>);

impl DynLinearAdapter {
    /// Erase a typed linear adapter. Infallible: the bound `A: LinearAdapter` is the capability check.
    pub fn new<A: LinearAdapter>(a: A) -> Self {
        DynLinearAdapter(Arc::new(LinImpl { a, parts: None }))
    }

    /// As [`DynLinearAdapter::new`], with the hook that binds the `DynPublic`s that `A::Public` nests (a compiler
    /// over an erased adapter has such a public, and `Wire::decode` leaves them raw): `bind_public` runs it on
    /// the decoded public before validating it.
    pub fn with_parts<A: LinearAdapter>(a: A, parts: BindLinearParts<A>) -> Self {
        DynLinearAdapter(Arc::new(LinImpl {
            a,
            parts: Some(parts),
        }))
    }

    /// Decode and validate the inner encoding of a `pp_R` (a non-empty matrix: rows, lanes and cell width).
    ///
    /// # Errors
    /// [`Error::Wire`] for a corrupt or truncated encoding, [`Error::Mismatch`] for one of another type.
    pub fn bind_public(&self, bytes: &[u8]) -> Result<DynPublic> {
        self.0.bind_public(bytes)
    }

    /// Bind a public that arrived as raw bytes: its declared `payload_len` must equal the bound value's. A bound
    /// public must be of this adapter and is returned as is (shared).
    ///
    /// # Errors
    /// [`Error::Wire`] when the declared `payload_len` differs from the bound value's, [`Error::Mismatch`] for a
    /// bound public of another type.
    pub fn bind(&self, pp: &DynPublic) -> Result<DynPublic> {
        pp.bind_with(
            |bytes| self.bind_public(bytes),
            |bound| self.0.geometry(bound).map(drop),
        )
    }

    /// The erased trait object.
    pub fn erased(&self) -> &dyn ErasedLinearAdapter {
        &*self.0
    }
}

impl std::fmt::Debug for DynLinearAdapter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "DynLinearAdapter({})", self.0.name())
    }
}

fn fallback_bounds() -> AdapterBounds {
    AdapterBounds {
        log2_delta: Log2Prob::ONE,
        log2_xi: Log2Prob::ONE,
        basis: Basis::Empirical,
    }
}

impl LinearAdapter for DynLinearAdapter {
    type Public = DynPublic;
    type Private = PrivateBox;

    fn name(&self) -> String {
        self.0.name()
    }
    fn fingerprint_bits(&self) -> u32 {
        self.0.fingerprint_bits()
    }
    fn cell_width(&self, codec: &PayloadCodec) -> u32 {
        self.0.cell_width(codec)
    }
    fn encode(
        &self,
        kv: &dyn KvSource,
        codec: &PayloadCodec,
        ctx: &mut BuildCtx,
    ) -> Result<LinearEncoded<Self>> {
        let e = self.0.encode(kv, codec, ctx)?;
        Ok(LinearEncoded {
            db: e.db,
            public: e.public,
            private: e.private,
            report: e.report,
        })
    }
    fn codec(&self, pp: &DynPublic) -> PayloadCodec {
        self.0
            .codec(pp)
            .unwrap_or_else(|_| crate::adapter::fallback_codec())
    }
    fn geometry(&self, pp: &DynPublic) -> LinearGeometry {
        self.0.geometry(pp).unwrap_or(LinearGeometry {
            rows: 0,
            lanes: 0,
            cell_width: 0,
        })
    }
    /// An unbound or foreign `pp` gives an empty dense vector, which every linear PIR rejects (law N4).
    fn locate(&self, pp: &DynPublic, key: &[u8]) -> QueryVector {
        self.0
            .locate(pp, key)
            .unwrap_or(QueryVector::Dense(Vec::new()))
    }
    fn decode(&self, pp: &DynPublic, key: &[u8], y: &[u16]) -> Option<Vec<u8>> {
        self.0.decode(pp, key, y).ok().flatten()
    }
    fn bounds(&self, pp: &DynPublic) -> AdapterBounds {
        self.0.bounds(pp).unwrap_or_else(|_| fallback_bounds())
    }
    fn plan(&self, shape: StoreShape, codec: &PayloadCodec) -> LinearPlan {
        self.0.plan(shape, codec)
    }
}

// ---------------------------------------------------------------- lane structure

/// An object-safe, cloneable boxed value (the erased `LaneStructure::Item`).
trait ItemObj: Any + Send + Sync {
    fn clone_box(&self) -> Box<dyn ItemObj>;
    fn as_any(&self) -> &dyn Any;
}

impl<T: Clone + Any + Send + Sync> ItemObj for T {
    fn clone_box(&self) -> Box<dyn ItemObj> {
        Box::new(self.clone())
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// The erased `LaneStructure::Item`: a cloneable boxed value. `None` inside marks an item that could not be
/// produced (unbound or foreign `Public`); a lane rejects it.
pub struct DynItem(Option<Box<dyn ItemObj>>);

impl DynItem {
    fn new<T: Clone + Any + Send + Sync>(t: T) -> Self {
        DynItem(Some(Box::new(t)))
    }

    fn invalid() -> Self {
        DynItem(None)
    }

    /// True if this is the placeholder of a failed `item` call.
    pub fn is_invalid(&self) -> bool {
        self.0.is_none()
    }

    fn get<T: Any>(&self) -> Result<&T> {
        self.0
            .as_ref()
            .and_then(|b| (**b).as_any().downcast_ref::<T>())
            .ok_or(Error::Mismatch {
                what: "lane item of another structure",
            })
    }
}

impl Clone for DynItem {
    fn clone(&self) -> Self {
        DynItem(self.0.as_ref().map(|b| (**b).clone_box()))
    }
}

impl std::fmt::Debug for DynItem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "DynItem({})",
            if self.is_invalid() { "invalid" } else { "ok" }
        )
    }
}

/// The erased `LaneStructure::Lane`.
pub type LaneBox = Box<dyn Any + Send>;

fn lane_mut<T: 'static>(b: &mut LaneBox) -> Result<&mut T> {
    (**b).downcast_mut::<T>().ok_or(Error::Mismatch {
        what: "lane of another structure",
    })
}

fn lane_ref<T: 'static>(b: &LaneBox) -> Result<&T> {
    (**b).downcast_ref::<T>().ok_or(Error::Mismatch {
        what: "lane of another structure",
    })
}

/// Generic-free twin of [`LaneStructure`].
pub trait ErasedLaneStructure: Send + Sync {
    /// [`LaneStructure::name`].
    fn name(&self) -> String;
    /// Decode the inner encoding of a structure `Public` once.
    ///
    /// # Errors
    /// [`Error::Wire`] for a corrupt or truncated encoding, [`Error::Mismatch`] for one of another type.
    fn bind_public(&self, bytes: &[u8]) -> Result<DynPublic>;
    /// `Ok` if `pp` is a bound `Public` of this structure's type.
    ///
    /// # Errors
    /// [`Error::Mismatch`] when `pp` is not a bound `Public` of this type.
    fn check_public(&self, pp: &DynPublic) -> Result<()>;
    /// [`LaneStructure::derive_public`].
    fn derive_public(&self, seed: &Seed) -> DynPublic;
    /// [`LaneStructure::min_rows`].
    fn min_rows(&self) -> u32;
    /// [`LaneStructure::item`].
    ///
    /// # Errors
    /// As [`LaneStructure::item`], and [`Error::Mismatch`] for a public, item of another type.
    fn item(&self, pp: &DynPublic, rho: u32, key: &[u8]) -> Result<DynItem>;
    /// [`LaneStructure::query_of`].
    ///
    /// # Errors
    /// As [`LaneStructure::query_of`], and [`Error::Mismatch`] for a item of another type.
    fn query_of(&self, item: &DynItem) -> Result<QueryVector>;
    /// [`LaneStructure::lane_hash`].
    ///
    /// # Errors
    /// As [`LaneStructure::lane_hash`], and [`Error::Mismatch`] for a public of another type.
    fn lane_hash(&self, pp: &DynPublic, key: &[u8], lanes: u32) -> Result<u32>;
    /// [`LaneStructure::new_lane`].
    ///
    /// # Errors
    /// As [`LaneStructure::new_lane`], and [`Error::Mismatch`] for a lane of another type.
    fn new_lane(&self, rho: u32) -> Result<LaneBox>;
    /// [`LaneStructure::try_insert`].
    ///
    /// # Errors
    /// As [`LaneStructure::try_insert`], and [`Error::Mismatch`] for a lane, item of another type.
    fn try_insert(&self, lane: &mut LaneBox, item: &DynItem, id: u32) -> Result<Insertion>;
    /// [`LaneStructure::is_full`].
    ///
    /// # Errors
    /// As [`LaneStructure::is_full`], and [`Error::Mismatch`] for a lane of another type.
    fn is_full(&self, lane: &LaneBox) -> Result<bool>;
    /// [`LaneStructure::solve`].
    ///
    /// # Errors
    /// As [`LaneStructure::solve`], and [`Error::Mismatch`] for a public, item of another type.
    fn solve(
        &self,
        pp: &DynPublic,
        rho: u32,
        items: &[DynItem],
        recs: &dyn LaneRecords,
        seed: &Seed,
    ) -> Result<Vec<u16>>;
}

struct LaneImpl<S>(S);

impl<S: LaneStructure> ErasedLaneStructure for LaneImpl<S> {
    fn name(&self) -> String {
        self.0.name()
    }
    /// A structure's `Public` is derived from a seed and carries no shape to compare (`derive_public` has no
    /// other argument), so the encoding is checked for form only; the placement that owns it checks the
    /// geometry (`LanePlacement::geometry`).
    fn bind_public(&self, bytes: &[u8]) -> Result<DynPublic> {
        bind_as::<S::Public>(bytes, |_| Ok(()), |_| Ok(()))
    }
    fn check_public(&self, pp: &DynPublic) -> Result<()> {
        pp.borrow::<S::Public>().map(drop)
    }
    fn derive_public(&self, seed: &Seed) -> DynPublic {
        DynPublic::bound(self.0.derive_public(seed))
    }
    fn min_rows(&self) -> u32 {
        self.0.min_rows()
    }
    fn item(&self, pp: &DynPublic, rho: u32, key: &[u8]) -> Result<DynItem> {
        Ok(DynItem::new(self.0.item(
            pp.borrow::<S::Public>()?,
            rho,
            key,
        )))
    }
    fn query_of(&self, item: &DynItem) -> Result<QueryVector> {
        Ok(self.0.query_of(item.get::<S::Item>()?))
    }
    fn lane_hash(&self, pp: &DynPublic, key: &[u8], lanes: u32) -> Result<u32> {
        Ok(self.0.lane_hash(pp.borrow::<S::Public>()?, key, lanes))
    }
    fn new_lane(&self, rho: u32) -> Result<LaneBox> {
        Ok(Box::new(self.0.new_lane(rho)?))
    }
    fn try_insert(&self, lane: &mut LaneBox, item: &DynItem, id: u32) -> Result<Insertion> {
        Ok(self
            .0
            .try_insert(lane_mut::<S::Lane>(lane)?, item.get::<S::Item>()?, id))
    }
    fn is_full(&self, lane: &LaneBox) -> Result<bool> {
        Ok(self.0.is_full(lane_ref::<S::Lane>(lane)?))
    }
    fn solve(
        &self,
        pp: &DynPublic,
        rho: u32,
        items: &[DynItem],
        recs: &dyn LaneRecords,
        seed: &Seed,
    ) -> Result<Vec<u16>> {
        let items = items
            .iter()
            .map(|i| i.get::<S::Item>().cloned())
            .collect::<Result<Vec<_>>>()?;
        self.0
            .solve(pp.borrow::<S::Public>()?, rho, &items, recs, seed)
    }
}

/// An erased [`LaneStructure`] (`Public = DynPublic`, `Item = DynItem`, `Lane = LaneBox`).
#[derive(Clone)]
pub struct DynLaneStructure(Arc<dyn ErasedLaneStructure>);

impl DynLaneStructure {
    /// Erase a typed lane structure. Infallible: the bound `S: LaneStructure` is the capability check.
    pub fn new<S: LaneStructure>(s: S) -> Self {
        DynLaneStructure(Arc::new(LaneImpl(s)))
    }

    /// Decode the inner encoding of a structure `Public` (form only, see [`ErasedLaneStructure::bind_public`]).
    ///
    /// # Errors
    /// [`Error::Wire`] for a corrupt or truncated encoding, [`Error::Mismatch`] for one of another type.
    pub fn bind_public(&self, bytes: &[u8]) -> Result<DynPublic> {
        self.0.bind_public(bytes)
    }

    /// Bind a public that arrived as raw bytes: its declared `payload_len` must equal the bound value's. A bound
    /// public must be of this structure and is returned as is (shared).
    ///
    /// # Errors
    /// [`Error::Wire`] when the declared `payload_len` differs from the bound value's, [`Error::Mismatch`] for a
    /// bound public of another type.
    pub fn bind(&self, pp: &DynPublic) -> Result<DynPublic> {
        pp.bind_with(
            |bytes| self.bind_public(bytes),
            |bound| self.0.check_public(bound),
        )
    }

    /// The erased trait object.
    pub fn erased(&self) -> &dyn ErasedLaneStructure {
        &*self.0
    }
}

impl std::fmt::Debug for DynLaneStructure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "DynLaneStructure({})", self.0.name())
    }
}

impl LaneStructure for DynLaneStructure {
    type Public = DynPublic;
    type Item = DynItem;
    type Lane = LaneBox;

    fn name(&self) -> String {
        self.0.name()
    }
    fn derive_public(&self, seed: &Seed) -> DynPublic {
        self.0.derive_public(seed)
    }
    fn min_rows(&self) -> u32 {
        self.0.min_rows()
    }
    /// An unbound or foreign `pp` gives an invalid item, which every lane rejects.
    fn item(&self, pp: &DynPublic, rho: u32, key: &[u8]) -> DynItem {
        self.0
            .item(pp, rho, key)
            .unwrap_or_else(|_| DynItem::invalid())
    }
    fn query_of(&self, item: &DynItem) -> QueryVector {
        self.0
            .query_of(item)
            .unwrap_or(QueryVector::Dense(Vec::new()))
    }
    fn lane_hash(&self, pp: &DynPublic, key: &[u8], lanes: u32) -> u32 {
        self.0.lane_hash(pp, key, lanes).unwrap_or(0)
    }
    fn new_lane(&self, rho: u32) -> Result<LaneBox> {
        self.0.new_lane(rho)
    }
    fn try_insert(&self, lane: &mut LaneBox, item: &DynItem, id: u32) -> Insertion {
        self.0
            .try_insert(lane, item, id)
            .unwrap_or(Insertion::Rejected { steps: 0 })
    }
    fn is_full(&self, lane: &LaneBox) -> bool {
        self.0.is_full(lane).unwrap_or(true)
    }
    fn solve(
        &self,
        pp: &DynPublic,
        rho: u32,
        items: &[DynItem],
        recs: &dyn LaneRecords,
        seed: &Seed,
    ) -> Result<Vec<u16>> {
        self.0.solve(pp, rho, items, recs, seed)
    }
}

/// The three shapes an adapter-expression leaf can have (`AdapterEntry::shape`): the enum of erased adapters that
/// the registry's `build` returns.
#[derive(Clone, Debug)]
pub enum DynAdapterAny {
    /// A probe adapter, with its capability flags.
    Probe(DynAdapter),
    /// A linear adapter.
    Linear(DynLinearAdapter),
    /// A lane structure.
    Lane(DynLaneStructure),
}

impl DynAdapterAny {
    /// The expression spelling of the wrapped adapter.
    pub fn name(&self) -> String {
        match self {
            DynAdapterAny::Probe(a) => keyword_pir_core::Adapter::name(a),
            DynAdapterAny::Linear(a) => a.name(),
            DynAdapterAny::Lane(a) => a.name(),
        }
    }
}

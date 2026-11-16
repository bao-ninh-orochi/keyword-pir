//! The keyword-level erased object: [`ErasedKeywordPir`] and [`Erase`], which wraps any typed
//! [`KeywordPir`] so that dispatcher arms and `assemble` yield the same object type.
//!
//! The dyn path costs a few boxes per message. It is for exploration, tests and the matrix test, never for
//! contract timing (D34).
use crate::pir::{ClientBox, ServerBox, StateBox, client_mut, server_ref, take_box};
use crate::wire::{DynPublic, Msg, bind_as};
#[cfg(doc)]
use keyword_pir_core::Error;
use keyword_pir_core::rand_core::CryptoRng;
use keyword_pir_core::{
    Bounds, BuildCtx, ConstructionKind, CostReport, KeywordPir, KeywordPlan, KvSource, Result,
    SetupReport, StoreShape, Wire,
};
use std::any::Any;

/// What an erased keyword setup returns.
pub struct ErasedKeywordSetup {
    /// `pp`, bound.
    pub public: DynPublic,
    /// `cpriv`.
    pub client: ClientBox,
    /// `DB~` and the adapter's server data.
    pub server: ServerBox,
    /// All phase records plus the adapter's counters.
    pub report: SetupReport,
}

impl std::fmt::Debug for ErasedKeywordSetup {
    /// The public and the report; the client state and the server data are not printed.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ErasedKeywordSetup")
            .field("public", &self.public)
            .field("report", &self.report)
            .finish_non_exhaustive()
    }
}

/// A JSON-serialisable description of a construction for one key: the construction, its theorem, `d`, the
/// number of instances, the key length and the public size, and `server_view = attached` when the server view is
/// given. It records no per-key probes, partitions or lanes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TraceTree {
    /// Node label.
    pub node: String,
    /// Named facts.
    pub fields: Vec<(String, String)>,
    /// Sub-nodes.
    pub children: Vec<TraceTree>,
}

impl TraceTree {
    /// A leaf with no facts.
    pub fn new(node: impl Into<String>) -> Self {
        TraceTree {
            node: node.into(),
            fields: Vec::new(),
            children: Vec::new(),
        }
    }

    /// Add a fact.
    #[must_use]
    #[allow(clippy::needless_pass_by_value)] // `.field("k", n)` takes the value itself, never `&n`
    pub fn field(mut self, name: impl Into<String>, value: impl ToString) -> Self {
        self.fields.push((name.into(), value.to_string()));
        self
    }

    /// Add a child.
    #[must_use]
    pub fn child(mut self, c: TraceTree) -> Self {
        self.children.push(c);
        self
    }
}

/// Object-safe keyword PIR.
pub trait ErasedKeywordPir: Send + Sync {
    /// [`KeywordPir::name`].
    fn name(&self) -> String;
    /// [`KeywordPir::kind`].
    fn kind(&self) -> ConstructionKind;
    /// [`KeywordPir::plan`].
    ///
    /// # Errors
    /// As [`KeywordPir::plan`].
    fn plan(&self, store: &StoreShape) -> Result<KeywordPlan>;
    /// [`KeywordPir::setup`].
    ///
    /// # Errors
    /// As [`KeywordPir::setup`].
    fn setup(
        &self,
        kv: &dyn KvSource,
        ctx: &mut BuildCtx,
        rng: &mut dyn CryptoRng,
    ) -> Result<ErasedKeywordSetup>;
    /// [`KeywordPir::client_init`].
    ///
    /// # Errors
    /// As [`KeywordPir::client_init`], and [`Error::Mismatch`] for a public, client secret of another type.
    fn client_init(&self, pp: &DynPublic) -> Result<ClientBox>;
    /// [`KeywordPir::query`].
    ///
    /// # Errors
    /// As [`KeywordPir::query`], and [`Error::Mismatch`] for a public, client secret, state of another type.
    fn query(
        &self,
        pp: &DynPublic,
        cp: &mut ClientBox,
        key: &[u8],
        rng: &mut dyn CryptoRng,
    ) -> Result<(Msg, StateBox)>;
    /// [`KeywordPir::answer`].
    ///
    /// # Errors
    /// As [`KeywordPir::answer`], and [`Error::Mismatch`] for a public, database of another type.
    fn answer(&self, pp: &DynPublic, db: &(dyn Any + Send + Sync), q: &Msg) -> Result<Msg>;
    /// [`KeywordPir::recover`].
    ///
    /// # Errors
    /// As [`KeywordPir::recover`], and [`Error::Mismatch`] for a public, client secret, state of another type.
    fn recover(
        &self,
        pp: &DynPublic,
        cp: &mut ClientBox,
        st: StateBox,
        a: &Msg,
    ) -> Result<Option<Vec<u8>>>;
    /// [`KeywordPir::bounds`].
    ///
    /// # Errors
    /// As [`KeywordPir::bounds`], and [`Error::Mismatch`] for a public of another type.
    fn bounds(&self, pp: &DynPublic) -> Result<Bounds>;
    /// [`KeywordPir::cost`].
    ///
    /// # Errors
    /// As [`KeywordPir::cost`], and [`Error::Mismatch`] for a public of another type.
    fn cost(&self, pp: &DynPublic) -> Result<CostReport>;
    /// Decode the inner encoding of a `Public`, validate it (its bounds must be computable) and cache it.
    ///
    /// # Errors
    /// [`Error::Wire`] for a corrupt or truncated encoding, [`Error::Mismatch`] for one of another type.
    fn bind_public(&self, bytes: &[u8]) -> Result<DynPublic>;
    /// Describe how `key` travels; `db` (the server view) is shown only when given.
    ///
    /// # Errors
    /// [`Error::Mismatch`] for a public or database of another type, and the errors of the construction's `locate`
    /// step for a key it rejects.
    fn trace(
        &self,
        pp: &DynPublic,
        db: Option<&(dyn Any + Send + Sync)>,
        key: &[u8],
    ) -> Result<TraceTree>;
}

/// The [`TraceTree`] of a construction for one key: one implementation for the erased object and for typed
/// callers.
///
/// # Errors
/// Whatever `bounds` reports for `pp`.
pub fn describe<K: KeywordPir>(
    k: &K,
    pp: &K::Public,
    server_view: bool,
    key: &[u8],
) -> Result<TraceTree> {
    let b = k.bounds(pp)?;
    let mut t = TraceTree::new(k.name())
        .field("construction", format!("{:?}", k.kind()))
        .field("theorem", b.theorem)
        .field("probes", b.d)
        .field("instances", b.instances)
        .field("key_bytes", key.len())
        .field("public_payload_bytes", Wire::payload_len(pp));
    if server_view {
        t = t.field("server_view", "attached");
    }
    Ok(t)
}

/// Erases any typed [`KeywordPir`].
///
/// `bind_public` suits a `Public` that holds no nested [`DynPublic`]. A scheme assembled from erased components
/// (`GenericPublic<DynPublic, DynPublic>` and the like) uses [`EraseBound`].
pub struct Erase<K>(pub K);

impl<K: KeywordPir + Send + Sync + 'static> ErasedKeywordPir for Erase<K> {
    fn name(&self) -> String {
        self.0.name()
    }
    fn kind(&self) -> ConstructionKind {
        self.0.kind()
    }
    fn plan(&self, store: &StoreShape) -> Result<KeywordPlan> {
        self.0.plan(store)
    }
    fn setup(
        &self,
        kv: &dyn KvSource,
        ctx: &mut BuildCtx,
        rng: &mut dyn CryptoRng,
    ) -> Result<ErasedKeywordSetup> {
        let s = self.0.setup(kv, ctx, rng)?;
        Ok(ErasedKeywordSetup {
            public: DynPublic::bound(s.public),
            client: Box::new(s.client),
            server: Box::new(s.server),
            report: s.report,
        })
    }
    fn client_init(&self, pp: &DynPublic) -> Result<ClientBox> {
        Ok(Box::new(self.0.client_init(pp.borrow::<K::Public>()?)?))
    }
    fn query(
        &self,
        pp: &DynPublic,
        cp: &mut ClientBox,
        key: &[u8],
        rng: &mut dyn CryptoRng,
    ) -> Result<(Msg, StateBox)> {
        let (q, st) = self.0.query(
            pp.borrow::<K::Public>()?,
            client_mut::<K::ClientPriv>(cp)?,
            key,
            rng,
        )?;
        Ok((Msg::typed(q), Box::new(st)))
    }
    fn answer(&self, pp: &DynPublic, db: &(dyn Any + Send + Sync), q: &Msg) -> Result<Msg> {
        let q = q.decoded::<K::Query>()?;
        Ok(Msg::typed(self.0.answer(
            pp.borrow::<K::Public>()?,
            server_ref::<K::ServerDb>(db)?,
            &q,
        )?))
    }
    fn recover(
        &self,
        pp: &DynPublic,
        cp: &mut ClientBox,
        st: StateBox,
        a: &Msg,
    ) -> Result<Option<Vec<u8>>> {
        let st = take_box::<K::QueryState>(st, "query state of another construction")?;
        let a = a.decoded::<K::Answer>()?;
        self.0.recover(
            pp.borrow::<K::Public>()?,
            client_mut::<K::ClientPriv>(cp)?,
            st,
            &a,
        )
    }
    fn bounds(&self, pp: &DynPublic) -> Result<Bounds> {
        self.0.bounds(pp.borrow::<K::Public>()?)
    }
    fn cost(&self, pp: &DynPublic) -> Result<CostReport> {
        self.0.cost(pp.borrow::<K::Public>()?)
    }
    fn bind_public(&self, bytes: &[u8]) -> Result<DynPublic> {
        bind_as::<K::Public>(bytes, |_| Ok(()), |pp| self.0.bounds(pp).map(drop))
    }
    fn trace(
        &self,
        pp: &DynPublic,
        db: Option<&(dyn Any + Send + Sync)>,
        key: &[u8],
    ) -> Result<TraceTree> {
        let typed = pp.borrow::<K::Public>()?;
        if let Some(db) = db {
            server_ref::<K::ServerDb>(db)?;
        }
        describe(&self.0, typed, db.is_some(), key)
    }
}

impl<K: KeywordPir> std::fmt::Debug for Erase<K> {
    /// The scheme's name only.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("Erase").field(&self.0.name()).finish()
    }
}

/// Binds the `DynPublic`s that a freshly decoded `K::Public` nests: for each, run the erased component's `bind`
/// (`DynPir::bind`, `DynAdapter::bind`, ..) and put the bound value back.
pub type BindKeywordParts<K> = fn(&K, &mut <K as KeywordPir>::Public) -> Result<()>;

/// [`Erase`] for a scheme whose `Public` nests [`DynPublic`]s, which is every scheme `assemble` builds
/// (`Reduction<DynPir, Dyn*Adapter>`): `Wire::decode` leaves the nested publics [`DynPublic::Raw`] and every
/// call rejects those, so `bind_public` runs the `parts` hook (each component binds its own part) before it
/// validates the public with `bounds`. Everything else is [`Erase`].
pub struct EraseBound<K: KeywordPir> {
    erase: Erase<K>,
    parts: BindKeywordParts<K>,
}

impl<K: KeywordPir> std::fmt::Debug for EraseBound<K> {
    /// The scheme's name only.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("EraseBound")
            .field(&self.erase.0.name())
            .finish()
    }
}

impl<K: KeywordPir> EraseBound<K> {
    /// Erase `k`; `parts` binds the nested publics of a decoded `K::Public`.
    pub fn new(k: K, parts: BindKeywordParts<K>) -> Self {
        EraseBound {
            erase: Erase(k),
            parts,
        }
    }

    /// The typed scheme.
    pub fn inner(&self) -> &K {
        &self.erase.0
    }
}

impl<K: KeywordPir + Send + Sync + 'static> ErasedKeywordPir for EraseBound<K> {
    fn name(&self) -> String {
        self.erase.name()
    }
    fn kind(&self) -> ConstructionKind {
        self.erase.kind()
    }
    fn plan(&self, store: &StoreShape) -> Result<KeywordPlan> {
        self.erase.plan(store)
    }
    fn setup(
        &self,
        kv: &dyn KvSource,
        ctx: &mut BuildCtx,
        rng: &mut dyn CryptoRng,
    ) -> Result<ErasedKeywordSetup> {
        self.erase.setup(kv, ctx, rng)
    }
    fn client_init(&self, pp: &DynPublic) -> Result<ClientBox> {
        self.erase.client_init(pp)
    }
    fn query(
        &self,
        pp: &DynPublic,
        cp: &mut ClientBox,
        key: &[u8],
        rng: &mut dyn CryptoRng,
    ) -> Result<(Msg, StateBox)> {
        self.erase.query(pp, cp, key, rng)
    }
    fn answer(&self, pp: &DynPublic, db: &(dyn Any + Send + Sync), q: &Msg) -> Result<Msg> {
        self.erase.answer(pp, db, q)
    }
    fn recover(
        &self,
        pp: &DynPublic,
        cp: &mut ClientBox,
        st: StateBox,
        a: &Msg,
    ) -> Result<Option<Vec<u8>>> {
        self.erase.recover(pp, cp, st, a)
    }
    fn bounds(&self, pp: &DynPublic) -> Result<Bounds> {
        self.erase.bounds(pp)
    }
    fn cost(&self, pp: &DynPublic) -> Result<CostReport> {
        self.erase.cost(pp)
    }
    fn bind_public(&self, bytes: &[u8]) -> Result<DynPublic> {
        bind_as::<K::Public>(
            bytes,
            |pp| (self.parts)(&self.erase.0, pp),
            |pp| self.erase.0.bounds(pp).map(drop),
        )
    }
    fn trace(
        &self,
        pp: &DynPublic,
        db: Option<&(dyn Any + Send + Sync)>,
        key: &[u8],
    ) -> Result<TraceTree> {
        self.erase.trace(pp, db, key)
    }
}

//! One interface over a typed construction and an erased one.

use keyword_pir_core::{
    Bounds, BuildCtx, ConstructionKind, CostReport, KeywordPir, KeywordPlan, KvSource,
    Result as CoreResult, SetupReport, StoreShape, Wire,
};
use keyword_pir_erased::{
    ClientBox, DynPublic, ErasedKeywordPir, Msg, ServerBox, StateBox, TraceTree,
};
use rand_chacha::ChaCha20Rng;

/// What a built instance holds.
pub struct Built<S: Scheme + ?Sized> {
    /// `pp`.
    pub pp: S::Pp,
    /// `cpriv`.
    pub cp: S::Cp,
    /// `DB~` and the adapter's server data.
    pub db: S::Db,
    /// The phases of Setup.
    pub report: SetupReport,
}

impl<S: Scheme + ?Sized> std::fmt::Debug for Built<S> {
    /// The phase report only: the public, the client secret and the database are not printed.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Built")
            .field("report", &self.report)
            .finish_non_exhaustive()
    }
}

/// A keyword PIR, typed or erased.
pub trait Scheme {
    /// `pp`.
    type Pp: Wire;
    /// `cpriv`.
    type Cp;
    /// `DB~`.
    type Db;
    /// A query.
    type Q: Wire;
    /// The query state.
    type St;
    /// An answer.
    type A: Wire;

    /// The construction's name.
    fn name(&self) -> String;
    /// The construction.
    fn kind(&self) -> ConstructionKind;
    /// Plan from sizes alone.
    ///
    /// # Errors
    /// What the construction reports for an unplannable shape.
    fn plan(&self, s: &StoreShape) -> CoreResult<KeywordPlan>;
    /// `Setup`.
    ///
    /// # Errors
    /// What the construction reports when it cannot be built on `kv`.
    fn setup(
        &self,
        kv: &dyn KvSource,
        ctx: &mut BuildCtx,
        rng: &mut ChaCha20Rng,
    ) -> CoreResult<Built<Self>>;
    /// `Query`.
    ///
    /// # Errors
    /// What the construction reports for a key it cannot query.
    fn query(
        &self,
        pp: &Self::Pp,
        cp: &mut Self::Cp,
        key: &[u8],
        rng: &mut ChaCha20Rng,
    ) -> CoreResult<(Self::Q, Self::St)>;
    /// `Answer`.
    ///
    /// # Errors
    /// What the construction reports for a query that does not fit the database.
    fn answer(&self, pp: &Self::Pp, db: &Self::Db, q: &Self::Q) -> CoreResult<Self::A>;
    /// `Recover`.
    ///
    /// # Errors
    /// What the construction reports for an answer that does not fit the query state.
    fn recover(
        &self,
        pp: &Self::Pp,
        cp: &mut Self::Cp,
        st: Self::St,
        a: &Self::A,
    ) -> CoreResult<Option<Vec<u8>>>;
    /// The built cost columns.
    ///
    /// # Errors
    /// What the construction reports when the public parameters carry no shape.
    fn cost(&self, pp: &Self::Pp) -> CoreResult<CostReport>;
    /// The built bounds.
    ///
    /// # Errors
    /// What the construction reports when the public parameters carry no shape.
    fn bounds(&self, pp: &Self::Pp) -> CoreResult<Bounds>;
    /// The construction-level facts of a key; the server's view is attached only when `db` is given.
    ///
    /// # Errors
    /// What the construction reports for its bounds.
    fn describe(&self, pp: &Self::Pp, db: Option<&Self::Db>, key: &[u8]) -> CoreResult<TraceTree>;
}

/// A typed construction.
pub struct Typed<K>(pub K);

impl<K: KeywordPir> std::fmt::Debug for Typed<K> {
    /// The construction's name only.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("Typed").field(&self.0.name()).finish()
    }
}

impl<K: KeywordPir> Scheme for Typed<K> {
    type Pp = K::Public;
    type Cp = K::ClientPriv;
    type Db = K::ServerDb;
    type Q = K::Query;
    type St = K::QueryState;
    type A = K::Answer;

    fn name(&self) -> String {
        self.0.name()
    }
    fn kind(&self) -> ConstructionKind {
        self.0.kind()
    }
    fn plan(&self, s: &StoreShape) -> CoreResult<KeywordPlan> {
        self.0.plan(s)
    }
    fn setup(
        &self,
        kv: &dyn KvSource,
        ctx: &mut BuildCtx,
        rng: &mut ChaCha20Rng,
    ) -> CoreResult<Built<Self>> {
        let s = self.0.setup(kv, ctx, rng)?;
        Ok(Built {
            pp: s.public,
            cp: s.client,
            db: s.server,
            report: s.report,
        })
    }
    fn query(
        &self,
        pp: &K::Public,
        cp: &mut K::ClientPriv,
        key: &[u8],
        rng: &mut ChaCha20Rng,
    ) -> CoreResult<(K::Query, K::QueryState)> {
        self.0.query(pp, cp, key, rng)
    }
    fn answer(&self, pp: &K::Public, db: &K::ServerDb, q: &K::Query) -> CoreResult<K::Answer> {
        self.0.answer(pp, db, q)
    }
    fn recover(
        &self,
        pp: &K::Public,
        cp: &mut K::ClientPriv,
        st: K::QueryState,
        a: &K::Answer,
    ) -> CoreResult<Option<Vec<u8>>> {
        self.0.recover(pp, cp, st, a)
    }
    fn cost(&self, pp: &K::Public) -> CoreResult<CostReport> {
        self.0.cost(pp)
    }
    fn bounds(&self, pp: &K::Public) -> CoreResult<Bounds> {
        self.0.bounds(pp)
    }
    fn describe(
        &self,
        pp: &K::Public,
        db: Option<&K::ServerDb>,
        key: &[u8],
    ) -> CoreResult<TraceTree> {
        keyword_pir_erased::describe(&self.0, pp, db.is_some(), key)
    }
}

/// An erased construction (the `dyn` path).
pub struct Dyn(pub Box<dyn ErasedKeywordPir>);

impl std::fmt::Debug for Dyn {
    /// The construction's name only.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("Dyn").field(&self.0.name()).finish()
    }
}

impl Scheme for Dyn {
    type Pp = DynPublic;
    type Cp = ClientBox;
    type Db = ServerBox;
    type Q = Msg;
    type St = StateBox;
    type A = Msg;

    fn name(&self) -> String {
        self.0.name()
    }
    fn kind(&self) -> ConstructionKind {
        self.0.kind()
    }
    fn plan(&self, s: &StoreShape) -> CoreResult<KeywordPlan> {
        self.0.plan(s)
    }
    fn setup(
        &self,
        kv: &dyn KvSource,
        ctx: &mut BuildCtx,
        rng: &mut ChaCha20Rng,
    ) -> CoreResult<Built<Self>> {
        let s = self.0.setup(kv, ctx, rng)?;
        Ok(Built {
            pp: s.public,
            cp: s.client,
            db: s.server,
            report: s.report,
        })
    }
    fn query(
        &self,
        pp: &DynPublic,
        cp: &mut ClientBox,
        key: &[u8],
        rng: &mut ChaCha20Rng,
    ) -> CoreResult<(Msg, StateBox)> {
        self.0.query(pp, cp, key, rng)
    }
    fn answer(&self, pp: &DynPublic, db: &ServerBox, q: &Msg) -> CoreResult<Msg> {
        self.0.answer(pp, &**db, q)
    }
    fn recover(
        &self,
        pp: &DynPublic,
        cp: &mut ClientBox,
        st: StateBox,
        a: &Msg,
    ) -> CoreResult<Option<Vec<u8>>> {
        self.0.recover(pp, cp, st, a)
    }
    fn cost(&self, pp: &DynPublic) -> CoreResult<CostReport> {
        self.0.cost(pp)
    }
    fn bounds(&self, pp: &DynPublic) -> CoreResult<Bounds> {
        self.0.bounds(pp)
    }
    fn describe(
        &self,
        pp: &DynPublic,
        db: Option<&ServerBox>,
        key: &[u8],
    ) -> CoreResult<TraceTree> {
        self.0.trace(pp, db.map(|d| &**d), key)
    }
}

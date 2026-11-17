//! `KeywordPir`: a construction (keyword PIR = reduction x index PIR x adapter), and the plan it reports (D53).
use crate::bounds::Bounds;
use crate::cost::CostReport;
use crate::ctx::BuildCtx;
use crate::error::{Error, Result};
use crate::kv::KvSource;
use crate::plan::{Caps, ConstructionKind, StoreShape};
use crate::report::SetupReport;
use crate::wire::Wire;
use rand_core::CryptoRng;

/// Severity of a [`Note`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum NoteLevel {
    /// Informational.
    Info,
    /// A warning (e.g. a bound misses the recipe's target).
    Warn,
}

/// A message attached to a plan.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Note {
    /// Severity.
    pub level: NoteLevel,
    /// Text.
    pub text: String,
}

/// What `KeywordPir::plan` returns: cost, bounds and notes, from plans alone (no allocation).
#[derive(Clone, Debug, PartialEq)]
pub struct KeywordPlan {
    /// The cost columns.
    pub cost: CostReport,
    /// The bounds.
    pub bounds: Bounds,
    /// Notes.
    pub notes: Vec<Note>,
}

/// What [`KeywordPir::setup`] returns.
pub struct KeywordSetup<K: KeywordPir + ?Sized> {
    /// `pp`.
    pub public: K::Public,
    /// `cpriv`.
    pub client: K::ClientPriv,
    /// `DB~` and the adapter's server data.
    pub server: K::ServerDb,
    /// All phase records (absorbed children included) plus the adapter's counters.
    pub report: SetupReport,
}

/// Prints the report only: `cpriv` is the client's secret material and `pp`/`DB~` have no `Debug` bound.
impl<K: KeywordPir + ?Sized> std::fmt::Debug for KeywordSetup<K> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("KeywordSetup")
            .field("report", &self.report)
            .finish_non_exhaustive()
    }
}

/// A keyword PIR (paper Figs. 2, 3 and 5; Sigma_hom is the shaded lines of Fig. 3). Implemented by the four reduction types of `keyword-pir-compose`.
///
/// The laws (round trip, `None` for absent keys within a Clopper-Pearson bound, plan equals built costs on payload
/// columns) belong to `keyword_pir_conformance!`.
pub trait KeywordPir {
    /// `pp`.
    type Public: Wire + Send + Sync + 'static;
    /// `cpriv`.
    type ClientPriv: Send + 'static;
    /// `DB~`.
    type ServerDb: Send + Sync + 'static;
    /// `qu`.
    type Query: Wire + Send + Sync + 'static;
    /// `st`.
    type QueryState: Send + 'static;
    /// `ans`.
    type Answer: Wire + Send + Sync + 'static;

    /// Construction id plus its parts.
    fn name(&self) -> String;
    /// Theorem selector for bounds and costs.
    fn kind(&self) -> ConstructionKind;
    /// The capability flags of the index PIR this construction runs. The conformance laws read it: a keyword PIR
    /// over a client-keyed index PIR ([`Caps::CLIENT_KEYS`], D144) gets the keyed variants of S1 and S2. The default,
    /// for a keyword PIR that is not built over one index PIR, is no flag.
    fn index_caps(&self) -> Caps {
        Caps::NONE
    }
    /// Cost, bounds and notes from plans. Allocates nothing proportional to the number of keys and runs no
    /// `Encode`.
    fn plan(&self, store: &StoreShape) -> Result<KeywordPlan>;
    /// `KeywordPir.Setup`; `SetupReport::new(ctx.take_phases(), encode_report)` includes every absorbed child.
    fn setup<R: CryptoRng + ?Sized>(
        &self,
        kv: &dyn KvSource,
        ctx: &mut BuildCtx,
        rng: &mut R,
    ) -> Result<KeywordSetup<Self>>;
    /// Rebuild `cpriv` from a deserialized `pp`.
    fn client_init(&self, _pp: &Self::Public) -> Result<Self::ClientPriv> {
        Err(Error::unsupported("client_init"))
    }
    /// `KeywordPir.Query` for `key`. `rng` supplies the client's secrets and must be fresh and secret, as for
    /// [`crate::IndexPir::query`] (**Query randomness**): a generator the server can recompute reveals the keyword.
    fn query<R: CryptoRng + ?Sized>(
        &self,
        pp: &Self::Public,
        cpriv: &mut Self::ClientPriv,
        key: &[u8],
        rng: &mut R,
    ) -> Result<(Self::Query, Self::QueryState)>;
    /// `KeywordPir.Answer`.
    fn answer(
        &self,
        pp: &Self::Public,
        db: &Self::ServerDb,
        q: &Self::Query,
    ) -> Result<Self::Answer>;
    /// `KeywordPir.Recover`; `None` is the paper's bottom.
    fn recover(
        &self,
        pp: &Self::Public,
        cpriv: &mut Self::ClientPriv,
        st: Self::QueryState,
        a: &Self::Answer,
    ) -> Result<Option<Vec<u8>>>;
    /// Theorems 1-4 for a built instance.
    fn bounds(&self, pp: &Self::Public) -> Result<Bounds>;
    /// The Table I/II columns for a built instance (singular `cost`, D53).
    fn cost(&self, pp: &Self::Public) -> Result<CostReport>;
}

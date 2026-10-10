//! Profiles, sizes, seeds and failures shared by every check (design `08` section 1).
//!
//! Randomness is a `ChaCha20Rng` seeded from SHAKE128 of `(suite, property, case, tier)` and the optional
//! `KWPIR_TESTKIT_SEED` override, so a failure prints everything needed to reproduce it.
use keyword_pir_core::PlainSpace;
use keyword_pir_core::rand_core::SeedableRng;
use keyword_pir_hash::{derive_seed, derive_seed_indexed, master_from_u64};
use rand_chacha::ChaCha20Rng;
use std::fmt;

/// Size tier of a run. `Tiny` is the CI default, `Small` is local, `Heavy` runs on `workflow_dispatch`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Tier {
    /// CI default (whole testkit under about 90 s).
    Tiny,
    /// Local runs.
    Small,
    /// `workflow_dispatch` runs; selected with `KWPIR_TESTKIT_PROFILE=heavy`.
    Heavy,
}

impl Tier {
    /// The tier named by `KWPIR_TESTKIT_PROFILE` (`tiny`, `small`, `heavy`), `Tiny` if unset or unknown.
    pub fn from_env() -> Tier {
        match std::env::var("KWPIR_TESTKIT_PROFILE").as_deref() {
            Ok("small") => Tier::Small,
            Ok("heavy") => Tier::Heavy,
            _ => Tier::Tiny,
        }
    }
}

/// What a check found wrong. One kind per negative control (design `08` section 2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
#[allow(missing_docs)] // names mirror the property that raises them
pub enum FailureKind {
    Statistical,
    Roundtrip,
    EdgeError,
    SetupImpure,
    SecretFromSeed,
    Wire,
    ServerImpure,
    QueryShape,
    BudgetWrongCell,
    MetadataPanic,
    PlanMismatch,
    ClientInit,
    AnswerNeFinalize,
    AggSum,
    AggD1,
    OrderDependent,
    SumBeforeFinalize,
    Alignment,
    SumBound,
    Available,
    MatVec,
    SetupLaw,
    UnitRow,
    CoeffRange,
    SparseNormalForm,
    SupportLeak,
    EdgeValues,
    ColumnBound,
    PresentDecode,
    AbsentFp,
    PublicNotPublic,
    PublicLeak,
    Nondeterministic,
    PhaseLog,
    LocateTotal,
    EdgeStore,
    Panic,
    ConfigMismatch,
    PartiteProbe,
    PartiteSizes,
    WindowShape,
    W2,
    UnitWindow,
    PickFp,
    K1Rate,
    SumDecode,
    Coefficients,
    MergeNotOne,
    MergeKey,
    LinearGeometry,
    LinearDecode,
    PlacementFp,
    Unplaced,
    LaneShowsFp,
    LaneRejectMutates,
    LaneUnsolvable,
    LaneFirst,
    LaneOrder,
    CompilerDecode,
    CompilerCoef,
    RowWindow,
    KwE2e,
    KwCosts,
    KwBounds,
    KwDeterminism,
    KwStructure,
    KwShape,
    KwClient,
    KwAbsent,
    KwAlign,
}

/// A failed check: which law, where, and how to reproduce it.
#[derive(Clone, Debug)]
pub struct Failure {
    /// The kind a negative control asserts on.
    pub kind: FailureKind,
    /// Suite name (module path of the macro invocation).
    pub suite: String,
    /// Property (check function) name.
    pub property: &'static str,
    /// Case number inside the property.
    pub case: u32,
    /// Hex of the seed that reproduces the case (`KWPIR_TESTKIT_SEED`).
    pub seed_hex: String,
    /// What went wrong.
    pub detail: String,
}

impl Failure {
    /// A failure with no location yet (statistics helpers); callers stamp it with [`Knobs::fail`] or
    /// [`Failure::with_kind`].
    pub fn new(kind: FailureKind, detail: impl Into<String>) -> Failure {
        Failure {
            kind,
            suite: String::new(),
            property: "",
            case: 0,
            seed_hex: String::new(),
            detail: detail.into(),
        }
    }

    /// The same failure under another kind.
    pub fn with_kind(mut self, kind: FailureKind) -> Failure {
        self.kind = kind;
        self
    }
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}/{} case={} seed={} [{:?}] {}",
            self.suite, self.property, self.case, self.seed_hex, self.kind, self.detail
        )
    }
}

impl std::error::Error for Failure {}

/// Result of one check.
pub type Check = Result<(), Failure>;

/// Test sizes, options and the seed source of one suite.
#[derive(Clone, Debug)]
pub struct Knobs {
    /// Size tier, never above the suite's cap.
    pub tier: Tier,
    /// Suite name.
    pub suite: String,
    /// `(property, reason)` pairs that are skipped; skips are printed.
    pub skip: Vec<(&'static str, &'static str)>,
    /// Client query budget of a stateful PIR (`stateful = N` option).
    pub stateful: Option<u64>,
    /// The PIR has no seed-dependent public data (skips the "other seed differs" half of `setup_is_pure`).
    pub seedless: bool,
    /// The PIR's query is not randomised (skips `client_secrets_from_rng_only`; MockPir must not need it).
    pub secret_free: bool,
    /// Largest number of instances in the additive checks.
    pub d_max: u32,
    /// `kappa` of the adapter and keyword suites (`PIR` suites use the PIR's own).
    pub kappa: u32,
    /// Value bytes of the adapter and keyword suites.
    pub value_len: usize,
    /// The `rate_in` exact-law test (rate within `[claim/4, claim]`) is also run for absent-key rates.
    pub exact_xi: bool,
    /// An empty store is accepted (`true`) or rejected (`false`) by the adapter under test.
    pub empty_store_ok: bool,
    /// Smallest store the adapter accepts (`encode_robust` starts here).
    pub min_store: usize,
    /// Relative tolerance of a modelled (`PlanBasis::Model`) linear plan against the built matrix, for
    /// placements whose shape is a model rather than a formula (default 0: exact).
    pub plan_tolerance: f64,
    /// Declared support bound of a linear adapter's query vector (the Ribbon `beta`), if any.
    pub max_support: Option<usize>,
    base: [u8; 32],
    over: Option<[u8; 32]>,
}

impl Knobs {
    /// Knobs for `suite` at the env tier capped at `cap`.
    pub fn new(suite: &str, cap: Tier) -> Knobs {
        let tier = Tier::from_env().min(cap);
        let over = std::env::var("KWPIR_TESTKIT_SEED").ok().and_then(|s| {
            if s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()) {
                let mut b = [0u8; 32];
                for (i, c) in b.iter_mut().enumerate() {
                    *c = u8::from_str_radix(&s[2 * i..2 * i + 2], 16).ok()?;
                }
                Some(b)
            } else {
                None
            }
        });
        let base = derive_seed(&master_from_u64(0), &format!("testkit/v1/{suite}"));
        Knobs {
            tier,
            suite: suite.to_string(),
            skip: Vec::new(),
            stateful: None,
            seedless: false,
            secret_free: false,
            d_max: 4,
            kappa: 8,
            value_len: 16,
            exact_xi: false,
            empty_store_ok: false,
            min_store: 1,
            max_support: None,
            plan_tolerance: 0.0,
            base,
            over,
        }
    }

    /// True (and prints the reason) if `property` is skipped.
    pub fn skip_note(&self, property: &str) -> bool {
        if let Some((_, why)) = self.skip.iter().find(|(p, _)| *p == property) {
            eprintln!("[testkit] SKIP {}/{property}: {why}", self.suite);
            true
        } else {
            false
        }
    }

    fn case_seed(&self, property: &str, case: u32) -> [u8; 32] {
        if let Some(o) = self.over {
            return o;
        }
        let per_property = derive_seed(&self.base, &format!("{property}/{:?}", self.tier));
        derive_seed_indexed(&per_property, "case", u64::from(case))
    }

    /// The deterministic generator of `(property, case)`.
    pub fn rng(&self, property: &str, case: u32) -> ChaCha20Rng {
        ChaCha20Rng::from_seed(self.case_seed(property, case))
    }

    /// A `u64` seed for `Seed::from_u64` derived from `(property, case)`.
    pub fn seed_u64(&self, property: &str, case: u32) -> u64 {
        let s = self.case_seed(property, case);
        u64::from_le_bytes([s[0], s[1], s[2], s[3], s[4], s[5], s[6], s[7]])
    }

    /// A failure located at `(property, case)`.
    pub fn fail(
        &self,
        kind: FailureKind,
        property: &'static str,
        case: u32,
        detail: impl Into<String>,
    ) -> Failure {
        let seed = self.case_seed(property, case);
        let seed_hex = crate::data::hex(&seed);
        Failure {
            kind,
            suite: self.suite.clone(),
            property,
            case,
            seed_hex,
            detail: detail.into(),
        }
    }

    /// Stamp a statistics failure with its location and the kind the caller asserts on.
    pub fn stamp(
        &self,
        kind: FailureKind,
        property: &'static str,
        case: u32,
        f: Failure,
    ) -> Failure {
        self.fail(kind, property, case, f.detail)
    }

    /// Database sizes `N` of the PIR suites.
    pub fn pir_sizes(&self) -> Vec<u64> {
        let mut v = vec![1, 2, 7, 64];
        if self.tier >= Tier::Small {
            v.extend([1000, 4097]);
        }
        if self.tier >= Tier::Heavy {
            v.push(65_536);
        }
        v
    }

    /// Sampled indices per size.
    pub fn indices_per_size(&self) -> usize {
        match self.tier {
            Tier::Tiny => 16,
            Tier::Small => 64,
            Tier::Heavy => 256,
        }
    }

    /// Store size `m` of the adapter suites.
    pub fn store_m(&self) -> usize {
        match self.tier {
            Tier::Tiny => 200,
            Tier::Small => 2000,
            Tier::Heavy => 20_000,
        }
    }

    /// Absent keys of the false-positive tests.
    pub fn absent_keys(&self) -> u64 {
        match self.tier {
            Tier::Tiny => 1 << 15,
            Tier::Small => 1 << 19,
            Tier::Heavy => 1 << 23,
        }
    }

    /// The plaintext space of the adapter and keyword suites.
    pub fn space(&self) -> PlainSpace {
        PlainSpace::pow2(self.kappa).unwrap_or_else(|_| PlainSpace::pow2(8).expect("kappa 8"))
    }
}

/// Map an `Err` of a core call to a located [`Failure`]: `kp_try!(k, "prop", Kind, case, expr)`.
#[macro_export]
#[doc(hidden)]
macro_rules! kp_try {
    ($k:expr, $prop:expr, $kind:expr, $case:expr, $e:expr) => {
        match $e {
            Ok(v) => v,
            Err(e) => {
                return Err($k.fail($kind, $prop, $case, format!("{e}")));
            }
        }
    };
}

/// Return a located failure when `cond` does not hold: `kp_ensure!(k, "prop", Kind, case, cond, "fmt", args..)`.
#[macro_export]
#[doc(hidden)]
macro_rules! kp_ensure {
    ($k:expr, $prop:expr, $kind:expr, $case:expr, $cond:expr, $($arg:tt)+) => {
        {
            let holds: bool = $cond;
            if !holds {
                return Err($k.fail($kind, $prop, $case, format!($($arg)+)));
            }
        }
    };
}

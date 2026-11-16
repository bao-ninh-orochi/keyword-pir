//! SETUP-DET and the delta target of the `setup` bench (F-BENA-04, F-BENA-18): a scheme whose timed Setup differs
//! from one trial to the next fails on `hint_digest` (the per-trial determinism check; `db_digest` is one untimed
//! encode, equal on every row by construction), and a failed run writes no row.
mod support;

use std::cell::Cell;

use keyword_pir_bench::catalog::{Catalog, Scale};
use keyword_pir_bench::csv::RowBuilder;
use keyword_pir_bench::error::BenchError;
use keyword_pir_bench::instance::{SelfCheckMode, SetupOutcome, SetupSpec, SetupVisitor};
use keyword_pir_bench::run;
use keyword_pir_core::rand_core::CryptoRng;
use keyword_pir_core::{
    Bounds, BuildCtx, ConstructionKind, CostReport, KeywordPir, KeywordPlan, KeywordSetup,
    KvSource, Result as CoreResult, Seed, StoreShape,
};
use keyword_pir_recipe::{DeltaTarget, ResolvedRecipe};
use keyword_pir_zoo::{ArmInfo, BenchKeyword, KeywordVisitor, ShapeProbe, dispatch};
use support::*;

/// A scheme that behaves like `K` but, when `flaky`, runs its second and later Setups under a different
/// seed, so the public parameters of the trials differ (a non-deterministic setup).
struct Flaky<K> {
    inner: K,
    flaky: bool,
    calls: Cell<u8>,
}

impl<K: KeywordPir> KeywordPir for Flaky<K> {
    type Public = K::Public;
    type ClientPriv = K::ClientPriv;
    type ServerDb = K::ServerDb;
    type Query = K::Query;
    type QueryState = K::QueryState;
    type Answer = K::Answer;

    fn name(&self) -> String {
        self.inner.name()
    }
    fn kind(&self) -> ConstructionKind {
        self.inner.kind()
    }
    fn plan(&self, store: &StoreShape) -> CoreResult<KeywordPlan> {
        self.inner.plan(store)
    }
    fn setup<R: CryptoRng + ?Sized>(
        &self,
        kv: &dyn KvSource,
        ctx: &mut BuildCtx,
        rng: &mut R,
    ) -> CoreResult<KeywordSetup<Self>> {
        let n = self.calls.get();
        self.calls.set(n.saturating_add(1));
        let s = if self.flaky && n >= 1 {
            let mut other = BuildCtx::new(Seed::from_u64(u64::from(n))).with_threads(ctx.threads());
            self.inner.setup(kv, &mut other, rng)?
        } else {
            self.inner.setup(kv, ctx, rng)?
        };
        Ok(KeywordSetup {
            public: s.public,
            client: s.client,
            server: s.server,
            report: s.report,
        })
    }
    fn client_init(&self, pp: &Self::Public) -> CoreResult<Self::ClientPriv> {
        self.inner.client_init(pp)
    }
    fn query<R: CryptoRng + ?Sized>(
        &self,
        pp: &Self::Public,
        cpriv: &mut Self::ClientPriv,
        key: &[u8],
        rng: &mut R,
    ) -> CoreResult<(Self::Query, Self::QueryState)> {
        self.inner.query(pp, cpriv, key, rng)
    }
    fn answer(
        &self,
        pp: &Self::Public,
        db: &Self::ServerDb,
        q: &Self::Query,
    ) -> CoreResult<Self::Answer> {
        self.inner.answer(pp, db, q)
    }
    fn recover(
        &self,
        pp: &Self::Public,
        cpriv: &mut Self::ClientPriv,
        st: Self::QueryState,
        a: &Self::Answer,
    ) -> CoreResult<Option<Vec<u8>>> {
        self.inner.recover(pp, cpriv, st, a)
    }
    fn bounds(&self, pp: &Self::Public) -> CoreResult<Bounds> {
        self.inner.bounds(pp)
    }
    fn cost(&self, pp: &Self::Public) -> CoreResult<CostReport> {
        self.inner.cost(pp)
    }
}

impl<K: BenchKeyword> BenchKeyword for Flaky<K> {
    fn pir_info(&self) -> keyword_pir_core::PirInfo {
        self.inner.pir_info()
    }

    fn probe_shape(&self, kv: &dyn KvSource, ctx: &mut BuildCtx) -> CoreResult<ShapeProbe> {
        self.inner.probe_shape(kv, ctx)
    }
}

/// The setup visitor over a [`Flaky`] scheme.
struct FlakyVisitor {
    spec: SetupSpec,
    flaky: bool,
}

impl KeywordVisitor for FlakyVisitor {
    type Out = Result<SetupOutcome, BenchError>;

    fn visit<K: BenchKeyword>(self, k: K, arm: &ArmInfo, r: &ResolvedRecipe) -> Self::Out {
        let k = Flaky {
            inner: k,
            flaky: self.flaky,
            calls: Cell::new(0),
        };
        SetupVisitor { spec: self.spec }.visit(k, arm, r)
    }
}

fn spec(trials: u32) -> SetupSpec {
    SetupSpec {
        meta: fake_meta(),
        table: "dev".into(),
        dev: true,
        trials,
        overrides: Vec::new(),
        pins: None,
        pins_in_recipe: false,
        max_mem_gb: 8.0,
        selfcheck: SelfCheckMode::Never,
        check_threads: false,
    }
}

fn recipe(variant: &str, m: u64) -> ResolvedRecipe {
    let v = Catalog::load(None).unwrap().find(variant).unwrap();
    Scale {
        m: Some(m),
        ..Scale::default()
    }
    .apply(&v.resolved)
    .unwrap()
}

fn setup_rows(r: &ResolvedRecipe, flaky: bool, trials: u32) -> Vec<RowBuilder> {
    dispatch(
        r,
        FlakyVisitor {
            spec: spec(trials),
            flaky,
        },
    )
    .expect("typed arm")
    .expect("constructs")
    .expect("runs")
    .rows
}

#[test]
fn a_non_deterministic_setup_fails_setup_det_on_hint_digest_and_writes_no_row() {
    let r = recipe("dev-s", 1_200);
    // Control: db_digest is one encode, the same on every row; the hint digests of the timed trials agree.
    let good = setup_rows(&r, false, 3);
    let digests: Vec<_> = good.iter().map(|x| x.get("db_digest").unwrap()).collect();
    assert!(digests[0].starts_with("sha256:") && digests.iter().all(|d| *d == digests[0]));
    run::check_setup_det(&r.variant.to_string(), &good).unwrap();

    let bad = setup_rows(&r, true, 3);
    assert_eq!(bad[0].get("db_digest"), bad[1].get("db_digest"));
    assert_ne!(bad[0].get("hint_digest"), bad[1].get("hint_digest"));
    let err = run::check_setup_det(&r.variant.to_string(), &bad).unwrap_err();
    assert!(err.to_string().contains("hint_digest of trial 2"), "{err}");

    let dir = tempfile::tempdir().unwrap();
    assert!(run::write_setup_rows(dir.path(), "dev-s@32", &bad).is_err());
    assert!(
        !dir.path().join("setup.csv").exists(),
        "a failed SETUP-DET writes no row (it used to write all three)"
    );
    assert!(
        !run::write_setup_rows(dir.path(), "dev-s@32", &good).unwrap(),
        "a dev row is not a contract row"
    );
    let (_, rows) = read_csv(&dir.path().join("setup.csv"));
    assert_eq!(rows.len(), 3);
}

/// Rows of two different stores are not three trials of one setup.
#[test]
fn rows_of_two_different_stores_fail_setup_det() {
    let r = recipe("dev-s", 1_200);
    let a = setup_rows(&r, false, 1);
    let b = setup_rows(&recipe("dev-s", 1_300), false, 1);
    let rows = vec![a.into_iter().next().unwrap(), b.into_iter().next().unwrap()];
    let err = run::check_setup_det("v", &rows).unwrap_err();
    assert!(err.to_string().contains("db_digest of trial 2"), "{err}");
}

#[test]
fn zero_trials_are_refused_by_the_visitor_too() {
    let r = recipe("dev-s", 1_200);
    let out = dispatch(
        &r,
        FlakyVisitor {
            spec: spec(0),
            flaky: false,
        },
    )
    .unwrap()
    .unwrap();
    assert!(matches!(out, Err(BenchError::InvalidArgs { .. })));
}

/// F-BENA-18, D119: a setup run whose built instance misses the recipe's delta target fails like `answer` does
/// and writes no row.
#[test]
fn a_setup_that_misses_the_delta_target_fails_before_any_row() {
    let mut r = recipe("dev-s", 1_200);
    // dev-s builds a failure bound of about 2^-61: a target of 2^-100 is missed, 2^-40 is met.
    r.checks.delta_target = DeltaTarget::Log2(-100);
    let out = dispatch(
        &r,
        FlakyVisitor {
            spec: spec(2),
            flaky: false,
        },
    )
    .unwrap()
    .unwrap();
    match out {
        Err(BenchError::InvalidArgs { what }) => assert!(what.contains("delta_target"), "{what}"),
        other => panic!("{:?}", other.map(|x| x.rows.len())),
    }
    r.checks.delta_target = DeltaTarget::Log2(-40);
    assert_eq!(setup_rows(&r, false, 2).len(), 2);
}

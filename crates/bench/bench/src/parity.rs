//! `kernel_parity` (manual gate, 09 section 3): the typed Sigma_lane `answer` against the PIR's own `answer` on the
//! same matrix and query. The construction must add no work, so the two means agree within 3 percent. Both runs
//! use the Criterion contract.
//!
//! The comparison against the raw `matvec_accumulate` loop of `keyword-pir-lwe` and against LanePIR@13b6a5a
//! needs that crate's private kernel or LanePIR's own bench, so it runs only on the author's machine
//! (`REPRODUCIBILITY.md`); this module is the part that compiles and runs everywhere.

use std::hint::black_box;

use keyword_pir_core::BuildCtx;
use keyword_pir_core::KvSource;
use keyword_pir_core::rand_core::SeedableRng;
use keyword_pir_recipe::ResolvedRecipe;
use keyword_pir_zoo::{ArmInfo, BenchKeyword, KeywordVisitor};
use rand_chacha::ChaCha20Rng;

use crate::error::BenchError;
use crate::guard;
use crate::measure::{self, ContractKnobs};
use crate::workload::{SyntheticKv, key_bytes};

/// The parity gate: the typed answer within this fraction of the PIR's own answer.
pub const GATE: f64 = 0.03;

/// The visitor of `kernel_parity`; its output is the console report.
pub struct ParityVisitor {
    /// Criterion tunables.
    pub knobs: ContractKnobs,
    /// Memory ceiling in GiB.
    pub max_mem_gb: f64,
    /// Threads of the untimed preamble.
    pub setup_threads: usize,
}

impl KeywordVisitor for ParityVisitor {
    type Out = Result<String, BenchError>;

    fn visit<K: BenchKeyword>(self, k: K, _arm: &ArmInfo, r: &ResolvedRecipe) -> Self::Out {
        let vb = r.store.value_bytes.ok_or_else(|| BenchError::InvalidArgs {
            what: "a sweep has no store".into(),
        })?;
        let m = usize::try_from(r.store.m).map_err(|_| BenchError::InvalidArgs {
            what: "m does not fit usize".into(),
        })?;
        let kv = SyntheticKv::new(&r.seed, m, vb as usize);
        let plan = k.plan(&keyword_pir_core::StoreShape {
            m: r.store.m,
            value_bytes: vb,
        })?;
        guard::preflight_memory(
            crate::analytic::memory_estimate(&plan.cost).peak_bytes,
            self.max_mem_gb,
        )?;
        let mut ctx = BuildCtx::new(r.seed.clone()).with_threads(self.setup_threads);
        let mut rng = ChaCha20Rng::from_seed(*r.seed.derive("bench/rng").as_bytes());
        let s = k.setup(&kv as &dyn KvSource, &mut ctx, &mut rng)?;
        let (pp, mut cpriv, db) = (s.public, s.client, s.server);
        let (q, _state) = k.query(&pp, &mut cpriv, &key_bytes(0), &mut rng)?;
        let Some(mut raw) = k.pir_answer(&pp, &db, &q) else {
            return Err(BenchError::InvalidArgs {
                what: format!(
                    "{} is not a linear construction: nothing to compare",
                    r.variant
                ),
            });
        };
        guard::assert_single_threaded()?;
        let mut err: Option<keyword_pir_core::Error> = None;
        let typed =
            measure::criterion_contract("kernel_parity/typed", &self.knobs, &[], || {
                match k.answer(&pp, &db, black_box(&q)) {
                    Ok(a) => {
                        black_box(a);
                    }
                    Err(e) => {
                        err.get_or_insert(e);
                    }
                }
            })?;
        let mut err2: Option<keyword_pir_core::Error> = None;
        let plain =
            measure::criterion_contract("kernel_parity/pir", &self.knobs, &[], || match raw() {
                Ok(n) => {
                    black_box(n);
                }
                Err(e) => {
                    err2.get_or_insert(e);
                }
            })?;
        if let Some(e) = err.or(err2) {
            return Err(e.into());
        }
        let (t, p) = (typed.stats.all.mean_ns, plain.stats.all.mean_ns);
        let ratio = t / p;
        let verdict = if (ratio - 1.0).abs() <= GATE {
            "PASS"
        } else {
            "FAIL"
        };
        Ok(format!(
            "kernel_parity {}: typed {:.1} us, PIR alone {:.1} us, ratio {ratio:.4} (gate {GATE}): {verdict}",
            r.variant,
            t / 1e3,
            p / 1e3
        ))
    }
}

//! `kernel_parity` (manual gate, `docs/bench.md`): the typed Sigma_lane `answer` against the PIR's own `answer` on the
//! same matrix and query. The construction must add no work, so the two means agree within 3 percent. Each
//! measurement uses the Criterion contract and runs twice, in the order typed, PIR, PIR, typed; a FAIL verdict is
//! an error (non-zero exit). It is a tool of the author's machine, not a paper measurement.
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
#[derive(Debug)]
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
        // Derived from the public recipe seed, for reproducibility: a measurement harness, not a client RNG (a
        // client's query randomness must be fresh and secret, F-SEC-03).
        let mut rng = ChaCha20Rng::from_seed(*r.seed.derive(crate::instance::RNG_LABEL).as_bytes());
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
        // A B B A: each measurement runs once in each order, so a drift of the clock or of the temperature
        // over the ~30 s lands on both sides (typed first, then the PIR alone, always, biased the ratio by a
        // sign-stable amount comparable to the gate).
        let mut err: Option<keyword_pir_core::Error> = None;
        let mut err2: Option<keyword_pir_core::Error> = None;
        let mut typed_run = |label: &str| {
            measure::criterion_contract_watched(label, &self.knobs, &[], true, || {
                match k.answer(&pp, &db, black_box(&q)) {
                    Ok(a) => {
                        black_box(a);
                    }
                    Err(e) => {
                        err.get_or_insert(e);
                    }
                }
            })
            .and_then(|m| mean_ns(&m))
        };
        let t1 = typed_run("kernel_parity/typed-1")?;
        let mut pir_run = |label: &str| {
            measure::criterion_contract_watched(label, &self.knobs, &[], true, || match raw() {
                Ok(n) => {
                    black_box(n);
                }
                Err(e) => {
                    err2.get_or_insert(e);
                }
            })
            .and_then(|m| mean_ns(&m))
        };
        let p1 = pir_run("kernel_parity/pir-1")?;
        let p2 = pir_run("kernel_parity/pir-2")?;
        let t2 = typed_run("kernel_parity/typed-2")?;
        if let Some(e) = err.or(err2) {
            return Err(e.into());
        }
        judge(&r.variant.to_string(), [t1, t2], [p1, p2])
    }
}

/// The mean of a measurement, unless a thread ran inside the timed body: then the timing is not that of the
/// single-threaded kernel and the gate has nothing to say.
fn mean_ns(m: &measure::Measured) -> Result<f64, BenchError> {
    if m.non_contract().contains(&"threads") {
        return Err(BenchError::Invariant {
            what: "kernel_parity: a thread ran inside the timed body".into(),
        });
    }
    Ok(m.stats().all.mean_ns)
}

/// The verdict of the gate on the mean nanoseconds of the typed `answer` (`typed`) and of the PIR's own
/// `answer` (`pir`), each measured twice in the order typed, PIR, PIR, typed: the ratio of the two pooled means
/// must be within [`GATE`] of 1.
///
/// # Errors
/// [`BenchError::GateFailed`] carrying the report line when the ratio is outside the gate, or is not a number,
/// so that `kernel_parity` exits non-zero on FAIL (F-BENA-16).
pub fn judge(variant: &str, typed: [f64; 2], pir: [f64; 2]) -> Result<String, BenchError> {
    let (t, p) = ((typed[0] + typed[1]) / 2.0, (pir[0] + pir[1]) / 2.0);
    let ratio = t / p;
    let pass = ratio.is_finite() && (ratio - 1.0).abs() <= GATE;
    let line = format!(
        "kernel_parity {variant}: typed {:.1} us ({:.1}, {:.1}), PIR alone {:.1} us ({:.1}, {:.1}), \
         ratio {ratio:.4} (gate {GATE}): {}",
        t / 1e3,
        typed[0] / 1e3,
        typed[1] / 1e3,
        p / 1e3,
        pir[0] / 1e3,
        pir[1] / 1e3,
        if pass { "PASS" } else { "FAIL" }
    );
    if pass {
        Ok(line)
    } else {
        Err(BenchError::GateFailed { what: line })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_ratio_inside_the_gate_passes_and_outside_it_is_an_error() {
        let ok = judge("v", [1000.0, 1010.0], [1000.0, 1000.0]).unwrap();
        assert!(ok.ends_with("PASS"), "{ok}");
        // 5 percent slower: FAIL is an error, so the bench exits non-zero
        let err = judge("v", [1050.0, 1050.0], [1000.0, 1000.0]).unwrap_err();
        assert!(matches!(&err, BenchError::GateFailed { what } if what.ends_with("FAIL")));
        assert_eq!(err.exit_code(), 1);
        assert!(
            judge("v", [900.0, 900.0], [1000.0, 1000.0]).is_err(),
            "faster is outside the gate too"
        );
        assert!(judge("v", [f64::NAN, 1.0], [1.0, 1.0]).is_err());
        assert!(judge("v", [1.0, 1.0], [0.0, 0.0]).is_err());
    }

    #[test]
    fn the_two_orders_cancel_a_linear_drift() {
        // a clock that slows 4 percent per measurement: 100, 104, 108, 112 in the order A B B A
        let (a1, b1, b2, a2): (f64, f64, f64, f64) = (100.0, 104.0, 108.0, 112.0);
        let ratio = ((a1 + a2) / 2.0) / ((b1 + b2) / 2.0);
        assert!((ratio - 1.0).abs() < 1e-12);
        assert!(judge("v", [a1, a2], [b1, b2]).is_ok());
    }
}

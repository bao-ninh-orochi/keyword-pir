//! The bench pipeline at tiny scale on the real LWE PIR: `answer` (Criterion with millisecond knobs, so the rows
//! are non-contract by construction), `setup`, `params`, the dev pin cache and the sidecar.
mod support;

use keyword_pir_bench::cli::{Select, SetupArgs};
use keyword_pir_bench::csv::Kind;
use keyword_pir_bench::error::BenchError;
use keyword_pir_bench::measure::ContractKnobs;
use keyword_pir_bench::run;
use keyword_pir_core::MISALIGNED_TEXT;
use keyword_pir_recipe::result::{self, Bench};
use support::*;

fn tiny_knobs() -> ContractKnobs {
    ContractKnobs {
        sample_size: 10,
        warmup_secs: 0.02,
        measurement_secs: 0.05,
    }
}

fn answer_tiny(dir: &std::path::Path, recipe: &str, m: u64) -> Result<(), BenchError> {
    run::answer_with(
        &common(dir, m),
        recipe,
        tiny_knobs(),
        None,
        (16, 16),
        Vec::new(),
        false,
        false,
    )
}

#[test]
fn answer_writes_one_well_formed_row_the_pin_cache_and_the_sidecar() {
    let dir = tempfile::tempdir().unwrap();
    answer_tiny(dir.path(), "dev-s", 1_500).unwrap();
    let (h, rows) = read_csv(&dir.path().join("answer.csv"));
    assert_eq!(h.join(","), result::header(Bench::Answer));
    assert_eq!(rows.len(), 1);
    let r = &rows[0];
    assert_eq!(col(&h, r, "recipe"), "dev-s");
    assert_eq!(col(&h, r, "variant"), "dev-s@32");
    assert_eq!(col(&h, r, "table"), "dev");
    assert_eq!(col(&h, r, "dev"), "1");
    assert_eq!(col(&h, r, "path"), "typed");
    assert_eq!(col(&h, r, "insecure"), "0");
    assert_eq!(col(&h, r, "contract"), "0");
    assert_eq!(
        col(&h, r, "non_contract"),
        "samples;warmup-secs;measurement-secs"
    );
    assert_eq!(col(&h, r, "pool"), "64");
    assert_eq!(col(&h, r, "selfcheck_present"), "16");
    assert_eq!(col(&h, r, "selfcheck_absent"), "16");
    assert_eq!(col(&h, r, "sample_size"), "10");
    assert!(col(&h, r, "samples_total").parse::<u32>().unwrap() > 10);
    assert!(col(&h, r, "answer_mean_ns").parse::<f64>().unwrap() > 0.0);
    assert_eq!(
        col(&h, r, "agg_mean_ns"),
        "",
        "only Sigma_hom has agg columns"
    );
    assert_eq!(col(&h, r, "basis"), "fit");
    // The size columns are the analytic ones, asserted against the wire before timing.
    let q: u64 = col(&h, r, "query_bytes").parse().unwrap();
    let rho: u64 = col(&h, r, "rho").parse().unwrap();
    assert_eq!(q, 4 * rho, "query payload is 4 rho bytes (D51)");
    let omega: u64 = col(&h, r, "omega").parse().unwrap();
    assert_eq!(
        col(&h, r, "answer_bytes").parse::<u64>().unwrap(),
        4 * omega
    );
    // First run wrote the dev pins; the second verifies them.
    let cache = std::fs::read_to_string(dir.path().join("pins.dev.toml")).unwrap();
    assert!(cache.contains("dev-s@32#m=1500#vb=32"), "{cache}");
    answer_tiny(dir.path(), "dev-s", 1_500).unwrap();
    let (h, rows) = read_csv(&dir.path().join("answer.csv"));
    assert_eq!(rows.len(), 2);
    assert_eq!(col(&h, &rows[1], "basis"), "pinned");
    // The sidecar names the variant, its hash and the pin state.
    let doc: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(dir.path().join("run.json")).unwrap())
            .unwrap();
    assert_eq!(doc["schema"], "keyword-pir/run/v1");
    assert_eq!(doc["recipes"]["dev-s@32"]["pins"], "ok");
    assert!(
        doc["recipes"]["dev-s@32"]["hash"]
            .as_str()
            .unwrap()
            .starts_with("sha256:")
    );
}

#[test]
fn sigma_hom_records_the_aggregation_alone() {
    let dir = tempfile::tempdir().unwrap();
    answer_tiny(dir.path(), "ibff-hom-f", 1_000).unwrap();
    let (h, rows) = read_csv(&dir.path().join("answer.csv"));
    let r = &rows[0];
    assert_eq!(col(&h, r, "construction"), "homomorphic");
    assert_eq!(col(&h, r, "num_queries"), "3");
    assert_eq!(col(&h, r, "num_answers"), "1");
    assert!(col(&h, r, "agg_mean_ns").parse::<f64>().unwrap() > 0.0);
    assert_eq!(col(&h, r, "agg_samples"), "100");
    assert_eq!(
        col(&h, r, "answer_runs"),
        "3",
        "d partial answers, then one aggregation"
    );
}

#[test]
fn ibff_hom_s_fails_as_expected_with_the_alignment_text() {
    let dir = tempfile::tempdir().unwrap();
    let err = answer_tiny(dir.path(), "ibff-hom-s", 1_000).unwrap_err();
    match err {
        BenchError::ExpectedFailure { code, message } => {
            assert_eq!(code, "E-ALIGN");
            assert!(message.contains(MISALIGNED_TEXT));
        }
        other => panic!("{other}"),
    }
    assert!(
        !dir.path().join("answer.csv").exists(),
        "no row for a failed run"
    );
}

#[test]
fn a_paper_scale_recipe_without_pins_is_refused_before_any_work() {
    let dir = tempfile::tempdir().unwrap();
    let mut c = common(dir.path(), 1_000_000);
    c.dev = false;
    // chalamet-f is not in the AWS run set (D115), so its paper-scale pins stay empty.
    let err = run::answer_with(
        &c,
        "chalamet-f@256",
        tiny_knobs(),
        None,
        (16, 16),
        Vec::new(),
        true,
        false,
    )
    .unwrap_err();
    assert!(matches!(err, BenchError::Unpinned { .. }), "{err}");
}

#[test]
fn a_planted_pin_drift_stops_the_run_with_exit_code_3() {
    let dir = tempfile::tempdir().unwrap();
    answer_tiny(dir.path(), "kpir-kvs-s", 800).unwrap();
    let path = dir.path().join("pins.dev.toml");
    let cache = std::fs::read_to_string(&path).unwrap();
    let planted = cache.replace("n_cells = ", "n_cells = 9");
    assert_ne!(cache, planted);
    std::fs::write(&path, planted).unwrap();
    let err = answer_tiny(dir.path(), "kpir-kvs-s", 800).unwrap_err();
    assert!(matches!(err, BenchError::PinDrift { .. }), "{err}");
    assert_eq!(err.exit_code(), 3);
    let (_, rows) = read_csv(&dir.path().join("answer.csv"));
    assert_eq!(rows.len(), 1, "the drifted run wrote no row");
}

#[test]
fn setup_writes_one_row_per_trial_with_equal_digests() {
    let dir = tempfile::tempdir().unwrap();
    let args = SetupArgs {
        common: common(dir.path(), 1_200),
        recipe: "dev-f".into(),
        trials: 3,
        selfcheck: "last".into(),
    };
    run::setup(&args).unwrap();
    let (h, rows) = read_csv(&dir.path().join("setup.csv"));
    assert_eq!(h.join(","), result::header(Bench::Setup));
    assert_eq!(rows.len(), 3);
    for (i, r) in rows.iter().enumerate() {
        assert_eq!(col(&h, r, "trial"), (i + 1).to_string());
        assert_eq!(col(&h, r, "trials"), "3");
        assert_eq!(col(&h, r, "setup_mode"), "reference");
        let total: f64 = col(&h, r, "total_s").parse().unwrap();
        let encode: f64 = col(&h, r, "encode_s").parse().unwrap();
        assert!(
            total > 0.0 && encode <= total,
            "encode_s is part of total_s"
        );
        assert!(col(&h, r, "hint_s").parse::<f64>().unwrap() > 0.0);
    }
    assert_eq!(
        col(&h, &rows[0], "db_digest"),
        col(&h, &rows[2], "db_digest")
    );
    assert_eq!(
        col(&h, &rows[0], "hint_digest"),
        col(&h, &rows[1], "hint_digest")
    );
    assert!(col(&h, &rows[0], "db_digest").starts_with("sha256:"));
}

#[test]
fn params_plans_without_running_setup() {
    let dir = tempfile::tempdir().unwrap();
    let select = Select {
        recipes: vec![
            "dev-s".into(),
            "kpir-index-s@1024".into(),
            "ibff-hom-s".into(),
        ],
        ..Select::default()
    };
    run::params(&common(dir.path(), 4_000), &select).unwrap();
    let (h, rows) = read_csv(&dir.path().join("params.csv"));
    assert_eq!(h.join(","), result::header(Bench::Params));
    assert_eq!(
        rows.len(),
        2,
        "ibff-hom-s is an expected failure and has no row"
    );
    assert_eq!(col(&h, &rows[0], "setup_mode"), "none");
    assert_eq!(col(&h, &rows[0], "basis"), "analytic");
    assert_eq!(col(&h, &rows[0], "sigma"), "6.4");
    assert_eq!(
        col(&h, &rows[1], "kappa"),
        "9",
        "kpir-index-s keeps kappa = 9 at 1 kB (D111)"
    );
    assert_eq!(col(&h, &rows[0], "pin_status"), "unpinned");
    let _ = Kind::Appb;
}

#[cfg(feature = "mock")]
#[test]
fn mock_rows_are_flagged_insecure_and_never_contract() {
    let dir = tempfile::tempdir().unwrap();
    answer_tiny(dir.path(), "tiny-generic", 2_000).unwrap();
    let (h, rows) = read_csv(&dir.path().join("answer.csv"));
    let r = &rows[0];
    assert_eq!(col(&h, r, "insecure"), "1");
    assert_eq!(col(&h, r, "pir"), "mock");
    assert_eq!(col(&h, r, "contract"), "0");
    assert!(
        col(&h, r, "non_contract")
            .split(';')
            .any(|x| x == "insecure")
    );
}

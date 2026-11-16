//! The bench pipeline at tiny scale on the real LWE PIR: `answer` (Criterion with millisecond knobs, so the rows
//! are non-contract by construction), `setup`, `params`, the dev pin cache and the sidecar.
mod support;

use keyword_pir_bench::cli::{Select, SetupArgs};
use keyword_pir_bench::csv::Kind;
use keyword_pir_bench::error::BenchError;
use keyword_pir_bench::instance::SelfCheckKeys;
use keyword_pir_bench::measure::ContractKnobs;
use keyword_pir_bench::run::{self, AnswerOptions};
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
        AnswerOptions {
            knobs: tiny_knobs(),
            seed: None,
            selfcheck: SelfCheckKeys::PAPER,
            overrides: Vec::new(),
            dry_run: false,
            require_single_thread: false,
        },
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
        "samples;warmup-secs;measurement-secs;dev",
        "a dev-scale recipe is never a contract row (F-BENA-10)"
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
    // The run record carries what the CSV has no column for. The two runs above have one run id (a manual id is
    // the second and the pid) and so one record, or two when a second boundary fell between them.
    let runs = doc["runs"].as_array().unwrap();
    assert!((1..=2).contains(&runs.len()), "{runs:?}");
    let run = &runs[0];
    assert_eq!(run["bench"], "answer");
    assert_eq!(
        (run["variant"].as_str(), run["m"].as_u64()),
        (Some("dev-s@32"), Some(1_500))
    );
    assert_eq!(
        (run["dev"].as_bool(), run["contract"].as_bool()),
        (Some(true), Some(false))
    );
    assert!(
        run["non_contract"]
            .as_array()
            .unwrap()
            .iter()
            .any(|x| x == "dev"),
        "{run}"
    );
    // F-LWEB-08: the Answer kernel's arm, from the answer width of the built cost report.
    let omega = run["kernel_omega"].as_u64().unwrap();
    assert_eq!(
        run["kernel_rows_per_pass"].as_u64().unwrap(),
        keyword_pir_lwe::answer_rows_per_pass(omega as usize) as u64
    );
    // F-BENA-12: the tests run with the CPU watch off, and the record says nothing was compared.
    assert_eq!(run["threads_check"], "unchecked");
    assert!(run["cpu_affinity"].is_string() && run["governor"].is_string());
    // F-BENA-27: the build of the binary.
    assert!(run["build"]["rustc_vv"].as_str().unwrap().contains("rustc"));
    assert!(run["build"]["target_features"].is_string());
}

/// F-BENA-25: a dev run and a run of another size of one variant, in one results directory, both keep a record.
#[test]
fn two_runs_of_one_variant_in_one_directory_keep_two_records() {
    let dir = tempfile::tempdir().unwrap();
    answer_tiny(dir.path(), "dev-s", 1_500).unwrap();
    answer_tiny(dir.path(), "dev-s", 1_600).unwrap();
    let doc: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(dir.path().join("run.json")).unwrap())
            .unwrap();
    let ms: Vec<u64> = doc["runs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["m"].as_u64().unwrap())
        .collect();
    assert_eq!(ms, [1_500, 1_600]);
}

/// F-BENA-02: a seeded run neither fails on nor poisons the pins of the default seed, in either order.
#[test]
fn a_seed_override_has_its_own_pins_and_never_poisons_the_default_ones() {
    let dir = tempfile::tempdir().unwrap();
    let seeded = |dir: &std::path::Path| {
        run::answer_with(
            &common(dir, 1_500),
            "dev-s",
            AnswerOptions {
                knobs: tiny_knobs(),
                seed: Some(7),
                selfcheck: SelfCheckKeys::PAPER,
                overrides: vec!["seed"],
                dry_run: false,
                require_single_thread: false,
            },
        )
    };
    seeded(dir.path()).unwrap();
    // Before the fix the default-seed run failed with PinDrift (expansion 1.012 against 1.008).
    answer_tiny(dir.path(), "dev-s", 1_500).unwrap();
    seeded(dir.path()).unwrap();
    answer_tiny(dir.path(), "dev-s", 1_500).unwrap();
    let cache = std::fs::read_to_string(dir.path().join("pins.dev.toml")).unwrap();
    let entries = cache
        .lines()
        .filter(|l| l.starts_with("[\"dev-s@32#"))
        .count();
    assert_eq!(entries, 2, "one entry per seed:\n{cache}");
    assert!(cache.contains("#seed=u64:7"), "{cache}");
    let (h, rows) = read_csv(&dir.path().join("answer.csv"));
    assert_eq!(rows.len(), 4);
    assert!(
        col(&h, &rows[0], "non_contract")
            .split(';')
            .any(|x| x == "seed")
    );
    assert_eq!(col(&h, &rows[0], "seed"), "u64:7");
    assert!(!col(&h, &rows[1], "non_contract").contains("seed"));
    assert_eq!(col(&h, &rows[3], "basis"), "pinned");
}

/// The archived paper run (`results/aws-20261011`) must stay classified as it is: every row is a contract row of
/// the recipe as written, so a run with the same flags has no `dev`, `fast`, `seed` or `unpinned` reason.
#[test]
fn the_archived_paper_rows_are_still_classified_as_contract_rows() {
    use keyword_pir_bench::catalog::{Catalog, Scale};
    use keyword_pir_bench::instance::{ScaleFacts, run_reasons};
    use keyword_pir_bench::pins::PinStore;
    let root =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../results/aws-20261011");
    let files = [
        "kwpir-a/aws-answer/answer.csv",
        "kwpir-a/aws-setup-256/setup.csv",
        "kwpir-b/aws-setup-1024/setup.csv",
    ];
    let catalog = Catalog::load(None).unwrap();
    let mut seen = 0;
    for f in files {
        let (h, rows) = read_csv(&root.join(f));
        for r in &rows {
            let v = catalog.find(col(&h, r, "variant")).unwrap();
            let resolved = Scale::default().apply(&v.resolved).unwrap();
            let facts = ScaleFacts {
                dev: false,
                pins_in_recipe: PinStore::in_recipe(&v, &resolved),
                pinned: true,
                build_ok: true,
                security_claim: true,
            };
            assert!(facts.pins_in_recipe, "{f}: {}", v.id);
            assert!(
                run_reasons(&[], false, &facts, &resolved).is_empty(),
                "{f}: {}",
                v.id
            );
            assert_eq!(
                (
                    col(&h, r, "dev"),
                    col(&h, r, "contract"),
                    col(&h, r, "non_contract")
                ),
                ("0", "1", ""),
                "{f}: {}",
                v.id
            );
            assert_eq!(col(&h, r, "m"), resolved.store.m.to_string());
            assert_eq!(col(&h, r, "seed"), resolved.seed_source);
            assert_eq!(col(&h, r, "profile"), resolved.profile.as_str());
            seen += 1;
        }
    }
    assert_eq!(seen, 26 + 39 + 39);
}

/// F-BENA-05: a knob Criterion would panic on is a typed error before any setup; nothing is written.
#[test]
fn bad_criterion_knobs_are_refused_before_any_setup() {
    let dir = tempfile::tempdir().unwrap();
    for (flag, knobs) in [
        (
            "--samples",
            ContractKnobs {
                sample_size: 5,
                ..tiny_knobs()
            },
        ),
        (
            "--warmup-secs",
            ContractKnobs {
                warmup_secs: 0.0,
                ..tiny_knobs()
            },
        ),
        (
            "--measurement-secs",
            ContractKnobs {
                measurement_secs: -1.0,
                ..tiny_knobs()
            },
        ),
        (
            "--warmup-secs",
            ContractKnobs {
                warmup_secs: f64::NAN,
                ..tiny_knobs()
            },
        ),
    ] {
        let err = run::answer_with(
            &common(dir.path(), 1_500),
            "dev-s",
            AnswerOptions {
                knobs,
                seed: None,
                selfcheck: SelfCheckKeys::PAPER,
                overrides: Vec::new(),
                dry_run: false,
                require_single_thread: false,
            },
        )
        .unwrap_err();
        assert!(
            matches!(&err, BenchError::InvalidArgs { what } if what.contains(flag)),
            "{err}"
        );
    }
    assert_eq!(
        std::fs::read_dir(dir.path()).unwrap().count(),
        0,
        "nothing was set up or written"
    );
}

/// F-BENA-21: `--selfcheck-keys 0` decodes and sizes nothing; it is a usage error before any setup.
#[test]
fn a_self_check_without_a_present_key_is_refused_before_any_setup() {
    let dir = tempfile::tempdir().unwrap();
    let err = run::answer_with(
        &common(dir.path(), 1_500),
        "dev-s",
        AnswerOptions {
            knobs: tiny_knobs(),
            seed: None,
            selfcheck: SelfCheckKeys {
                present: 0,
                absent: 0,
            },
            overrides: vec!["selfcheck-keys"],
            dry_run: false,
            require_single_thread: false,
        },
    )
    .unwrap_err();
    assert!(
        matches!(&err, BenchError::InvalidArgs { what } if what.contains("--selfcheck-keys")),
        "{err}"
    );
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
}

/// F-BENA-09: a header of another schema, and a provenance value the CSV cannot hold, fail before the setup and
/// write no pin.
#[test]
fn a_run_whose_row_would_be_refused_fails_before_it_measures() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("answer.csv"), "old,header\n1,2\n").unwrap();
    let err = answer_tiny(dir.path(), "dev-s", 1_500).unwrap_err();
    assert!(matches!(err, BenchError::CsvHeaderMismatch { .. }), "{err}");
    assert!(
        !dir.path().join("pins.dev.toml").exists(),
        "no pin before a failed append"
    );
    assert!(!dir.path().join("run.json").exists());

    let bin = |args: &[&str], env: &[(&str, &str)]| {
        std::process::Command::new(env!("CARGO_BIN_EXE_keyword-pir-bench"))
            .args(args)
            .envs(env.iter().copied())
            .output()
            .unwrap()
    };
    let d = dir.path().join("setup");
    let base = [
        "setup",
        "--recipe",
        "dev-s",
        "--dev",
        "--m",
        "1200",
        "--allow-debug",
        "--results-dir",
        d.to_str().unwrap(),
    ];
    let o = bin(&base, &[("KWPIR_RUSTFLAGS", "-Ctarget-feature=+avx2,+fma")]);
    assert_eq!(o.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&o.stderr);
    assert!(stderr.contains("KWPIR_RUSTFLAGS"), "{stderr}");
    assert!(
        !d.exists(),
        "nothing was created: the run failed before it set up"
    );
    // --trials 0 is a usage error.
    let mut zero = base.to_vec();
    zero.extend(["--trials", "0"]);
    assert_eq!(bin(&zero, &[]).status.code(), Some(2));
    assert_eq!(
        run::setup(&SetupArgs {
            common: common(&d, 1_200),
            recipe: "dev-s".into(),
            trials: 0,
            selfcheck: "last".into(),
        })
        .unwrap_err()
        .exit_code(),
        1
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

/// A copy of the embedded recipes in `dir` whose `lanepir-s` has no pins at all (an empty `[expect]`), so that
/// "an unpinned paper-scale recipe" does not depend on which recipes happen to be pinned today (F-BENA-08).
fn recipes_with_lanepir_s_unpinned(dir: &std::path::Path) -> std::path::PathBuf {
    use keyword_pir_recipe::PinTable;
    use keyword_pir_recipe::pins::write_pins;
    let recipes = dir.join("recipes");
    std::fs::create_dir_all(&recipes).unwrap();
    let mut text = keyword_pir_zoo::embedded_text("lanepir-s")
        .unwrap()
        .to_string();
    for key in ["256", "1024"] {
        text = write_pins(&text, key, &PinTable::new()).unwrap();
    }
    std::fs::write(recipes.join("lanepir-s.toml"), text).unwrap();
    recipes
}

#[test]
fn a_paper_scale_recipe_without_pins_is_refused_before_any_work() {
    let dir = tempfile::tempdir().unwrap();
    let mut c = common(dir.path(), 1_000_000);
    c.dev = false;
    c.m = None;
    c.recipes_dir = recipes_with_lanepir_s_unpinned(dir.path());
    // Refused before any work: at 10^6 keys this would otherwise set up a paper-scale instance.
    let err = run::answer_with(
        &c,
        "lanepir-s@256",
        AnswerOptions {
            knobs: tiny_knobs(),
            seed: None,
            selfcheck: SelfCheckKeys::PAPER,
            overrides: Vec::new(),
            dry_run: true,
            require_single_thread: false,
        },
    )
    .unwrap_err();
    assert!(matches!(err, BenchError::Unpinned { .. }), "{err}");
    let err = run::setup(&SetupArgs {
        common: c,
        recipe: "lanepir-s@256".into(),
        trials: 1,
        selfcheck: "none".into(),
    })
    .unwrap_err();
    assert!(matches!(err, BenchError::Unpinned { .. }), "{err}");
    assert!(!dir.path().join("results").exists());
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
    run::setup_with(&args, false).unwrap();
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
    // db_digest is one untimed encode, the same on every row; hint_digest is per trial (tests/setup_det.rs
    // injects a trial whose hint digest differs and shows that no row is written).
    assert_eq!(
        col(&h, &rows[0], "db_digest"),
        col(&h, &rows[2], "db_digest")
    );
    assert_eq!(
        col(&h, &rows[0], "hint_digest"),
        col(&h, &rows[1], "hint_digest")
    );
    assert!(col(&h, &rows[0], "db_digest").starts_with("sha256:"));
    // F-BENA-19: the seconds of the phases outside the five columns (none for this adapter) are in the sidecar,
    // one per trial, so `total_s` can be accounted for.
    let doc: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(dir.path().join("run.json")).unwrap())
            .unwrap();
    let run = &doc["runs"][0];
    assert_eq!(run["bench"], "setup");
    let other = run["other_s"].as_array().unwrap();
    assert_eq!(other.len(), 3);
    assert!(other.iter().all(|x| x.as_f64().unwrap() >= 0.0));
    assert!(run.get("kernel_rows_per_pass").is_none());
    assert_eq!(run["threads_check"], "unchecked");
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

/// A genuine contract run: default knobs, so 8 s of Criterion. Ignored by default (`cargo test -- --ignored`).
/// `PaperSink` takes a row that a real `Measured` vouches for, and refuses it once a knob differs.
#[test]
#[ignore = "runs the 8 s Criterion contract"]
fn a_genuine_contract_measurement_goes_through_the_paper_sink() {
    use keyword_pir_bench::csv::{PaperSink, RowBuilder};
    use keyword_pir_bench::measure::criterion_contract;
    use keyword_pir_recipe::result::ColType;
    let dir = tempfile::tempdir().unwrap();
    let m = criterion_contract("pipeline/contract", &ContractKnobs::default(), &[], || {
        std::hint::black_box(1u64 + std::hint::black_box(1));
    })
    .unwrap();
    assert!(m.contract() && m.non_contract().is_empty());
    let kind = Kind::Bench(Bench::Answer);
    let proof_columns = m.columns();
    let mut row = RowBuilder::new(kind);
    for c in kind.columns() {
        let v = match c.name {
            "contract" => "1".to_string(),
            "non_contract" => String::new(),
            "path" => "typed".to_string(),
            "insecure" => "0".to_string(),
            name => match proof_columns.iter().find(|(n, _)| *n == name) {
                Some((_, text)) => text.clone(),
                None => match c.ty {
                    ColType::Str => "x",
                    ColType::Int => "1",
                    ColType::Float => "1.5",
                    ColType::Flag => "0",
                }
                .to_string(),
            },
        };
        row.set(c.name, v).unwrap();
    }
    PaperSink::open(dir.path())
        .unwrap()
        .append(&row, &m)
        .unwrap();
    assert_eq!(read_csv(&dir.path().join("answer.csv")).1.len(), 1);
}

/// F-BENA-10: the default knobs on a dev-scale recipe measure for real, and the row is still not a contract row.
#[test]
#[ignore = "runs the 8 s Criterion contract"]
fn default_knobs_on_a_dev_recipe_are_not_a_contract_row() {
    let dir = tempfile::tempdir().unwrap();
    run::answer_with(
        &common(dir.path(), 1_500),
        "dev-s",
        AnswerOptions {
            knobs: ContractKnobs::default(),
            seed: None,
            selfcheck: SelfCheckKeys::PAPER,
            overrides: Vec::new(),
            dry_run: false,
            require_single_thread: false,
        },
    )
    .unwrap();
    let (h, rows) = read_csv(&dir.path().join("answer.csv"));
    assert_eq!(col(&h, &rows[0], "contract"), "0");
    assert_eq!(col(&h, &rows[0], "non_contract"), "dev");
    assert_eq!(col(&h, &rows[0], "sample_size"), "100");
}

//! The CSV header definitions, the `schema/*.toml` files and the JSON sidecar agree.
mod common;
use keyword_pir_recipe::result::*;
use std::collections::BTreeSet;
use std::path::PathBuf;

fn schema_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../schema")
}

#[test]
fn schema_files_agree_with_the_column_definitions() {
    for b in Bench::ALL {
        let path = schema_dir().join(b.schema_file());
        let text =
            std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        let t: toml::Table = toml::from_str(&text).unwrap();
        assert_eq!(t["schema"].as_str(), Some(b.schema_id().as_str()));
        assert_eq!(t["bench"].as_str(), Some(b.as_str()));
        let files: Vec<(String, String, String, String)> = t["column"]
            .as_array()
            .expect("[[column]]")
            .iter()
            .map(|c| {
                let s = |k: &str| c[k].as_str().unwrap_or_else(|| panic!("{k}")).to_string();
                (s("name"), s("group"), s("type"), s("doc"))
            })
            .collect();
        let want: Vec<(String, String, String, String)> = columns(b)
            .iter()
            .map(|c| {
                (
                    c.name.into(),
                    c.group.into(),
                    c.ty.as_str().into(),
                    c.doc.into(),
                )
            })
            .collect();
        assert_eq!(files, want, "{}", b.schema_file());
        let names: Vec<&str> = files.iter().map(|c| c.0.as_str()).collect();
        assert_eq!(names.join(","), header(b));
    }
    // no stray schema files
    let n = std::fs::read_dir(schema_dir()).unwrap().count();
    assert_eq!(n, Bench::ALL.len());
}

#[test]
fn headers_have_the_documented_shape() {
    for b in Bench::ALL {
        let cols = columns(b);
        let names: BTreeSet<&str> = cols.iter().map(|c| c.name).collect();
        assert_eq!(names.len(), cols.len(), "duplicate column in {b:?}");
        assert!(
            cols.iter()
                .all(|c| !c.name.contains(',') && !c.doc.is_empty())
        );
        assert!(!header(b).contains('\n'));
    }
    let prov: Vec<&str> = columns(Bench::Answer)
        .iter()
        .take(16)
        .map(|c| c.name)
        .collect();
    assert_eq!(
        prov,
        [
            "bench",
            "recipe",
            "variant",
            "config",
            "schema",
            "table",
            "run_id",
            "git_commit",
            "machine",
            "rustc",
            "rustflags",
            "target_features",
            "setup_mode",
            "profile",
            "path",
            "insecure"
        ]
    );
    assert_eq!(columns(Bench::Answer).len(), 77);
    let a = header(Bench::Answer);
    for c in [
        "contract",
        "non_contract",
        "work_factor",
        "log2_delta_pi",
        "agg_mean_ns",
        "db_digest",
    ] {
        assert!(a.split(',').any(|x| x == c), "{c}");
    }
    assert!(header(Bench::Setup).contains("fit_s,place_s,solve_s,peel_s,hint_s,encode_s,total_s"));
    assert!(header(Bench::Params).contains("pin_status"));
    assert!(header(Bench::Expansion).contains("policy,m,beta,eta,lanes_requested"));
    assert_eq!(Bench::Answer.schema_id(), "keyword-pir/answer/v1");
}

#[test]
fn run_header_has_pred_and_drift_columns() {
    let h: Vec<String> = run_header().split(',').map(String::from).collect();
    assert_eq!(h[0], "schema_version");
    for c in [
        "bench",
        "config",
        "run_id",
        "git_commit",
        "machine",
        "rustc",
        "rustflags",
        "target_features",
        "setup_mode",
        "framework_version",
        "catalogue_hash",
        "recipe",
        "variant",
        "table",
        "path",
        "profile",
        "contract",
        "insecure",
        "non_contract_reason",
    ] {
        assert!(h.iter().any(|x| x == c), "{c}");
    }
    for x in numeric_cost_columns() {
        let i = h
            .iter()
            .position(|c| c == x)
            .unwrap_or_else(|| panic!("{x}"));
        assert_eq!(h[i + 1], format!("pred_{x}"));
        assert_eq!(h[i + 2], format!("drift_{x}"));
    }
    assert!(
        !h.iter()
            .any(|c| c == "pred_delta_form" || c == "pred_basis")
    );
    assert_eq!(h.iter().collect::<BTreeSet<_>>().len(), h.len());
}

#[test]
fn table_values_and_the_comma_mapping() {
    let all: Vec<&str> = Table::ALL.iter().map(|t| t.as_str()).collect();
    assert_eq!(all, ["t2", "t3", "setup", "exp", "dev"]);
    for t in Table::ALL {
        assert_eq!(t.as_str().parse::<Table>().unwrap(), t);
    }
    assert!("t4".parse::<Table>().is_err());
    let expr = "anylane{eta=4,l0=4,rho=target_load(0.99,0.0025,8)}(ribbon{beta=128,f=64})";
    let f = csv_field(expr).unwrap();
    assert!(!f.contains(','));
    assert_eq!(csv_unfield(&f), expr);
    assert_eq!(
        csv_field("kpir-kvs-f@1024,d4").unwrap(),
        "kpir-kvs-f@1024;d4"
    );
    assert!(csv_field("a\nb").is_err());
    assert!(csv_field("a\rb").is_err());
}

#[test]
fn sidecar_json_round_trips() {
    let doc = ResultSidecar {
        schema: RESULT_SCHEMA.into(),
        kind: ResultKind::Answer,
        recipe: RecipeRef {
            id: "lanepir-s".into(),
            variant: "lanepir-s@256".into(),
            hash: format!("sha256:{}", "0".repeat(64)),
            table: "II+III".into(),
        },
        provenance: Provenance {
            rustc: "1.85.0".into(),
            ..Provenance::default()
        },
        execution: Execution {
            path: "typed".into(),
            profile: "reference".into(),
            contract: true,
            non_contract_reason: None,
            threads: 1,
            simd: "none".into(),
            insecure: false,
        },
        resolved: ResolvedInfo {
            construction: "linear".into(),
            pir: [
                ("kappa".to_string(), Scalar::Int(9)),
                ("shape".to_string(), Scalar::Str("auto".into())),
            ]
            .into(),
            adapter: "anylane{..}(ribbon{beta=128,f=64})".into(),
            store: StoreRef {
                m: 1_000_000,
                value_bytes: 256,
            },
            seed: "label:keyword-pir/lanepir-s".into(),
            delta_target: Some(-40),
        },
        shape: ShapeInfo {
            n_cells: Some(1_009_000),
            expansion: Some(1.009),
            kappa: Some(9),
            ..ShapeInfo::default()
        },
        bounds: [("log2_delta_pi".to_string(), Scalar::Float(-57.97))].into(),
        cost: CostInfo {
            planned: [("query_bytes".to_string(), Scalar::Int(61_200))].into(),
            built: [("query_bytes".to_string(), Scalar::Int(61_200))].into(),
            drift: vec![DriftEntry {
                column: "expansion".into(),
                planned: 1.009,
                built: 1.01,
                drift: 0.00099,
            }],
        },
        timing: Some(Timing {
            phase: "answer".into(),
            samples: 100,
            warmup_s: 3.0,
            measurement_s: 5.0,
            mean_ns: 1.0,
            min_ns: 1.0,
            max_ns: 2.0,
            stddev_ns: 0.1,
        }),
        checks: ChecksInfo {
            present_ok: 16,
            absent_bot: 16,
            pins: "ok".into(),
        },
    };
    let json = serde_json::to_string_pretty(&doc).unwrap();
    assert!(json.contains("\"schema\": \"keyword-pir/result/v1\""));
    assert!(json.contains("\"kind\": \"answer\""));
    let back: ResultSidecar = serde_json::from_str(&json).unwrap();
    assert_eq!(back, doc);
    let v: serde_json::Value = serde_json::from_str(&json).unwrap();
    for k in [
        "recipe",
        "provenance",
        "execution",
        "resolved",
        "shape",
        "bounds",
        "cost",
        "timing",
        "checks",
    ] {
        assert!(v.get(k).is_some(), "{k}");
    }
    assert!(v["execution"]["non_contract_reason"].is_null());
}

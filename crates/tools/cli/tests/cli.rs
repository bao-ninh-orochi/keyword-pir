//! The `keyword-pir` binary end to end (`assert_cmd`), on tiny stores: the catalogue commands, the matrix, the
//! diagnostics and their exit codes, the planner, `run`, `trace` and the generated documents.
use assert_cmd::Command;
use serde_json::Value;
use std::path::Path;

fn kp() -> Command {
    Command::cargo_bin("keyword-pir").expect("the keyword-pir binary")
}

/// Run and return (exit code, stdout, stderr).
fn run(args: &[&str]) -> (i32, String, String) {
    let out = kp().args(args).output().expect("run keyword-pir");
    (
        out.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&out.stdout).to_string(),
        String::from_utf8_lossy(&out.stderr).to_string(),
    )
}

fn ok(args: &[&str]) -> String {
    let (code, out, err) = run(args);
    assert_eq!(
        code, 0,
        "{args:?}: exit {code}\nstdout: {out}\nstderr: {err}"
    );
    out
}

fn json(args: &[&str]) -> Value {
    let out = ok(args);
    serde_json::from_str(&out).unwrap_or_else(|e| panic!("{args:?}: not JSON ({e}): {out}"))
}

// ---- list, show, zoo ----

#[test]
fn list_shows_the_catalogue_and_filters_it() {
    let all = ok(&["list"]);
    for id in [
        "frodo",
        "simple",
        "bff",
        "ribbon",
        "scf",
        "pla",
        "hashbins",
        "mphf",
        "interleave",
        "anylane",
        "generic",
        "linear",
    ] {
        assert!(
            all.lines().any(|l| l.split_whitespace().next() == Some(id)),
            "{id} missing:\n{all}"
        );
    }
    let pirs = ok(&["list", "pirs"]);
    assert!(pirs.contains("frodo") && !pirs.contains("bff"), "{pirs}");
    let windowed = json(&[
        "list",
        "adapters",
        "--caps",
        "windowed,sum-decode",
        "--maturity",
        "reference",
        "--json",
    ]);
    let ids: Vec<&str> = windowed
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids, ["bff", "hashbins", "mphf", "ribbon"]);
    let experimental = json(&["list", "--maturity", "experimental", "--json"]);
    assert!(
        experimental
            .as_array()
            .unwrap()
            .iter()
            .all(|e| e["maturity"] == "experimental")
    );
    let (code, _, err) = run(&["list", "--caps", "nonsense"]);
    assert_eq!(code, 4, "{err}");
    assert!(err.contains("unknown capability"), "{err}");
}

#[test]
fn show_prints_parameters_and_capabilities() {
    let s = ok(&["show", "scf"]);
    assert!(
        s.contains("sizing") && s.contains("required") && s.contains("partite,pick-decode"),
        "{s}"
    );
    let v = json(&["show", "ribbon", "--json"]);
    assert_eq!(v["lane_twin"], "ribbon-lane");
    assert_eq!(v["params"].as_array().unwrap().len(), 2);
    let c = json(&["show", "homomorphic", "--json"]);
    assert_eq!(c["theorem"], "Thm 3");
    let (code, _, err) = run(&["show", "nope"]);
    assert_eq!(code, 4, "{err}");
}

#[test]
fn zoo_lists_the_recipes_by_tag() {
    let t3 = ok(&["zoo", "--tag", "table3"]);
    let ids: Vec<&str> = t3
        .lines()
        .skip(1)
        .map(|l| l.split_whitespace().next().unwrap())
        .collect();
    assert_eq!(
        ids,
        [
            "chalamet-f",
            "kpir-index-s",
            "lanepir-f",
            "lanepir-s",
            "risepir-f",
            "risepir-s"
        ]
    );
    let v = json(&["zoo", "--json"]);
    let all = v.as_array().unwrap();
    assert!(all.len() >= 25, "{}", all.len());
    let hom_s = all.iter().find(|r| r["id"] == "ibff-hom-s").unwrap();
    assert_eq!(hom_s["expect_failure"], "E-ALIGN");
    // the INSECURE smoke recipes are listed only by a build with feature `mock`
    let mocks = all
        .iter()
        .filter(|r| r["tags"].as_array().unwrap().iter().any(|t| t == "mock"))
        .count();
    assert_eq!(mocks, if cfg!(feature = "mock") { 4 } else { 0 });
}

// ---- matrix, why-not ----

#[test]
fn the_matrix_prints_the_codes_of_the_design() {
    let s = ok(&["matrix"]);
    let row = |key: &str| {
        s.lines()
            .find(|l| l.starts_with(key))
            .unwrap_or_else(|| panic!("no row {key}:\n{s}"))
            .to_string()
    };
    assert!(row("interleave(bff{arity=3})").contains("ok (ibff-hom-f)"));
    assert!(row("interleave(bff{arity=3})").contains("no E-ALIGN"));
    assert!(row("onelane(bff{arity=3})  ").contains("cond E-SHAPE"));
    assert!(row("wholerows{shape=kpir}(pla{eps=4})").contains("ok (kpir-index-s)"));
    let v = json(&["matrix", "--format", "json"]);
    assert_eq!(v["m"], 1_000_000);
    assert_eq!(v["cells"].as_array().unwrap().len(), 22 * 24); // 22 rows x 4 constructions x 6 PIRs
    let md = ok(&[
        "matrix",
        "--pir",
        "frodo",
        "--construction",
        "linear",
        "--format",
        "md",
        "--m",
        "1e5",
    ]);
    assert!(
        md.starts_with("| adapter expression | linear / frodo |"),
        "{md}"
    );
    let (code, _, err) = run(&["matrix", "--pir", "mock"]);
    assert_eq!(code, 4, "{err}");
}

#[test]
fn why_not_exits_2_for_an_incompatible_triple() {
    let (code, out, _) = run(&["why-not", "linear", "simple", "bff{arity=3}"]);
    assert_eq!(code, 2, "{out}");
    assert!(out.starts_with("no "), "{out}");
    assert!(
        out.contains("E-LINEAR-NEEDED") && out.contains("try  "),
        "{out}"
    );
    let (code, out, _) = run(&[
        "why-not",
        "homomorphic",
        "simple",
        "interleave(bff{arity=3})",
    ]);
    assert_eq!(code, 2);
    assert!(
        out.contains("E-ALIGN") && out.contains("Misaligned"),
        "{out}"
    );
    assert!(
        out.contains("PIR frodo") && out.contains("[zoo: ibff-hom-f]"),
        "{out}"
    );
    let (code, out, _) = run(&[
        "why-not",
        "generic",
        "frodo",
        "wholerows{shape=kpir}(bff{arity=3})",
    ]);
    assert_eq!(code, 2);
    assert!(
        out.contains("E-TAU") && out.contains("[zoo: kpir-kvs-f]"),
        "{out}"
    );
    // a valid triple: exit 0, and the recipe it is in the zoo under
    let (code, out, _) = run(&["why-not", "partite", "frodo", "interleave(bff{arity=3})"]);
    assert_eq!(code, 0);
    assert!(
        out.starts_with("ok ") && out.contains("zoo recipe: ibff-f"),
        "{out}"
    );
    // a cond cell is valid
    let (code, out, _) = run(&["why-not", "linear", "simple", "onelane(bff{arity=3})"]);
    assert_eq!(code, 0, "{out}");
    assert!(out.starts_with("cond") && out.contains("E-SHAPE"), "{out}");
}

#[test]
fn bad_usage_exits_4() {
    for args in [
        vec!["why-not", "nope", "frodo", "bff"],
        vec!["why-not", "generic", "nope", "bff"],
        vec!["why-not", "generic", "frodo", "bff{arity=3"],
        vec!["why-not", "generic", "frodo", "bff{arity=9}"],
        vec![
            "why-not",
            "generic",
            "frodo",
            "wholerows{shape=kpir}(pla{eps=?})",
        ],
        vec!["explain-expr", "scf{arity=4}"],
        vec!["explain-expr", "anylane(ribbon{beta=128,eta=4})"],
        vec!["estimate", "nope@1"],
        vec!["estimate", "lanepir-s@256", "--set", "color=red"],
        vec!["estimate", "lanepir-s@256", "--set", "kappa=40"],
        vec!["estimate", "lanepir-s@256", "--set", "n=70000"],
        vec!["estimate", "lanepir-s@256", "--set", "shape=bogus"],
        vec![
            "estimate",
            "generic",
            "frodo",
            "bff{arity=3}",
            "--set",
            "shape=bogus",
        ],
        vec![
            "estimate",
            "generic",
            "frodo",
            "bff{arity=3}",
            "--set",
            "kappa=40",
        ],
        vec![
            "estimate",
            "generic",
            "frodo",
            "bff{arity=3}",
            "--set",
            "n=9223372036854775808",
        ],
        vec!["estimate", "lanepir-s@256", "--sweep", "m=1,2"],
        vec!["run", "lanepir-s@4"],
        vec!["run", "expansion-figure"],
        vec!["run", "dev-s", "--keys", "0"],
        vec!["trace", "dev-s", "--key", "0xzz"],
        vec!["frobnicate"],
        vec!["docs"],
    ] {
        let (code, _, err) = run(&args);
        assert_eq!(code, 4, "{args:?}: {err}");
        assert!(err.starts_with("error:"), "{args:?}: {err}");
        // clap's own text starts with `error: `, and `main` adds one: print it once
        assert!(!err.starts_with("error: error:"), "{args:?}: {err}");
    }
    // the misplaced parameter is answered by name
    let (_, _, err) = run(&["explain-expr", "anylane(ribbon{beta=128,eta=4})"]);
    assert!(err.contains("`eta` belongs to `anylane`"), "{err}");
    assert!(run(&["--help"]).0 == 0 && run(&["why-not", "--help"]).0 == 0);
    assert!(run(&["--version"]).1.starts_with("keyword-pir "));
}

// ---- explain, explain-expr, estimate ----

#[test]
fn explain_expr_resolves_an_expression() {
    let v = json(&[
        "explain-expr",
        "anylane{eta=4,l0=0,rho=fit_square(0.99)}(ribbon{beta=128,f=64})",
        "--json",
    ]);
    assert_eq!(
        v["canonical"],
        "anylane{eta=4,l0=0,rho=fit_square(0.99)}(ribbon{beta=128,f=64})"
    );
    let chain = v["chain"].as_array().unwrap();
    assert_eq!(chain[0]["id"], "ribbon");
    assert_eq!(chain[0]["shape"], "lane-structure");
    assert_eq!(chain[1]["params"]["rho"]["fit_square"][0], 0.99);
    assert_eq!(v["desc"]["shape"], "linear");
    assert_eq!(v["desc"]["decode"], "lane-sum-pick");
    assert_eq!(v["desc"]["typical_e"], serde_json::json!([1.008, 1.013]));
    assert_eq!(v["holes"].as_array().unwrap().len(), 0);
    // `auto` is resolved per PIR flavor
    let f = json(&[
        "explain-expr",
        "anylane(ribbon{beta=128})",
        "--pir",
        "frodo",
        "--json",
    ]);
    assert_eq!(
        f["canonical"],
        "anylane{eta=4,l0=4,rho=target_load(0.99,0.0025,8)}(ribbon{beta=128,f=64})"
    );
    // a hole is listed, not an error
    let h = json(&[
        "explain-expr",
        "wholerows{shape=kpir}(pla{eps=?,f=64})",
        "--json",
    ]);
    assert_eq!(h["holes"][0]["id"], "pla");
    assert_eq!(h["holes"][0]["param"], "eps");
    // a refusal inside the chain is reported with its code
    let r = json(&[
        "explain-expr",
        "wholerows{shape=kpir}(bff{arity=3})",
        "--json",
    ]);
    assert_eq!(r["desc"]["refused"], "E-TAU");
}

#[test]
fn explain_names_the_parts_and_the_cell() {
    let s = ok(&["explain", "lanepir-s@256"]);
    assert!(
        s.contains("Thm 4") && s.contains("matrix cell   ok (lanepir-s)"),
        "{s}"
    );
    assert!(
        s.contains("stage 1  ribbon") && s.contains("stage 2  anylane"),
        "{s}"
    );
    let t = ok(&[
        "explain",
        "homomorphic",
        "simple",
        "interleave(bff{arity=3})",
    ]);
    assert!(t.contains("no E-ALIGN"), "{t}");
}

#[test]
fn estimate_plans_without_a_setup() {
    let s = ok(&["estimate", "lanepir-s@256"]);
    assert!(
        s.starts_with("lanepir-s@256 = linear( simple{kappa=9,n=1275,shape=auto}, anylane"),
        "{s}"
    );
    assert!(
        s.contains("matrix rho x omega") && s.contains("delta <= 2^-"),
        "{s}"
    );
    let v = json(&["estimate", "lanepir-s@256", "--format", "json"]);
    assert_eq!(v["plan_only"], true);
    assert_eq!(v["cost"]["m"], 1_000_000);
    assert_eq!(v["cost"]["w"], 235);
    // the paper's "work (M)" column: the elements Answer multiplies, as the report derives them (rho x omega =
    // 15 305 x 15 510 from the plan's model of the fit; the built run of the paper has 236.9 M, Table II)
    assert!(
        s.contains("work (M elements)") && s.contains("237.4"),
        "{s}"
    );
    let work = v["cost"]["work_elements"].as_f64().unwrap();
    assert_eq!(work, 15_305.0 * 15_510.0);
    assert_eq!(v["bounds"]["theorem"], "Theorem 4 (Sigma_lane)");
    let small = json(&[
        "estimate",
        "kpir-kvs-f@256,d3",
        "--set",
        "m=20000",
        "--format",
        "json",
    ]);
    assert_eq!(small["cost"]["m"], 20000);
    assert_eq!(small["cost"]["queries"], 3);
    // a triple that names no recipe
    let csv = ok(&[
        "estimate",
        "generic",
        "frodo",
        "bff{arity=4}",
        "--format",
        "csv",
        "--set",
        "value_bytes=64",
    ]);
    let lines: Vec<&str> = csv.lines().collect();
    assert_eq!(lines.len(), 2);
    assert!(
        lines[0].starts_with("construction,pir,adapter,m,value_bytes"),
        "{csv}"
    );
    assert!(lines[1].starts_with("generic,frodo,"), "{csv}");
    // an incompatible triple is refused with its code, and `why-not` is named
    let (code, _, err) = run(&["estimate", "linear", "simple", "bff{arity=3}"]);
    assert_eq!(code, 2, "{err}");
    assert!(
        err.contains("E-LINEAR-NEEDED") && err.contains("why-not"),
        "{err}"
    );
    // a plan-only model has no keyword-level estimate yet
    let (code, _, err) = run(&["estimate", "generic", "model-sqrt", "bff{arity=3}"]);
    assert_eq!(code, 4, "{err}");
}

// ---- run, trace ----

#[test]
fn run_checks_present_and_absent_keys_on_the_typed_path() {
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("result.json");
    let s = ok(&[
        "run",
        "dev-s",
        "--m",
        "200",
        "--keys",
        "4",
        "--out",
        out.to_str().unwrap(),
    ]);
    assert!(
        s.starts_with("dev-s@32  path = typed  contract = false"),
        "{s}"
    );
    assert!(
        s.contains("present 4/4 decode, absent 4/4 bot, pins n/a"),
        "{s}"
    );
    assert!(s.contains("equal to the cost columns: true"), "{s}");
    let doc: Value = serde_json::from_str(&std::fs::read_to_string(&out).unwrap()).unwrap();
    assert_eq!(doc["schema"], "keyword-pir/result/v1");
    assert_eq!(doc["kind"], "run");
    assert_eq!(doc["execution"]["path"], "typed");
    assert_eq!(doc["execution"]["contract"], false);
    assert_eq!(doc["execution"]["insecure"], false);
    assert_eq!(doc["checks"]["present_ok"], 4);
    assert_eq!(doc["checks"]["absent_bot"], 4);
    assert_eq!(doc["resolved"]["store"]["m"], 200);
    assert!(
        doc["recipe"]["hash"]
            .as_str()
            .unwrap()
            .starts_with("sha256:")
    );
}

#[test]
fn run_covers_the_four_constructions() {
    for v in [
        "kpir-kvs-s",
        "ibff-f",
        "ibff-hom-f",
        "chalamet-layout-f",
        "risepir-s",
        "lanepir-f",
    ] {
        let (code, out, err) = run(&["run", v, "--m", "100", "--keys", "2"]);
        assert_eq!(code, 0, "{v}: {out}{err}");
        assert!(
            out.contains("present 2/2 decode, absent 2/2 bot"),
            "{v}: {out}"
        );
        assert!(out.contains("path = typed"), "{v}: {out}");
    }
}

#[test]
fn run_reports_a_documented_refusal() {
    let (code, out, _) = run(&["run", "ibff-hom-s", "--m", "100", "--keys", "2"]);
    assert_eq!(code, 0, "{out}");
    assert!(
        out.contains("documented refusal") && out.contains("E-ALIGN") && out.contains("Misaligned"),
        "{out}"
    );
}

#[test]
fn run_refuses_an_insecure_entry_without_the_flag() {
    let (code, _, err) = run(&["run", "tiny-linear", "--m", "100"]);
    assert_eq!(code, 4, "{err}");
    // without feature `mock` the recipe is not listed; with it, the refusal names the flag
    assert!(
        err.contains("--allow-insecure") || err.contains("no recipe") || err.contains("unknown"),
        "{err}"
    );
}

#[cfg(feature = "mock")]
#[test]
fn run_stamps_an_insecure_result() {
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("mock.json");
    let (code, text, err) = run(&[
        "run",
        "tiny-linear",
        "--m",
        "300",
        "--keys",
        "4",
        "--allow-insecure",
        "--out",
        out.to_str().unwrap(),
    ]);
    assert_eq!(code, 0, "{text}{err}");
    assert!(text.contains("INSECURE"), "{text}");
    let doc: Value = serde_json::from_str(&std::fs::read_to_string(&out).unwrap()).unwrap();
    assert_eq!(doc["execution"]["insecure"], true);
    assert_eq!(doc["execution"]["contract"], false);
    let (code, _, err) = run(&["run", "tiny-linear", "--m", "300"]);
    assert_eq!(code, 4);
    assert!(err.contains("--allow-insecure"), "{err}");
}

#[test]
fn trace_shows_how_a_key_travels() {
    let t = ok(&[
        "trace",
        "risepir-f@256",
        "--m",
        "100",
        "--key",
        "0x2a00000000000000",
        "--format",
        "ascii",
    ]);
    assert!(
        t.contains("probe 0")
            && t.contains("probe 1")
            && t.contains("part:")
            && t.contains("position:"),
        "{t}"
    );
    assert!(t.contains("key_in_store: true"), "{t}");
    let j = json(&[
        "trace", "dev-s", "--m", "100", "--key", "absent:1", "--server", "--format", "json",
    ]);
    assert_eq!(j["fields"]["server_view"], "attached");
    assert_eq!(j["fields"]["key_in_store"], "false");
    let adapter = &j["children"][0];
    assert!(adapter["fields"]["lanes"].as_str().is_some());
    assert!(
        adapter["fields"]["query_vector"]
            .as_str()
            .unwrap()
            .contains("rows")
    );
    // the client view has no server fields
    let c = json(&[
        "trace",
        "dev-s",
        "--m",
        "100",
        "--key",
        "0x0100000000000000",
        "--format",
        "json",
    ]);
    assert!(c["fields"].get("server_view").is_none());
    assert!(
        c["children"][0]["fields"]
            .get("server_matrix_elements")
            .is_none()
    );
    // a hex key
    let h = json(&[
        "trace",
        "kpir-kvs-s",
        "--m",
        "100",
        "--key",
        "0x6300000000000000",
        "--format",
        "json",
    ]);
    assert_eq!(h["fields"]["key_in_store"], "true");
    // the store is the bench's: the keys are le64(i) for i < m, so index 100 and the old text keys are absent
    for key in ["0x6400000000000000", "user:1", "0x6300"] {
        let a = json(&[
            "trace",
            "kpir-kvs-s",
            "--m",
            "100",
            "--key",
            key,
            "--format",
            "json",
        ]);
        assert_eq!(a["fields"]["key_in_store"], "false", "{key}");
    }
}

// ---- docs ----

/// A directory that looks like a checkout: `Cargo.toml` and the shipped recipes (`docs` refuses any other root).
fn fake_checkout() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("Cargo.toml"), "[workspace]\n").unwrap();
    let recipes = dir.path().join("recipes");
    std::fs::create_dir_all(&recipes).unwrap();
    for (stem, text) in keyword_pir_zoo::EMBEDDED {
        std::fs::write(recipes.join(format!("{stem}.toml")), text).unwrap();
    }
    dir
}

#[test]
fn docs_refuse_a_root_that_is_not_a_checkout() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().to_str().unwrap();
    for mode in ["--write", "--check"] {
        let (code, _, err) = run(&["docs", mode, "--root", root]);
        assert_eq!(code, 4, "{err}");
        assert!(err.contains("not a keyword-pir checkout"), "{err}");
    }
    // nothing was written
    assert!(!dir.path().join("docs").exists());
    // Cargo.toml alone is not enough
    std::fs::write(dir.path().join("Cargo.toml"), "").unwrap();
    let (code, _, err) = run(&["docs", "--write", "--root", root]);
    assert_eq!(code, 4, "{err}");
    assert!(!dir.path().join("docs").exists());
}

#[test]
fn docs_write_then_check_then_tamper() {
    let dir = fake_checkout();
    let root = dir.path().to_str().unwrap();
    let w = ok(&["docs", "--write", "--root", root]);
    for f in ["catalogue.md", "compat-matrix.md", "zoo.md", "cli.md"] {
        assert!(w.contains(&format!("docs/{f}")), "{w}");
        assert!(dir.path().join("docs").join(f).is_file());
    }
    assert!(ok(&["docs", "--check", "--root", root]).starts_with("docs are fresh"));
    // writing twice changes nothing
    assert!(
        ok(&["docs", "--write", "--root", root])
            .lines()
            .all(|l| l.starts_with("unchanged"))
    );
    // a stale document: a unified diff and the fix command
    let path = dir.path().join("docs/zoo.md");
    let text = std::fs::read_to_string(&path).unwrap();
    std::fs::write(&path, text.replace("lanepir-s", "lanepir-x")).unwrap();
    let (code, _, err) = run(&["docs", "--check", "--root", root]);
    assert_eq!(code, 3, "{err}");
    assert!(
        err.contains("--- docs/zoo.md (committed)") && err.contains("+++ docs/zoo.md (generated)"),
        "{err}"
    );
    assert!(
        err.contains("@@") && err.contains("-| `lanepir-x`") && err.contains("+| `lanepir-s`"),
        "{err}"
    );
    assert!(
        err.contains("cargo run -p keyword-pir-cli -- docs --write"),
        "{err}"
    );
    // a missing document
    std::fs::remove_file(&path).unwrap();
    let (code, _, err) = run(&["docs", "--check", "--root", root]);
    assert_eq!(code, 3);
    assert!(err.contains("docs/zoo.md is missing"), "{err}");
}

#[test]
fn docs_check_fails_on_a_recipe_that_does_not_resolve() {
    let dir = fake_checkout();
    let root = dir.path().to_str().unwrap();
    ok(&["docs", "--write", "--root", root]);
    let recipes = dir.path().join("recipes");
    std::fs::write(
        recipes.join("broken.toml"),
        "schema = \"keyword-pir/recipe/v1\"\n[recipe]\nid = \"broken\"\n",
    )
    .unwrap();
    let (code, _, err) = run(&["docs", "--check", "--root", root]);
    assert_eq!(code, 3, "{err}");
    assert!(
        err.contains("recipes that do not resolve") && err.contains("broken"),
        "{err}"
    );
}

/// The committed documents are the ones this binary generates (the local twin of the CI step `docs-fresh`).
/// `KWPIR_BLESS=1 cargo test -p keyword-pir-cli` rewrites them.
#[test]
fn the_committed_docs_are_fresh() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let root = root.canonicalize().unwrap();
    if std::env::var("KWPIR_BLESS").is_ok_and(|v| v == "1") {
        ok(&["docs", "--write", "--root", root.to_str().unwrap()]);
    }
    let (code, out, err) = run(&["docs", "--check", "--root", root.to_str().unwrap()]);
    assert_eq!(code, 0, "{out}{err}");
}

// ---- caps and hostile arguments ----

#[test]
fn run_and_trace_refuse_sizes_above_the_documented_caps() {
    let (code, _, err) = run(&["run", "dev-s", "--m", "1e15"]);
    assert_eq!(code, 4, "{err}");
    assert!(err.contains("2^27"), "{err}");
    let (code, _, err) = run(&["run", "dev-s", "--m", "134217729"]);
    assert_eq!(code, 4, "{err}");
    assert!(err.contains("2^27"), "{err}");
    let (code, _, err) = run(&["run", "dev-s", "--keys", "1048577"]);
    assert_eq!(code, 4, "{err}");
    assert!(err.contains("2^20"), "{err}");
    let (code, _, err) = run(&["run", "dev-s", "--keys", "4294967295"]);
    assert_eq!(code, 4, "{err}");
    assert!(err.contains("2^20"), "{err}");
    let (code, _, err) = run(&["trace", "dev-s", "--key", "a", "--m", "1e15"]);
    assert_eq!(code, 4, "{err}");
    assert!(err.contains("2^27"), "{err}");
    // The caps are in the help (and so in docs/cli.md).
    let help = ok(&["run", "--help"]);
    assert!(help.contains("2^27") && help.contains("2^20"), "{help}");
}

#[cfg(unix)]
#[test]
fn a_non_utf8_argument_is_a_usage_error_not_a_panic() {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;
    let bad = OsStr::from_bytes(b"dev-\xff");
    let out = kp().arg("show").arg(bad).output().expect("run");
    assert_eq!(out.status.code(), Some(4));
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.starts_with("error:") && err.contains("UTF-8"), "{err}");
    assert!(!err.contains("panicked"), "{err}");
}

// ---- the AWS run's variant list (#187) ----

/// The variant ids that `run-set.sh` runs are derived from the recipes (`zoo --tag aws-run --variants --arity 3`),
/// and they are exactly the 26 answer variants, and the 13 per size of the setup sets, that the archived run
/// finished (`run-set.done` of `results/aws-20261011`).
#[test]
fn the_aws_variant_list_is_the_recipes_and_equals_the_archived_run() {
    let derived: Vec<String> = ok(&["zoo", "--tag", "aws-run", "--variants", "--arity", "3"])
        .lines()
        .map(str::to_string)
        .collect();
    assert_eq!(derived.len(), 26, "{derived:?}");
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../results/aws-20261011");
    let done = |dir: &str| -> Vec<String> {
        let text = std::fs::read_to_string(root.join(dir).join("run-set.done"))
            .unwrap_or_else(|e| panic!("{dir}/run-set.done: {e}"));
        text.lines()
            .map(|l| l.split_once(' ').expect("`<set> <variant>`").1.to_string())
            .collect()
    };
    let sorted = |mut v: Vec<String>| {
        v.sort();
        v
    };
    let answer = done("kwpir-a/aws-answer");
    assert_eq!(sorted(derived.clone()), sorted(answer));
    // the setup sets are the answer list at one size each (run-set.sh derives them that way)
    for (dir, size) in [
        ("kwpir-a/aws-setup-256", "256"),
        ("kwpir-b/aws-setup-1024", "1024"),
    ] {
        let at_size: Vec<String> = derived
            .iter()
            .filter(|v| v.split_once('@').map(|(_, s)| s.split(',').next()) == Some(Some(size)))
            .cloned()
            .collect();
        assert_eq!(at_size.len(), 13, "{size}");
        assert_eq!(sorted(at_size), sorted(done(dir)), "{dir}");
    }
    // without the arity filter the d = 4 variants of the BFF recipes come along
    let all = ok(&["zoo", "--tag", "aws-run", "--variants"]);
    assert!(all.lines().count() > 26 && all.contains(",d4"));
    // flags that make no sense together are refused
    assert_eq!(run(&["zoo", "--arity", "3"]).0, 4);
    assert_eq!(run(&["zoo", "--json", "--variants"]).0, 4);
}

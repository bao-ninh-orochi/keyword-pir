//! `run` and `trace` through the erased path (`path = dyn`) and the exit code 3, with recipes the embedded zoo
//! does not have: a partite recipe over a Ribbon band the typed arms do not cover, and a recipe whose
//! correctness target the bound misses.
use keyword_pir_catalogue::{builtin, register_recipes};
use keyword_pir_cli::{Ctx, execute, exit};
use keyword_pir_recipe::Recipe;

fn recipe(id: &str, construction: &str, pir: &str, expr: &str, delta: &str) -> Recipe {
    let text = format!(
        r#"schema = "keyword-pir/recipe/v1"
[recipe]
id = "{id}"
title = "test recipe"
construction = "{construction}"
tables = []
paper = "test"
tags = ["dev"]
[pir]
id = "{pir}"
kappa = 9
n = 128
shape = "auto"
[adapter]
expr = "{expr}"
[store]
m = 400
workload = "synthetic"
[variants]
value_bytes = [32]
[seeds]
master = "label:keyword-pir/{id}"
[profile]
name = "reference"
[checks]
present = 4
absent = 4
delta_target = {delta}
[expect."32"]
"#
    );
    Recipe::parse_named(id, &text).unwrap_or_else(|e| panic!("{id}: {e}"))
}

fn ctx(recipes: Vec<Recipe>) -> Ctx {
    let mut reg = builtin();
    register_recipes(&mut reg, &recipes).unwrap();
    Ctx { reg, recipes }
}

fn go(ctx: &Ctx, args: &[&str]) -> (u8, String) {
    let argv: Vec<String> = args.iter().map(ToString::to_string).collect();
    match execute(ctx, &argv) {
        Ok(o) => (o.code, format!("{}{}", o.text, o.err)),
        Err(f) => (f.code, f.message),
    }
}

#[test]
fn run_and_trace_use_assemble_when_the_zoo_has_no_arm() {
    // ribbon{beta=64}: the typed arms cover beta = 128 only
    let c = ctx(vec![recipe(
        "dyn-demo",
        "partite",
        "simple",
        "interleave(ribbon{beta=64,f=64})",
        "\"none\"",
    )]);
    let (code, out) = go(&c, &["run", "dyn-demo", "--keys", "4"]);
    assert_eq!(code, exit::OK, "{out}");
    assert!(out.contains("path = dyn"), "{out}");
    assert!(out.contains("present 4/4 decode, absent 4/4 bot"), "{out}");
    assert!(out.contains("equal to the cost columns: true"), "{out}");
    let (code, out) = go(&c, &["trace", "dyn-demo", "--key", "user:3"]);
    assert_eq!(code, exit::OK, "{out}");
    assert!(out.contains("probe 0") && out.contains("probe 63"), "{out}");
    assert!(out.contains("construction: Partite"), "{out}");
}

#[test]
fn a_missed_correctness_target_is_exit_3() {
    let c = ctx(vec![
        recipe(
            "strict",
            "linear",
            "simple",
            "anylane(ribbon{beta=128,f=64})",
            "-300",
        ),
        recipe(
            "lenient",
            "linear",
            "simple",
            "anylane(ribbon{beta=128,f=64})",
            "-40",
        ),
    ]);
    let (code, out) = go(&c, &["run", "strict"]);
    assert_eq!(code, exit::CHECK, "{out}");
    assert!(
        out.contains("delta_target -300: MISSED") && out.contains("FAILED"),
        "{out}"
    );
    let (code, out) = go(&c, &["run", "lenient"]);
    assert_eq!(code, exit::OK, "{out}");
    assert!(out.contains("delta_target -40: met"), "{out}");
}

/// The channels of exit 3: the report stays on stdout and the failure summary goes to stderr; nothing of a
/// passing run goes to stderr.
#[test]
fn the_failure_summary_of_run_goes_to_stderr() {
    let c = ctx(vec![recipe(
        "strict-2",
        "linear",
        "simple",
        "anylane(ribbon{beta=128,f=64})",
        "-300",
    )]);
    let argv: Vec<String> = ["run", "strict-2"]
        .iter()
        .map(ToString::to_string)
        .collect();
    let o = execute(&c, &argv).unwrap();
    assert_eq!(o.code, exit::CHECK);
    assert!(o.text.contains("delta_target -300: MISSED"), "{}", o.text);
    assert!(!o.text.contains("FAILED"), "{}", o.text);
    assert_eq!(o.err, "FAILED   delta target (exit 3)\n");
}

#[test]
fn a_refused_combination_in_a_recipe_is_exit_2() {
    let c = ctx(vec![recipe(
        "bad",
        "linear",
        "simple",
        "bff{arity=3,f=64}",
        "\"none\"",
    )]);
    let (code, out) = go(&c, &["run", "bad"]);
    assert_eq!(code, exit::INCOMPATIBLE, "{out}");
    assert!(
        out.contains("E-LINEAR-NEEDED") || out.contains("E-PROBE-NEEDED"),
        "{out}"
    );
}

#[test]
fn a_hole_is_an_error_in_run() {
    let c = ctx(vec![recipe(
        "holey",
        "linear",
        "simple",
        "wholerows{shape=kpir}(pla{eps=?,f=64})",
        "\"none\"",
    )]);
    let (code, out) = go(&c, &["run", "holey"]);
    assert_eq!(code, exit::USAGE, "{out}");
    assert!(out.contains("pla.eps"), "{out}");
}

#[test]
fn a_documented_refusal_that_builds_is_exit_3() {
    // a combination that builds, documented as a why-not: the CLI notices that the failure is gone
    let text = r#"schema = "keyword-pir/recipe/v1"
[recipe]
id = "stale-why-not"
title = "stale"
construction = "partite"
tables = []
paper = "test"
tags = ["dev"]
expect_failure = "E-ALIGN"
[pir]
id = "simple"
kappa = 9
n = 128
[adapter]
expr = "interleave(ribbon{beta=64,f=64})"
[store]
m = 400
workload = "synthetic"
[variants]
value_bytes = [32]
[seeds]
master = "label:keyword-pir/stale-why-not"
[profile]
name = "reference"
[checks]
present = 4
absent = 4
delta_target = "none"
"#;
    let c = ctx(vec![Recipe::parse_named("stale-why-not", text).unwrap()]);
    let (code, out) = go(&c, &["run", "stale-why-not", "--keys", "4"]);
    assert_eq!(code, exit::CHECK, "{out}");
    assert!(
        out.contains("expected E-ALIGN, but the build succeeded"),
        "{out}"
    );
}

#[test]
fn run_builds_the_store_of_the_bench() {
    // The present keys are le64(i) and the values come from the recipe seed (keyword_pir_zoo::SyntheticKv,
    // also the bench's): a key of the old CLI store is absent, and every present key decodes.
    let c = ctx(vec![recipe(
        "shared-store",
        "partite",
        "simple",
        "interleave(ribbon{beta=64,f=64})",
        "\"none\"",
    )]);
    let (code, out) = go(
        &c,
        &["trace", "shared-store", "--key", "0x0300000000000000"],
    );
    assert_eq!(code, exit::OK, "{out}");
    assert!(out.contains("key_in_store: true"), "{out}");
    let (_, out) = go(&c, &["trace", "shared-store", "--key", "user:3"]);
    assert!(out.contains("key_in_store: false"), "{out}");
    let (code, out) = go(&c, &["run", "shared-store", "--keys", "8"]);
    assert_eq!(code, exit::OK, "{out}");
    assert!(out.contains("present 8/8 decode, absent 8/8 bot"), "{out}");
}

#[test]
fn the_sidecar_has_no_empty_provenance_string() {
    let c = ctx(vec![recipe(
        "sidecar",
        "partite",
        "simple",
        "interleave(ribbon{beta=64,f=64})",
        "\"none\"",
    )]);
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("run.json");
    let (code, text) = go(
        &c,
        &[
            "run",
            "sidecar",
            "--keys",
            "2",
            "--out",
            out.to_str().unwrap(),
        ],
    );
    assert_eq!(code, exit::OK, "{text}");
    let doc: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&out).unwrap()).unwrap();
    let p = doc["provenance"].as_object().unwrap();
    assert!(p.len() >= 11);
    for (k, v) in p {
        assert!(!v.as_str().unwrap().is_empty(), "provenance.{k} is empty");
    }
    assert!(p["utc"].as_str().unwrap().ends_with('Z'));
}

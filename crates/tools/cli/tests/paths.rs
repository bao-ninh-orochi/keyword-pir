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
        Ok(o) => (o.code, o.text),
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

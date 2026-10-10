#![allow(dead_code)]
use keyword_pir_recipe::Recipe;
use std::path::PathBuf;

pub fn recipes_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../recipes")
}

/// Every `recipes/*.toml` as `(stem, text)`, sorted by stem.
pub fn recipe_texts() -> Vec<(String, String)> {
    let mut out = Vec::new();
    for e in std::fs::read_dir(recipes_dir()).expect("recipes/") {
        let p = e.expect("entry").path();
        if p.extension().is_some_and(|x| x == "toml") {
            let stem = p.file_stem().expect("stem").to_string_lossy().into_owned();
            out.push((stem, std::fs::read_to_string(&p).expect("read")));
        }
    }
    out.sort();
    out
}

pub fn all_recipes() -> Vec<Recipe> {
    recipe_texts()
        .iter()
        .map(|(stem, text)| {
            Recipe::parse_named(stem, text).unwrap_or_else(|e| panic!("{stem}: {e}"))
        })
        .collect()
}

pub fn recipe(stem: &str) -> Recipe {
    all_recipes()
        .into_iter()
        .find(|r| r.base_id() == stem)
        .unwrap_or_else(|| panic!("no recipe {stem}"))
}

/// A minimal valid keyword recipe, with `extra` appended after the checks table.
pub fn minimal(extra: &str) -> String {
    format!(
        r#"schema = "keyword-pir/recipe/v1"
[recipe]
id = "t-one"
title = "T"
construction = "generic"
tables = []
paper = "none"
tags = []
[pir]
id = "frodo"
kappa = 9
[adapter]
expr = "bff{{arity=${{arity}},f=64}}"
[store]
m = 1_000_000
workload = "synthetic"
[variants]
value_bytes = [256, 1024]
arity = [3, 4]
[seeds]
master = "label:keyword-pir/t-one"
[profile]
name = "reference"
[checks]
present = 16
absent = 16
delta_target = "none"
{extra}"#
    )
}

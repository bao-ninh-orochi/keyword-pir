//! The recipe values a typed arm must consume: `scf{grow=true}` and every parameter of the adapter expression
//! (each shows in the scheme's name).
mod common;

use common::*;
use keyword_pir_core::rand_core::SeedableRng;
use keyword_pir_core::{BuildCtx, CostReport, ErrorKind, KvSource, Result};
use keyword_pir_recipe::{AdapterExpr, Flavor, ResolvedRecipe};
use keyword_pir_zoo::{ArmInfo, BenchKeyword, KeywordVisitor, dispatch, load_embedded};
use rand_chacha::ChaCha20Rng;

/// The scheme's name.
struct Name;
impl KeywordVisitor for Name {
    type Out = String;
    fn visit<K: BenchKeyword>(self, k: K, _: &ArmInfo, _: &ResolvedRecipe) -> String {
        k.name()
    }
}

/// The scheme's name and the cost report of its built public.
struct Built;
impl KeywordVisitor for Built {
    type Out = Result<(String, CostReport)>;
    fn visit<K: BenchKeyword>(self, k: K, _: &ArmInfo, r: &ResolvedRecipe) -> Self::Out {
        let kv = store(256, 8);
        let mut ctx = BuildCtx::new(r.seed.clone());
        let mut rng = ChaCha20Rng::from_seed([5u8; 32]);
        let s = k.setup(&kv as &dyn KvSource, &mut ctx, &mut rng)?;
        Ok((k.name(), k.cost(&s.public)?))
    }
}

/// `risepir-f` on 256 keys with the tight SCF table of `scf/tests/grow.rs` (load 1.0 cannot be reached with the
/// first segment size).
fn tight_scf(grow: bool) -> ResolvedRecipe {
    let mut r = toy("risepir-f", 256, 8);
    r.pir.as_mut().unwrap().n = Some(64);
    let text = format!(
        "scf{{arity=4,bucket=1,sizing=pow2_load(1.0),f=32{}}}",
        if grow { ",grow=true" } else { "" }
    );
    r.adapter = Some(
        AdapterExpr::parse(&text)
            .unwrap()
            .resolve(Flavor::Frodo)
            .unwrap(),
    );
    r
}

#[test]
fn the_typed_scf_arm_honours_grow() {
    let (name, cost) = dispatch(&tight_scf(true), Built)
        .expect("a typed arm")
        .expect("constructs")
        .expect("the grown table builds");
    assert!(name.contains("grow=true"), "{name}");
    assert_eq!(cost.n_cells, 4 * 128, "the segment doubled once");

    let refused = dispatch(&tight_scf(false), Built)
        .expect("a typed arm")
        .expect("constructs")
        .expect_err("without grow the tight table does not build");
    assert_eq!(refused.kind(), ErrorKind::Build, "{refused}");
}

/// The adapter part of a scheme's name, with the spelling differences of `name()` undone: `;` for `,`,
/// `{..}[rho=..]` for `{..,rho=..}`, and the fixed row policy of `hashlane` (it is no recipe parameter).
fn normalised(name: &str) -> String {
    let inner = name.split_once(',').expect("construction(pir,adapter)").1;
    inner
        .strip_suffix(')')
        .unwrap()
        .replace(';', ",")
        .replace("}[", ",")
        .replace(']', "}")
        .replace(",rho=target_load(0.95,0.005,16)", "")
}

/// A recipe parameter the typed arm drops shows up as a difference between the recipe's expression and the name
/// of the built scheme. The Ribbon band's name leaves out `f` (the placement carries the fingerprint width).
#[test]
fn the_name_of_every_typed_scheme_carries_every_recipe_parameter() {
    let mut compared = 0;
    for recipe in load_embedded().unwrap() {
        let r = recipe.resolve_default().unwrap();
        if r.construction.is_none()
            || r.tags.iter().any(|t| t == "mock")
            || r.expect_failure.is_some()
        {
            continue;
        }
        let name = dispatch(&r, Name)
            .unwrap_or_else(|| panic!("{}: no typed arm", r.variant))
            .unwrap_or_else(|e| panic!("{}: {e}", r.variant));
        let expected = r
            .canonical_expr()
            .unwrap()
            .replace("ribbon{beta=128,f=64}", "ribbon{beta=128}");
        assert_eq!(normalised(&name), expected, "{}", r.variant);
        compared += 1;
    }
    assert!(compared >= 20, "only {compared} recipes compared");
}

//! The arm table: coverage of the paper recipes, reachability of every arm, and the values a typed arm refuses.
mod common;

use common::toy;
use keyword_pir_recipe::{AdapterExpr, Flavor};
use keyword_pir_zoo::{ARMS, EMBEDDED, arm_key_of, dispatch, has_arm, load_embedded};

fn resolved_variants() -> Vec<keyword_pir_recipe::ResolvedRecipe> {
    load_embedded()
        .expect("every embedded recipe parses")
        .iter()
        .flat_map(|r| {
            r.variants()
                .iter()
                .map(|v| r.resolve(v).expect("resolves"))
                .collect::<Vec<_>>()
        })
        .collect()
}

struct Probe;
impl keyword_pir_zoo::KeywordVisitor for Probe {
    type Out = ();
    fn visit<K: keyword_pir_zoo::BenchKeyword>(
        self,
        _: K,
        _: &keyword_pir_zoo::ArmInfo,
        _: &keyword_pir_recipe::ResolvedRecipe,
    ) -> Self::Out {
    }
}

#[test]
fn embedded_recipes_are_the_files_of_the_recipes_directory() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../recipes");
    let mut on_disk: Vec<String> = std::fs::read_dir(&dir)
        .expect("recipes/")
        .filter_map(|e| {
            let p = e.ok()?.path();
            (p.extension()? == "toml").then(|| p.file_stem()?.to_str().map(String::from))?
        })
        .collect();
    on_disk.sort();
    let embedded: Vec<String> = EMBEDDED.iter().map(|(s, _)| (*s).to_string()).collect();
    assert_eq!(embedded, on_disk, "EMBEDDED must list every recipes/*.toml");
    for (stem, text) in EMBEDDED {
        let disk = std::fs::read_to_string(dir.join(format!("{stem}.toml"))).unwrap();
        assert_eq!(*text, disk, "{stem}");
    }
}

/// Every recipe tagged `paper` that is a keyword scheme has a typed arm (sweeps run their own drivers).
#[test]
fn every_paper_recipe_has_a_typed_arm() {
    let mut checked = 0;
    for r in resolved_variants() {
        if r.sweep.is_some() || !r.tags.iter().any(|t| t == "paper") {
            continue;
        }
        assert!(
            has_arm(&r),
            "{}: no typed arm for {:?}",
            r.variant,
            arm_key_of(&r)
        );
        checked += 1;
    }
    assert!(checked >= 30, "the paper has 30 variants, found {checked}");
}

/// Every non-mock arm key is selected by at least one embedded recipe; with feature `mock` the mock arms too.
#[test]
fn every_arm_is_reachable_from_a_recipe() {
    let keys: Vec<_> = resolved_variants()
        .iter()
        .filter_map(|r| arm_key_of(r).map(|(c, p, ch)| (c.as_str(), p.as_str(), ch)))
        .collect();
    for a in ARMS {
        assert!(
            keys.iter()
                .any(|(c, p, ch)| *c == a.construction && *p == a.pir && ch == a.chain),
            "arm {a:?} is reachable from no recipe"
        );
    }
    let expected = if cfg!(feature = "mock") { 22 } else { 18 };
    assert_eq!(ARMS.len(), expected);
}

/// Arms 11 to 14 exist only for beta = 128.
#[test]
fn a_ribbon_band_of_64_has_no_typed_arm() {
    for base in ["lanepir-f", "lanepir-s", "hashlane-ribbon-f"] {
        let mut r = toy(base, 1_000, 32);
        let flavor = if base.ends_with('s') {
            Flavor::Simple
        } else {
            Flavor::Frodo
        };
        let text = r.canonical_expr().unwrap().replace("beta=128", "beta=64");
        r.adapter = Some(AdapterExpr::parse(&text).unwrap().resolve(flavor).unwrap());
        assert!(has_arm(&r), "the key is in the table");
        assert!(
            dispatch(&r, Probe).is_none(),
            "{base}: beta = 64 must fall back"
        );
    }
}

#[test]
fn a_sweep_has_no_arm() {
    for r in resolved_variants() {
        if r.sweep.is_some() {
            assert!(dispatch(&r, Probe).is_none(), "{}", r.variant);
        }
    }
}

#[cfg(not(feature = "mock"))]
#[test]
fn mock_recipes_have_no_arm_without_the_feature() {
    for base in ["tiny-generic", "tiny-partite", "tiny-hom", "tiny-linear"] {
        let r = toy(base, 1_000, 32);
        assert!(dispatch(&r, Probe).is_none(), "{base}");
    }
}

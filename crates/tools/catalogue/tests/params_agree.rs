//! The typed zoo and the erased catalogue map recipe values onto plugin values separately (`zoo::params` and
//! `catalogue::convert`, `catalogue::pirs`). For every shipped recipe the two give the same values, so a change
//! in one copy that is not made in the other fails here. The zoo's end of the same agreement, whole schemes with
//! equal names, costs and bytes, is `assemble.rs`.
use keyword_pir_catalogue::convert::{rho_policy, segment_rule};
use keyword_pir_catalogue::pirs::lwe_pir;
use keyword_pir_catalogue::{FIXED_LANE_RHO, pir_params, to_registry_expr};
use keyword_pir_lwe::{Frodo, Simple};
use keyword_pir_recipe::{Recipe, ResolvedRecipe};
use keyword_pir_zoo::params;

fn keyword_recipes() -> Vec<ResolvedRecipe> {
    keyword_pir_zoo::EMBEDDED
        .iter()
        .filter_map(|(base, text)| {
            let r = Recipe::parse_named(base, text)
                .unwrap()
                .resolve_default()
                .unwrap();
            (r.construction.is_some() && !r.tags.iter().any(|t| t == "mock")).then_some(r)
        })
        .collect()
}

#[test]
fn the_fixed_row_policy_of_the_hash_lane_arms_is_one_value() {
    assert_eq!(FIXED_LANE_RHO, params::HASHLANE_RHO);
}

#[test]
fn both_paths_build_the_same_lwe_pir() {
    let mut checked = 0;
    for r in keyword_recipes() {
        let map = pir_params(&r).unwrap();
        let kind = r.pir.as_ref().unwrap().kind.as_str();
        let (typed, erased) = match kind {
            "frodo" => (
                params::lwe::<Frodo>(&r).map(|p| p.config().clone()),
                lwe_pir::<Frodo>(&map).map(|p| p.config().clone()),
            ),
            "simple" => (
                params::lwe::<Simple>(&r).map(|p| p.config().clone()),
                lwe_pir::<Simple>(&map).map(|p| p.config().clone()),
            ),
            other => panic!("{}: PIR `{other}`", r.variant),
        };
        assert_eq!(typed.unwrap(), erased.unwrap(), "{}", r.variant);
        checked += 1;
    }
    assert!(checked >= 20, "only {checked} recipes compared");
}

#[test]
fn both_paths_map_rho_and_sizing_alike() {
    let (mut rho, mut sizing) = (0, 0);
    for r in keyword_recipes() {
        let expr = params::adapter(&r).unwrap();
        let reg = to_registry_expr(expr).unwrap();
        let in_registry = |id: &str, name: &str| {
            let mut node = Some(&reg);
            while let Some(n) = node {
                if n.id == id {
                    return n.params.str(name).map(str::to_string);
                }
                node = n.inner.as_deref();
            }
            None
        };
        if let Ok(v) = params::value(expr, "anylane", "rho") {
            let theirs = in_registry("anylane", "rho").expect("the registry form keeps rho");
            assert_eq!(
                params::rho_policy(v).unwrap(),
                rho_policy(&theirs).unwrap(),
                "{}: rho",
                r.variant
            );
            rho += 1;
        }
        if let Ok(v) = params::value(expr, "scf", "sizing") {
            let theirs = in_registry("scf", "sizing").expect("the registry form keeps sizing");
            assert_eq!(
                params::segment_rule(v).unwrap(),
                segment_rule(&theirs).unwrap(),
                "{}: sizing",
                r.variant
            );
            sizing += 1;
        }
    }
    assert!(
        rho >= 4 && sizing >= 2,
        "compared {rho} rho and {sizing} sizing values"
    );
}

//! The typed zoo and the erased catalogue map recipe values onto plugin values separately (`zoo::params` and
//! `catalogue::convert`, `catalogue::pirs`). The recipe crate holds what needs no plugin type (the core row policy of
//! a `rho=` value, `FIXED_LANE_RHO`, the refusal text of the fast profile); the rest, which needs the LWE and SCF
//! crates (matrix shape, segment sizing, adapter parameters), is mapped twice. For every shipped recipe the two give
//! the same values, so a change in one copy that is not made in the other fails here. The zoo's end of the same agreement, whole schemes with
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
    assert_eq!(FIXED_LANE_RHO, keyword_pir_recipe::FIXED_LANE_RHO);
    assert_eq!(FIXED_LANE_RHO, params::HASHLANE_RHO);
    assert_eq!(
        params::FAST_PROFILE,
        keyword_pir_recipe::FAST_PROFILE_REFUSAL
    );
}

/// The zoo's pin keys are the recipe crate's (one list; the zoo re-exports it once it can be edited).
#[test]
fn the_pin_keys_are_one_list() {
    assert_eq!(
        keyword_pir_zoo::PIN_KEYS,
        keyword_pir_recipe::pins::PIN_KEYS
    );
}

/// The registry's entries and the recipe's construction ids spell the four constructions alike.
#[test]
fn construction_ids_agree_across_the_registry_and_the_recipe() {
    use keyword_pir_catalogue::matrix::{construction_id, construction_of};
    let reg = keyword_pir_catalogue::builtin();
    assert_eq!(reg.constructions().len(), 4);
    for c in reg.constructions() {
        assert_eq!(construction_id(c.kind), c.meta.id);
        assert_eq!(construction_of(c.meta.id), Some(c.kind));
    }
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

/// The recipe's `n = "auto"` is the LWE crate's default dimension, per flavor. The recipe crate cannot depend
/// on the LWE crate, so this test is what ties the two copies (and the security claim that only the default
/// dimension carries) together: change one side and it fails.
#[test]
fn the_recipe_default_lwe_dimensions_are_the_lwe_crates() {
    use keyword_pir_core::IndexPir;
    use keyword_pir_lwe::LweScheme;
    use keyword_pir_recipe::PirKind;
    assert_eq!(PirKind::Frodo.default_n(), Some(Frodo::DEFAULT_LWE_DIM));
    assert_eq!(PirKind::Simple.default_n(), Some(Simple::DEFAULT_LWE_DIM));
    assert_eq!(PirKind::Mock.default_n(), None);
    // the default dimension carries the 128-bit claim; any other dimension carries none
    for kind in [PirKind::Frodo, PirKind::Simple] {
        let n = i64::from(kind.default_n().unwrap());
        let claim = |n: i64| {
            let m = keyword_pir_registry::ParamMap::new()
                .with("kappa", 9i64)
                .with("n", n);
            match kind {
                PirKind::Frodo => lwe_pir::<Frodo>(&m).unwrap().info().security,
                _ => lwe_pir::<Simple>(&m).unwrap().info().security,
            }
        };
        assert_eq!(claim(n).map(|c| c.bits), Some(128.0), "{kind:?}");
        assert_eq!(claim(n + 1).map(|c| c.bits), None, "{kind:?}");
        // `n = 0` of the registry means the scheme default
        assert_eq!(claim(0).map(|c| c.bits), Some(128.0), "{kind:?}");
    }
    // the registry's own doc text quotes both numbers
    let reg = keyword_pir_catalogue::builtin();
    for (id, dim) in [
        ("frodo", Frodo::DEFAULT_LWE_DIM),
        ("simple", Simple::DEFAULT_LWE_DIM),
    ] {
        let n_doc = reg
            .pir(id)
            .unwrap()
            .params
            .iter()
            .find(|p| p.name == "n")
            .unwrap()
            .doc;
        assert!(
            n_doc.contains(&format!("{id} {dim}")),
            "`{id}` n doc: {n_doc}"
        );
    }
}

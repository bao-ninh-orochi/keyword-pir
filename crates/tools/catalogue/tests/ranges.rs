//! One set of parameter ranges (review R5c): the recipe grammar and the registry describe every adapter and
//! compiler parameter the same way, so `why-not` and the build cannot disagree.
mod common;
use common::*;
use keyword_pir_catalogue::parse_resolved;
use keyword_pir_recipe::Flavor;
use keyword_pir_recipe::expr::{ParamDefault as GramDefault, ParamTy as GramTy, lookup};
use keyword_pir_registry::{ParamDefault, ParamMap, ParamTy};

/// The grammar id that spells the registry entry `id` (a lane twin is written with its parent's id).
fn grammar_id(r: &keyword_pir_registry::Registry, id: &str) -> String {
    r.adapters()
        .iter()
        .find(|e| e.lane_twin == Some(id))
        .map_or_else(|| id.to_string(), |e| e.meta.id.to_string())
}

#[test]
fn grammar_and_registry_agree_on_every_parameter() {
    let r = registry();
    let entries = r
        .adapters()
        .iter()
        .map(|e| (e.meta.id, e.params))
        .chain(r.compilers().iter().map(|e| (e.meta.id, e.params)))
        .collect::<Vec<_>>();
    assert!(entries.len() >= 14);
    for (id, specs) in entries {
        let gid = grammar_id(&r, id);
        if gid == "index" {
            // the plan-only baseline has no parameters and is not written in recipes
            assert!(specs.is_empty());
            continue;
        }
        let def = lookup(&gid).unwrap_or_else(|| panic!("the grammar does not know `{gid}`"));
        fn names(mut v: Vec<&'static str>) -> Vec<&'static str> {
            v.sort_unstable();
            v
        }
        assert_eq!(
            names(def.params.iter().map(|p| p.name).collect()),
            names(specs.iter().map(|s| s.name).collect()),
            "`{id}`: parameter names differ"
        );
        for spec in specs {
            let g = def.params.iter().find(|p| p.name == spec.name).unwrap();
            let at = format!("`{id}.{}`", spec.name);
            match (spec.ty, g.ty) {
                (ParamTy::Int, ty) => {
                    assert_eq!(ty.int_range(), spec.range, "{at}: integer ranges differ");
                }
                (ParamTy::Bool, GramTy::Bool) => {}
                (ParamTy::Float, GramTy::Number) => {}
                (ParamTy::Str, GramTy::Ident(_) | GramTy::Rho | GramTy::Sizing) => {}
                (a, b) => panic!("{at}: registry type {a:?}, grammar type {b:?}"),
            }
            // a required parameter is required on both sides
            assert_eq!(
                spec.default == ParamDefault::Required,
                g.default == GramDefault::Required,
                "{at}: required-ness differs"
            );
            if let (ParamDefault::Int(a), GramDefault::Int(b)) = (spec.default, g.default) {
                assert_eq!(a, b, "{at}: defaults differ");
            }
        }
    }
}

/// F-TOOLB-09: the recipe validates `pir.kappa` and `pir.n` itself (the recipe layer knows no registry), so the
/// ranges it states must be the ones the registry states for the LWE PIRs, or a recipe could parse and not build.
#[test]
fn the_recipe_and_the_registry_agree_on_the_pir_ranges() {
    use keyword_pir_recipe::recipe::{PIR_KAPPA_RANGE, PIR_N_MAX};
    let r = registry();
    let lwe: Vec<_> = r
        .pirs()
        .into_iter()
        .filter(|e| ["frodo", "simple"].contains(&e.meta.id))
        .collect();
    assert_eq!(lwe.len(), 2);
    for e in lwe {
        let range = |name: &str| {
            e.params
                .iter()
                .find(|p| p.name == name)
                .unwrap_or_else(|| panic!("`{}` has no `{name}`", e.meta.id))
                .range
        };
        assert_eq!(
            range("kappa"),
            Some((i64::from(PIR_KAPPA_RANGE.0), i64::from(PIR_KAPPA_RANGE.1))),
            "`{}.kappa`",
            e.meta.id
        );
        // the registry's 0 is "the scheme default", which the recipe spells "auto"
        assert_eq!(
            range("n"),
            Some((0, i64::from(PIR_N_MAX))),
            "`{}.n`",
            e.meta.id
        );
    }
}

#[test]
fn the_registry_build_refuses_what_the_grammar_refuses() {
    let r = registry();
    // ribbon band widths: the grammar names the allowed values, and the build refuses the rest as well
    let e = parse_resolved("ribbon{beta=100}", Flavor::Simple).unwrap_err();
    assert!(e.to_string().contains("32, 64, 128, 256"), "{e}");
    // the plain Ribbon has no default load for a band of 32; its lane twin takes it
    let plain = r.adapter("ribbon").unwrap();
    let lane = r.adapter("ribbon-lane").unwrap();
    let with = |entry: &keyword_pir_registry::AdapterEntry, beta: i64| {
        let p = ParamMap::new().with("beta", beta).resolve(entry.params)?;
        (entry.build)(&p).map(|_| ())
    };
    for beta in [64i64, 128, 256] {
        assert!(with(plain, beta).is_ok(), "ribbon beta = {beta}");
    }
    for beta in [1i64, 31, 32, 100, 257, 4096] {
        assert!(
            with(plain, beta).is_err(),
            "ribbon beta = {beta} must not build"
        );
    }
    for beta in [32i64, 64, 128, 256] {
        assert!(with(lane, beta).is_ok(), "ribbon-lane beta = {beta}");
    }
    for beta in [1i64, 31, 100, 257, 4096] {
        assert!(
            with(lane, beta).is_err(),
            "ribbon-lane beta = {beta} must not build"
        );
    }
}

/// The range a PIR parameter declares is what the scheme accepts (D107: "ranges equal what the constructors
/// accept"): the largest declared `n` plans, one more is refused by the LWE crate, and the declared range itself
/// refuses it first.
#[test]
fn pir_parameter_ranges_equal_what_the_scheme_accepts() {
    use keyword_pir_core::{DbShape, IndexPir, PlainSpace};
    use keyword_pir_lwe::{Frodo, LwePir, LweScheme, Simple};
    let r = registry();
    let shape = DbShape {
        cells: 1024,
        width: 4,
        space: PlainSpace::pow2(9).unwrap(),
    };
    fn check<S: LweScheme>(r: &keyword_pir_registry::Registry, id: &str, shape: &DbShape) {
        let e = r.pir(id).unwrap();
        let spec = e.params.iter().find(|s| s.name == "n").unwrap();
        let (lo, hi) = spec.range.unwrap();
        for n in [lo, hi] {
            let p = ParamMap::new().with("n", n).with("kappa", 9i64);
            (e.plan)(&p, shape).unwrap_or_else(|err| panic!("{id}: n = {n} must plan: {err}"));
        }
        let space = PlainSpace::pow2(9).unwrap();
        let too_big = LwePir::<S>::new(space)
            .unwrap()
            .with_lwe_dim(u32::try_from(hi + 1).unwrap());
        assert!(
            too_big.plan(shape).is_err(),
            "{id}: the LWE crate must refuse n = {}",
            hi + 1
        );
        let p = ParamMap::new().with("n", hi + 1);
        assert!(
            p.resolve(e.params).is_err(),
            "{id}: the range must refuse it too"
        );
    }
    check::<Frodo>(&r, "frodo", &shape);
    check::<Simple>(&r, "simple", &shape);
}

//! F-PAPER-06: the correctness gate reads xi as well as delta, and no shipped recipe fails its own gate. The
//! plans of the paper-scale variants are analytic, so nothing is allocated here.
use keyword_pir_bench::instance::{ScaleFacts, run_reasons};
use keyword_pir_bench::rows::check_delta_target;
use keyword_pir_core::{Bounds, StoreShape};
use keyword_pir_recipe::{DeltaTarget, ResolvedRecipe};
use keyword_pir_zoo::{ArmInfo, BenchKeyword, KeywordVisitor, dispatch};

struct PlanBounds;

impl KeywordVisitor for PlanBounds {
    type Out = keyword_pir_core::Result<Bounds>;

    fn visit<K: BenchKeyword>(self, k: K, _arm: &ArmInfo, r: &ResolvedRecipe) -> Self::Out {
        let store = StoreShape {
            m: r.store.m,
            value_bytes: r.store.value_bytes.expect("a keyword recipe has a store"),
        };
        Ok(k.plan(&store)?.bounds)
    }
}

#[test]
fn every_shipped_recipe_passes_the_gate_on_delta_and_on_xi() {
    let mut gated = 0;
    let mut gated_with_target = 0;
    let mut worst_xi = f64::NEG_INFINITY;
    for recipe in keyword_pir_zoo::load_embedded().unwrap() {
        for id in recipe.variants() {
            let r = recipe.resolve(id).unwrap();
            if r.sweep.is_some() {
                continue;
            }
            // `None`: no typed arm here (MockPir without its feature); `Err`: the variant fails to plan, which
            // only a recipe that expects the failure may do.
            let bounds = match dispatch(&r, PlanBounds) {
                None => continue,
                Some(Ok(Ok(b))) => b,
                Some(Ok(Err(e)) | Err(e)) => {
                    assert!(r.expect_failure.is_some(), "{id} did not plan: {e}");
                    continue;
                }
            };
            check_delta_target(&r, &bounds)
                .unwrap_or_else(|e| panic!("{id} fails its own gate: {e}"));
            if let DeltaTarget::Log2(t) = r.checks.delta_target {
                gated_with_target += 1;
                assert!(bounds.xi.total.log2() <= f64::from(t), "{id}");
                if r.is_paper_scale() {
                    worst_xi = worst_xi.max(bounds.xi.total.log2());
                }
            } else {
                eprintln!("{id}: no delta_target (xi 2^{:.1})", bounds.xi.total.log2());
            }
            gated += 1;
        }
    }
    assert!(gated >= 20, "only {gated} variants were planned");
    assert!(
        gated_with_target >= 20,
        "only {gated_with_target} variants have a target"
    );
    assert!(worst_xi <= -40.0, "worst xi 2^{worst_xi}");
}

/// What a variant's run reasons are, as the bench computes them: the build and the security claim of this
/// binary, at the paper's scale with its pins verified.
struct Reasons;

impl KeywordVisitor for Reasons {
    type Out = Vec<&'static str>;

    fn visit<K: BenchKeyword>(self, k: K, arm: &ArmInfo, r: &ResolvedRecipe) -> Self::Out {
        let facts = ScaleFacts::of_build(&k, false, true, true);
        run_reasons(&[], arm.insecure, &facts, r)
    }
}

/// F-PAPER-07: an LWE dimension without a security claim makes a row non-contract; the paper's recipes
/// (the default dimensions of both schemes) are not affected.
#[test]
fn a_recipe_without_a_security_claim_is_not_a_contract_run_and_the_paper_recipes_are() {
    let mut checked = 0;
    for recipe in keyword_pir_zoo::load_embedded().unwrap() {
        for id in recipe.variants() {
            let r = recipe.resolve(id).unwrap();
            if r.sweep.is_some() || !r.tags.iter().any(|t| t == "paper") {
                continue;
            }
            let Some(Ok(reasons)) = dispatch(&r, Reasons) else {
                continue;
            };
            assert!(
                !reasons.contains(&"no-security-claim"),
                "{id}: a paper variant has no security claim ({reasons:?})"
            );
            checked += 1;
        }
    }
    assert!(checked >= 26, "{checked}");
    // The same recipe with n = 512: reasons name it.
    let recipe = keyword_pir_zoo::load_embedded()
        .unwrap()
        .into_iter()
        .find(|r| r.base_id() == "lanepir-s")
        .unwrap();
    let mut r = recipe.resolve_default().unwrap();
    assert_eq!(r.pir.as_ref().unwrap().n, Some(1275));
    assert!(dispatch(&r, Reasons).unwrap().unwrap().is_empty());
    r.pir.as_mut().unwrap().n = Some(512);
    assert_eq!(
        dispatch(&r, Reasons).unwrap().unwrap(),
        ["no-security-claim"]
    );
}

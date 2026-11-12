//! `assemble` against the typed zoo dispatcher: the same recipe built both ways gives the same costs and the same
//! bytes on the wire, and a refused combination fails with its code.
mod common;
use common::*;
use keyword_pir_catalogue::{
    AdapterValue, assemble_adapter, assemble_recipe, build_pir, parse_resolved,
};
use keyword_pir_core::rand_core::SeedableRng;
use keyword_pir_core::{BuildCtx, CostReport, ErrorKind, KvSource, Result, StoreShape, Wire};
use keyword_pir_recipe::{Flavor, Recipe, ResolvedRecipe};
use keyword_pir_registry::ParamMap;
use keyword_pir_zoo::{ArmInfo, BenchKeyword, KeywordVisitor, dispatch};
use rand_chacha::ChaCha20Rng;

const M: u64 = 600;
const VB: u32 = 16;

#[derive(Debug, PartialEq)]
struct Observed {
    name: String,
    cost: CostReport,
    public_payload: usize,
    query_payload: usize,
    answer_payload: usize,
    value: Option<Vec<u8>>,
    absent: Option<Vec<u8>>,
}

fn scaled(base: &str) -> ResolvedRecipe {
    let text = keyword_pir_zoo::embedded_text(base).expect("embedded recipe");
    let recipe = Recipe::parse_named(base, text).unwrap();
    let mut r = recipe.resolve_default().unwrap().with_store_m(M).unwrap();
    r.store.value_bytes = Some(VB);
    // the tiny LWE dimension of the other tests
    if let Some(p) = r.pir.as_mut() {
        p.n = Some(64);
    }
    r
}

struct Typed;

impl KeywordVisitor for Typed {
    type Out = Result<Observed>;

    fn visit<K: BenchKeyword>(self, k: K, _arm: &ArmInfo, recipe: &ResolvedRecipe) -> Self::Out {
        let kv = store(M as usize, VB as usize);
        let mut ctx = BuildCtx::new(recipe.seed.clone());
        let mut rng = ChaCha20Rng::seed_from_u64(9);
        let _ = k.plan(&StoreShape {
            m: M,
            value_bytes: VB,
        })?;
        let mut s = k.setup(&kv as &dyn KvSource, &mut ctx, &mut rng)?;
        let cost = k.cost(&s.public)?;
        let (q, st) = k.query(&s.public, &mut s.client, &key(5), &mut rng)?;
        let a = k.answer(&s.public, &s.server, &q)?;
        let value = k.recover(&s.public, &mut s.client, st, &a)?;
        let (q2, st2) = k.query(&s.public, &mut s.client, &absent(5), &mut rng)?;
        let a2 = k.answer(&s.public, &s.server, &q2)?;
        let absent_v = k.recover(&s.public, &mut s.client, st2, &a2)?;
        Ok(Observed {
            name: k.name(),
            cost,
            public_payload: s.public.payload_len(),
            query_payload: q.payload_len(),
            answer_payload: a.payload_len(),
            value,
            absent: absent_v,
        })
    }
}

fn erased(r: &ResolvedRecipe) -> std::result::Result<Observed, String> {
    let reg = registry();
    let k = assemble_recipe(&reg, r).map_err(|e| format!("{e}"))?;
    let kv = store(M as usize, VB as usize);
    let mut ctx = BuildCtx::new(r.seed.clone());
    let mut rng = ChaCha20Rng::seed_from_u64(9);
    let mut s = k
        .setup(&kv, &mut ctx, &mut rng)
        .map_err(|e| e.to_string())?;
    let cost = k.cost(&s.public).map_err(|e| e.to_string())?;
    let (q, st) = k
        .query(&s.public, &mut s.client, &key(5), &mut rng)
        .map_err(|e| e.to_string())?;
    let a = k
        .answer(&s.public, &*s.server, &q)
        .map_err(|e| e.to_string())?;
    let value = k
        .recover(&s.public, &mut s.client, st, &a)
        .map_err(|e| e.to_string())?;
    let (q2, st2) = k
        .query(&s.public, &mut s.client, &absent(5), &mut rng)
        .map_err(|e| e.to_string())?;
    let a2 = k
        .answer(&s.public, &*s.server, &q2)
        .map_err(|e| e.to_string())?;
    let absent_v = k
        .recover(&s.public, &mut s.client, st2, &a2)
        .map_err(|e| e.to_string())?;
    Ok(Observed {
        name: k.name(),
        cost,
        public_payload: s.public.payload_len(),
        query_payload: q.payload_len(),
        answer_payload: a.payload_len(),
        value,
        absent: absent_v,
    })
}

/// Every zoo recipe whose typed arm exists, built through `assemble` too: the cost columns and the payload bytes
/// on the wire are equal, and so are the decoded values. This is the report's "cells where typed and erased
/// disagree": there are none.
#[test]
fn typed_and_erased_builds_of_the_zoo_agree() {
    let mut compared = 0;
    for (base, _) in keyword_pir_zoo::EMBEDDED {
        let text = keyword_pir_zoo::embedded_text(base).unwrap();
        let recipe = Recipe::parse_named(base, text).unwrap();
        let probe = recipe.resolve_default().unwrap();
        if probe.construction.is_none()
            || probe.tags.iter().any(|t| t == "mock")
            || probe.expect_failure.is_some()
        {
            continue;
        }
        let r = scaled(base);
        let typed = dispatch(&r, Typed).unwrap_or_else(|| panic!("{base}: no typed arm"));
        let typed = typed.unwrap_or_else(|e| panic!("{base}: typed build failed: {e}"));
        let typed = typed.unwrap_or_else(|e| panic!("{base}: typed run failed: {e}"));
        let dynamic = erased(&r).unwrap_or_else(|e| panic!("{base}: erased build failed: {e}"));
        assert_eq!(
            typed.value,
            Some(value(5, VB as usize)),
            "{base}: typed decode"
        );
        assert_eq!(typed.absent, None, "{base}: typed absent");
        assert_eq!(dynamic, typed, "{base}: typed and erased differ");
        compared += 1;
    }
    assert!(compared >= 20, "only {compared} recipes compared");
}

/// The documented why-not recipe: the typed build and the erased build both refuse it, with the alignment text.
#[test]
fn the_expected_failure_recipe_is_refused_by_both_paths() {
    let r = scaled("ibff-hom-s");
    assert_eq!(r.expect_failure.as_deref(), Some("E-ALIGN"));
    let typed = dispatch(&r, Typed)
        .expect("a typed arm")
        .expect_err("typed refusal");
    assert_eq!(typed.kind(), ErrorKind::Misaligned);
    let reg = registry();
    let e = assemble_recipe(&reg, &r).err().expect("erased refusal");
    assert_eq!(e.code.map(|c| c.as_str()), Some("E-ALIGN"));
    assert_eq!(e.source.kind(), ErrorKind::Misaligned);
    assert_eq!(e.source.to_string(), typed.to_string());
}

#[test]
fn adapters_assemble_without_a_pir() {
    let reg = registry();
    let (_, e) = parse_resolved("anylane(ribbon{beta=128})", Flavor::Simple).unwrap();
    assert!(matches!(
        assemble_adapter(&reg, &e).unwrap(),
        AdapterValue::Linear(_)
    ));
    let (_, e) = parse_resolved("interleave(bff{arity=3})", Flavor::Frodo).unwrap();
    assert!(matches!(
        assemble_adapter(&reg, &e).unwrap(),
        AdapterValue::Probe(_)
    ));
    let (_, e) = parse_resolved("ribbon{beta=64}", Flavor::Frodo).unwrap();
    assert!(matches!(
        assemble_adapter(&reg, &e).unwrap(),
        AdapterValue::Probe(_)
    ));
}

#[test]
fn invalid_input_is_an_error_not_a_panic() {
    let reg = registry();
    // a hole cannot be built
    let (_, with_hole) = {
        let e = keyword_pir_recipe::expr::parse("wholerows{shape=kpir}(pla{eps=?})").unwrap();
        (0, e.resolve(Flavor::Simple).unwrap())
    };
    assert!(keyword_pir_catalogue::to_registry_expr(&with_hole).is_err());
    // an unsupported band width
    // (the grammar refuses it first, and names the allowed values)
    let refused = parse_resolved("ribbon{beta=100}", Flavor::Simple).unwrap_err();
    assert!(
        refused.to_string().contains("32, 64, 128, 256"),
        "{refused}"
    );
    // the registry refuses it too when it is handed the expression directly
    let params = ParamMap::new().with("beta", 100i64).with("f", 64i64);
    let e = keyword_pir_registry::AdapterExpr::leaf("ribbon", params);
    let err = assemble_adapter(&reg, &e).unwrap_err();
    assert!(
        err.code.is_none() && err.to_string().contains("beta"),
        "{err}"
    );
    // a plan-only model has no Setup
    assert!(build_pir(&reg, "model-sqrt", &ParamMap::new()).is_err());
    assert!(build_pir(&reg, "nope", &ParamMap::new()).is_err());
    // a bad kappa
    let p = ParamMap::new().with("kappa", 40i64);
    assert!(build_pir(&reg, "frodo", &p).is_err());
}

/// `profile = "fast"` has no path to the fast kernel: the erased build refuses it as the typed one does.
#[test]
fn the_fast_profile_is_refused_by_the_erased_path() {
    let reg = registry();
    let mut r = scaled("risepir-s");
    assemble_recipe(&reg, &r).expect("the reference profile builds");
    r.profile = keyword_pir_recipe::Profile::Fast;
    let e = assemble_recipe(&reg, &r).err().expect("fast is refused");
    assert_eq!(e.source.kind(), ErrorKind::Unsupported, "{e}");
    assert!(e.to_string().contains("profile fast"), "{e}");
    assert!(keyword_pir_catalogue::pir_params(&r).is_err());
}

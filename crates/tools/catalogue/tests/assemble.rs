//! `assemble` against the typed zoo dispatcher: the same recipe built both ways gives the same costs and the same
//! bytes on the wire (the bytes of every query and answer, part by part, not only their lengths), and a refused
//! combination fails with its code.
mod common;
use common::*;
use keyword_pir_catalogue::{
    AdapterValue, assemble_adapter, assemble_recipe, build_pir, parse_resolved,
};
use keyword_pir_core::rand_core::SeedableRng;
use keyword_pir_core::{
    BuildCtx, ConstructionKind, CostReport, ErrorKind, KvSource, Result, StoreShape, Wire,
};
use keyword_pir_erased::{DynPublic, Msg};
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
    /// The query and the answer as the typed path encodes them: the bytes of every part, in order.
    query_bytes: Vec<u8>,
    answer_bytes: Vec<u8>,
    value: Option<Vec<u8>>,
    absent: Option<Vec<u8>>,
}

fn scaled(base: &str) -> ResolvedRecipe {
    let text = keyword_pir_zoo::embedded_text(base).expect("embedded recipe");
    let recipe = Recipe::parse_named(base, text).unwrap();
    scaled_variant(&recipe.resolve_default().unwrap())
}

/// One resolved variant at the test scale: `M` pairs of `VB` bytes and a tiny LWE dimension. The adapter
/// expression keeps what the variant (and its overrides, e.g. `mean_load` at `@1024`) says.
fn scaled_variant(resolved: &ResolvedRecipe) -> ResolvedRecipe {
    let mut r = resolved.clone().with_store_m(M).unwrap();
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
            query_bytes: [q.to_bytes(), q2.to_bytes()].concat(),
            answer_bytes: [a.to_bytes(), a2.to_bytes()].concat(),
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
    let kind = k.kind();
    Ok(Observed {
        name: k.name(),
        cost,
        public_payload: s.public.payload_len(),
        query_payload: q.payload_len(),
        answer_payload: a.payload_len(),
        query_bytes: [flat(kind, true, &q), flat(kind, true, &q2)].concat(),
        answer_bytes: [flat(kind, false, &a), flat(kind, false, &a2)].concat(),
        value,
        absent: absent_v,
    })
}

/// The bytes of an erased keyword query or answer as the typed path encodes them. The erased message is a `Msg`
/// that wraps the reduction's message, whose PIR parts are themselves framed `Msg`s: `Vec<Msg>` for the queries
/// of every construction and for the answers of `Sigma_gen` and `Sigma_part`, one `Msg` for the answers of `Sigma_hom`
/// and for the queries and answers of `Sigma_lane`. Dropping the frames leaves the typed encoding (a count, then
/// the parts).
fn flat(kind: ConstructionKind, query: bool, m: &Msg) -> Vec<u8> {
    let single = match kind {
        ConstructionKind::Linear => true,
        ConstructionKind::Homomorphic => !query,
        _ => false,
    };
    let inner = m.inner_bytes();
    if single {
        return Msg::from_bytes(&inner)
            .expect("one framed part")
            .inner_bytes();
    }
    let parts = Vec::<Msg>::from_bytes(&inner).expect("framed parts");
    let mut out = (parts.len() as u64).to_le_bytes().to_vec();
    for p in &parts {
        out.extend(p.inner_bytes());
    }
    out
}

/// Every variant of every zoo recipe whose typed arm exists (not only the default one: the `@1024` overrides
/// and the `d4` variants too), built through `assemble` as well: the cost columns and the payload bytes on the
/// wire are equal, and so are the decoded values. This is the report's "cells where typed and erased disagree":
/// there are none.
#[test]
fn typed_and_erased_builds_of_the_zoo_agree() {
    let mut compared = 0;
    for (base, _) in keyword_pir_zoo::EMBEDDED {
        let text = keyword_pir_zoo::embedded_text(base).unwrap();
        let recipe = Recipe::parse_named(base, text).unwrap();
        for variant in recipe.variants() {
            let resolved = recipe.resolve(variant).unwrap();
            let base = &variant.to_string();
            if resolved.construction.is_none()
                || resolved.tags.iter().any(|t| t == "mock")
                || resolved.expect_failure.is_some()
            {
                continue;
            }
            compared += compare_one(base, &scaled_variant(&resolved));
        }
    }
    assert!(compared >= 40, "only {compared} variants compared");
}

fn compare_one(base: &str, r: &ResolvedRecipe) -> usize {
    let typed = dispatch(r, Typed).unwrap_or_else(|| panic!("{base}: no typed arm"));
    let typed = typed.unwrap_or_else(|e| panic!("{base}: typed build failed: {e}"));
    let typed = typed.unwrap_or_else(|e| panic!("{base}: typed run failed: {e}"));
    let dynamic = erased(r).unwrap_or_else(|e| panic!("{base}: erased build failed: {e}"));
    assert_eq!(
        typed.value,
        Some(value(5, VB as usize)),
        "{base}: typed decode"
    );
    assert_eq!(typed.absent, None, "{base}: typed absent");
    // the bytes first, with a short message (the full record prints every byte)
    assert!(
        dynamic.query_bytes == typed.query_bytes,
        "{base}: the query bytes differ"
    );
    assert!(
        dynamic.answer_bytes == typed.answer_bytes,
        "{base}: the answer bytes differ"
    );
    assert_eq!(dynamic, typed, "{base}: typed and erased differ");
    1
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
    assert_eq!(
        e.code.map(keyword_pir_registry::Code::as_str),
        Some("E-ALIGN")
    );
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
    // the text grammar has no `ribbon-lane` (docs/registry.md): only the registry API names it
    let unknown = parse_resolved("anylane(ribbon-lane{beta=128})", Flavor::Simple).unwrap_err();
    assert!(
        unknown
            .to_string()
            .contains("unknown adapter or compiler id"),
        "{unknown}"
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

/// The erased boundary works for every assembled scheme (generic, partite, homomorphic and linear, and the
/// compilers between): the public a transport delivers is bound once, with its nested adapter and PIR parts, and
/// then serves the whole protocol, decoding a present key and giving bottom for an absent one.
#[test]
fn every_assembled_scheme_binds_its_transported_public() {
    let reg = registry();
    let mut bound = 0;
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
        let k = assemble_recipe(&reg, &r).unwrap_or_else(|e| panic!("{base}: {e}"));
        let kv = store(M as usize, VB as usize);
        let mut ctx = BuildCtx::new(r.seed.clone());
        let mut rng = ChaCha20Rng::seed_from_u64(9);
        let mut s = k.setup(&kv, &mut ctx, &mut rng).unwrap();

        // the transport form: framed bytes decode to a raw public, which no call accepts
        let raw = DynPublic::from_bytes(&s.public.to_bytes()).unwrap();
        assert!(!raw.is_bound(), "{base}");
        assert_eq!(
            k.cost(&raw).unwrap_err().kind(),
            ErrorKind::Mismatch,
            "{base}: a raw public is never used"
        );
        let pp = k
            .bind_public(&s.public.inner_bytes())
            .unwrap_or_else(|e| panic!("{base}: bind_public: {e}"));
        assert!(pp.is_bound(), "{base}");
        assert_eq!(pp.inner_bytes(), s.public.inner_bytes(), "{base}");
        assert_eq!(k.cost(&pp).unwrap(), k.cost(&s.public).unwrap(), "{base}");

        // the re-bound public serves the protocol
        let (q, st) = k.query(&pp, &mut s.client, &key(5), &mut rng).unwrap();
        let a = k.answer(&pp, &*s.server, &q).unwrap();
        let v = k.recover(&pp, &mut s.client, st, &a).unwrap();
        assert_eq!(v, Some(value(5, VB as usize)), "{base}: present key");
        let (q, st) = k.query(&pp, &mut s.client, &absent(5), &mut rng).unwrap();
        let a = k.answer(&pp, &*s.server, &q).unwrap();
        assert_eq!(
            k.recover(&pp, &mut s.client, st, &a).unwrap(),
            None,
            "{base}: absent key"
        );

        // a corrupt public is an error at the boundary, never a panic
        let inner = s.public.inner_bytes();
        for bad in [
            &inner[..inner.len() - 1],
            &inner[..inner.len() / 2],
            &[][..],
        ] {
            assert!(k.bind_public(bad).is_err(), "{base}: truncated public");
        }
        bound += 1;
    }
    assert!(bound >= 20, "only {bound} recipes bound");
}

/// A `Stack` public whose part lengths disagree with the inner geometry has an empty stacked geometry, which the
/// adapter-level `bind_public` refuses (it used to bind). The honest public binds, with its nested part.
#[test]
fn a_corrupt_stack_public_does_not_bind() {
    use keyword_pir_compose::StackPublic;
    use keyword_pir_core::{Adapter, PayloadCodec};
    let reg = registry();
    let (_, e) = parse_resolved("stack(bff{arity=3})", Flavor::Frodo).unwrap();
    let AdapterValue::Probe(a) = assemble_adapter(&reg, &e).unwrap() else {
        panic!("stack of a probe adapter is a probe adapter")
    };
    let kv = store(M as usize, VB as usize);
    let codec = PayloadCodec::new(64, VB, keyword_pir_core::PlainSpace::pow2(9).unwrap()).unwrap();
    let enc = a
        .encode(
            &kv,
            &codec,
            &mut BuildCtx::new(keyword_pir_core::Seed::from_u64(1)),
        )
        .unwrap();
    let inner = enc.public.inner_bytes();
    let bound = a.bind_public(&inner).expect("the honest public binds");
    assert_eq!(bound.inner_bytes(), inner);

    let mut pp = StackPublic::<DynPublic>::from_bytes(&inner).unwrap();
    pp.part_lens[0] += 1;
    let err = a.bind_public(&pp.to_bytes()).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::Mismatch, "{err}");
    pp.part_lens.clear();
    assert!(a.bind_public(&pp.to_bytes()).is_err());
}

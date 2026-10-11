//! End-to-end test of every zoo recipe at toy scale on the real LWE PIR (PR 8b): present keys decode, absent
//! keys give bottom, and the payload sizes on the wire equal the cost columns.
mod common;

use common::*;
use keyword_pir_core::{ErrorKind, MISALIGNED_TEXT};
use keyword_pir_zoo::dispatch;
use std::time::Instant;

/// Toy store size and value size of the end-to-end runs.
const M: u64 = 2_000;
const VB: u32 = 32;

fn run(base: &str) -> Observed {
    let r = toy(base, M, VB);
    let t = Instant::now();
    let out = dispatch(
        &r,
        EndToEnd {
            present: 24,
            absent: 24,
        },
    )
    .unwrap_or_else(|| panic!("{base}: no typed arm"))
    .unwrap_or_else(|e| panic!("{base}: construction failed: {e}"))
    .unwrap_or_else(|e| panic!("{base}: run failed: {e}"));
    eprintln!("e2e {base}: {:.2?} ({})", t.elapsed(), out.name);
    out
}

fn check(base: &str) -> Observed {
    let o = run(base);
    assert_eq!(o.present_ok, 24, "{base}: present keys must decode");
    assert_eq!(o.absent_bot, 24, "{base}: absent keys must give bottom");
    // The wire payloads equal the cost columns of the built instance (D51).
    assert_eq!(o.wire_query, o.built_query, "{base}: query payload");
    assert_eq!(o.wire_answer, o.built_answer, "{base}: answer payload");
    assert_eq!(
        o.wire_public,
        o.built_hint + o.built_other_public,
        "{base}: public payload = hint + PIR public + seed + map"
    );
    assert!(
        o.probe_matches_built,
        "{base}: the adapter-alone probe must give the shape setup builds"
    );
    // The plan before setup agrees on the payload columns, except where the cell width depends on the data:
    // HashBins pads every bin to its largest load, which `plan` models (D92).
    if base.starts_with("kpir-hash") {
        let (p, b) = (o.plan_answer as f64, o.built_answer as f64);
        assert!(
            (p - b).abs() / b < 0.25,
            "{base}: planned answer {p} vs built {b}"
        );
    } else {
        assert_eq!(o.plan_answer, o.built_answer, "{base}: planned answer");
    }
    o
}

macro_rules! e2e {
    ($($name:ident => $base:literal),* $(,)?) => {
        $( #[test] fn $name() { check($base); } )*
    };
}

e2e! {
    kpir_kvs_s => "kpir-kvs-s",
    kpir_kvs_f => "kpir-kvs-f",
    ibff_s => "ibff-s",
    ibff_f => "ibff-f",
    chalamet_layout_f => "chalamet-layout-f",
    chalamet_f => "chalamet-f",
    kpir_index_s => "kpir-index-s",
    risepir_s => "risepir-s",
    risepir_f => "risepir-f",
    lanepir_s => "lanepir-s",
    lanepir_f => "lanepir-f",
    dev_s => "dev-s",
    dev_f => "dev-f",
    hashlane_ribbon_s => "hashlane-ribbon-s",
    hashlane_ribbon_f => "hashlane-ribbon-f",
    kpir_hash_s => "kpir-hash-s",
    kpir_hash_f => "kpir-hash-f",
    liang_mphf_s => "liang-mphf-s",
    liang_mphf_f => "liang-mphf-f",
}

#[test]
fn ibff_hom_f_aggregates_and_exposes_the_agg_probe() {
    let o = check("ibff-hom-f");
    assert!(o.has_agg, "Sigma_hom offers the aggregation probe");
}

#[test]
fn other_constructions_have_no_agg_probe() {
    assert!(!check("ibff-f").has_agg);
}

/// `ibff-hom-s`: SimplePIR packs several cells per answer record and the interleaved BFF is not slot aligned, so
/// the construction is refused with the alignment text (code E-ALIGN, rule A1).
#[test]
fn ibff_hom_s_fails_with_the_alignment_text() {
    let r = toy("ibff-hom-s", M, VB);
    assert_eq!(r.expect_failure.as_deref(), Some("E-ALIGN"));
    let err = match dispatch(
        &r,
        EndToEnd {
            present: 1,
            absent: 1,
        },
    ) {
        Some(Err(e)) => e,
        Some(Ok(_)) => panic!("ibff-hom-s must not construct"),
        None => panic!("ibff-hom-s has a typed arm"),
    };
    assert_eq!(err.kind(), ErrorKind::Misaligned);
    assert!(err.to_string().starts_with(MISALIGNED_TEXT), "{err}");
}

/// A second arity and the 1 kB variant of KPIR-index (kappa 9 at both sizes since D111) also work.
#[test]
fn arity_four_and_kpir_index_at_1kb() {
    use keyword_pir_recipe::Recipe;
    let text = keyword_pir_zoo::embedded_text("kpir-kvs-f").unwrap();
    let recipe = Recipe::parse_named("kpir-kvs-f", text).unwrap();
    let v = recipe.find_variant("kpir-kvs-f@1024,d4").unwrap();
    let mut r = recipe.resolve(v).unwrap().with_store_m(600).unwrap();
    r.store.value_bytes = Some(48);
    let o = dispatch(
        &r,
        EndToEnd {
            present: 8,
            absent: 8,
        },
    )
    .unwrap()
    .unwrap()
    .unwrap();
    assert_eq!((o.present_ok, o.absent_bot), (8, 8));

    let text = keyword_pir_zoo::embedded_text("kpir-index-s").unwrap();
    let recipe = Recipe::parse_named("kpir-index-s", text).unwrap();
    let v = recipe.find_variant("kpir-index-s@1024").unwrap();
    let r = recipe.resolve(v).unwrap();
    assert_eq!(r.pir.as_ref().unwrap().kappa, 9);
    let mut r = r.with_store_m(600).unwrap();
    r.store.value_bytes = Some(64);
    let o = dispatch(
        &r,
        EndToEnd {
            present: 8,
            absent: 8,
        },
    )
    .unwrap()
    .unwrap()
    .unwrap();
    assert_eq!((o.present_ok, o.absent_bot), (8, 8));
}

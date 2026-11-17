//! The compatibility matrix on the real catalogue: the codes of `docs/compat-matrix.md`, the zoo, and layer 4 of D33
//! (`matrix_agrees_with_erased_build`).
mod common;
use common::*;
use keyword_pir_catalogue::matrix::{
    CONSTRUCTIONS, PIRS, ROWS, cell, construction_id, resolve_row,
};
use keyword_pir_catalogue::to_registry_expr;
use keyword_pir_core::ConstructionKind;
use keyword_pir_recipe::Flavor;
use keyword_pir_registry::{Cell, Maturity, ParamMap};

const M: u64 = 1_000_000;

fn text(row: &str, kind: ConstructionKind, pir: &str) -> String {
    let r = registry();
    let (_, v) = cell(&r, row, kind, pir, M).unwrap();
    match &v.recipe {
        Some(id) => format!("{v} ({id})"),
        None => v.to_string(),
    }
}

/// The cells `docs/compat-matrix.md` prints, with its codes. `interleave(ribbon{beta=32})` is `beta=64` here (the plain
/// Ribbon sizes a band of 32 only without its default load, D80 (3)); the codes do not depend on the width.
#[test]
fn matrix_reproduces_the_codes_of_07() {
    use ConstructionKind::*;
    let want: &[(&str, ConstructionKind, &str, &str)] = &[
        ("bff{arity=3}", Generic, "frodo", "ok (kpir-kvs-f)"),
        ("bff{arity=3}", Generic, "simple", "ok (kpir-kvs-s)"),
        ("bff{arity=3}", Partite, "frodo", "no E-PARTITE-NEEDED"),
        ("bff{arity=3}", Homomorphic, "frodo", "no E-PARTITE-NEEDED"),
        ("bff{arity=3}", Linear, "frodo", "no E-LINEAR-NEEDED"),
        ("bff{arity=3}", Linear, "simple", "no E-LINEAR-NEEDED"),
        (
            "scf{arity=2,bucket=4,sizing=pow2_load(0.96)}",
            Generic,
            "frodo",
            "ok*",
        ),
        (
            "scf{arity=2,bucket=4,sizing=pow2_load(0.96)}",
            Partite,
            "frodo",
            "ok (risepir-f)",
        ),
        (
            "scf{arity=2,bucket=4,sizing=pow2_load(0.96)}",
            Partite,
            "simple",
            "ok (risepir-s)",
        ),
        (
            "scf{arity=2,bucket=4,sizing=pow2_load(0.96)}",
            Homomorphic,
            "frodo",
            "no E-MERGE-PICK",
        ),
        ("interleave(bff{arity=3})", Generic, "frodo", "ok*"),
        ("interleave(bff{arity=3})", Partite, "frodo", "ok (ibff-f)"),
        ("interleave(bff{arity=3})", Partite, "simple", "ok (ibff-s)"),
        (
            "interleave(bff{arity=3})",
            Homomorphic,
            "frodo",
            "ok (ibff-hom-f)",
        ),
        (
            "interleave(bff{arity=3})",
            Homomorphic,
            "simple",
            "no E-ALIGN",
        ),
        ("interleave(ribbon{beta=64})", Generic, "frodo", "ok*"),
        ("interleave(ribbon{beta=64})", Partite, "frodo", "ok*"),
        (
            "interleave(ribbon{beta=64})",
            Homomorphic,
            "frodo",
            "no E-MERGE-COEF",
        ),
        (
            "onelane(bff{arity=3})",
            Linear,
            "frodo",
            "ok (chalamet-layout-f)",
        ),
        ("onelane(bff{arity=3})", Linear, "simple", "cond E-SHAPE"),
        (
            "onelane(bff{arity=3,f=32})",
            Linear,
            "frodo",
            "ok (chalamet-f)",
        ),
        (
            "wholerows{shape=kpir}(pla{eps=4})",
            Linear,
            "frodo",
            "cond E-SHAPE",
        ),
        (
            "wholerows{shape=kpir}(pla{eps=4})",
            Linear,
            "simple",
            "ok (kpir-index-s)",
        ),
        (
            "anylane(ribbon{beta=128})",
            Linear,
            "frodo",
            "ok (lanepir-f)",
        ),
        (
            "anylane(ribbon{beta=128})",
            Linear,
            "simple",
            "ok (lanepir-s)",
        ),
        (
            "hashlane{lanes=4}(ribbon{beta=128})",
            Linear,
            "frodo",
            "ok (hashlane-ribbon-f)",
        ),
        (
            "hashlane{lanes=66}(ribbon{beta=128})",
            Linear,
            "simple",
            "ok (hashlane-ribbon-s)",
        ),
        (
            "hashbins{mean_load=65}",
            Generic,
            "frodo",
            "ok (kpir-hash-f)",
        ),
        ("mphf{algo=phast}", Generic, "simple", "ok (liang-mphf-s)"),
        // the three diagnostics of the why-not examples
        (
            "wholerows{shape=kpir}(bff{arity=3})",
            Generic,
            "frodo",
            "no E-TAU",
        ),
        ("anylane(bff{arity=3})", Linear, "frodo", "no E-UNSERVABLE"),
    ];
    for (row, kind, pir, expected) in want {
        assert_eq!(&text(row, *kind, pir), expected, "{row} / {kind:?} / {pir}");
    }
}

/// Every zoo recipe is an `ok` cell under its own name, and its expression is a row of the matrix.
#[test]
fn every_zoo_recipe_is_an_ok_cell_of_a_matrix_row() {
    let r = registry();
    let mut seen = 0;
    for recipe in keyword_pir_zoo::load_embedded().unwrap() {
        for v in recipe.variants() {
            let res = recipe.resolve(v).unwrap();
            let (Some(c), Some(p), Some(a)) =
                (res.construction, res.pir.as_ref(), res.adapter.as_ref())
            else {
                continue;
            };
            if res.expect_failure.is_some() || res.tags.iter().any(|t| t == "dev" || t == "mock") {
                continue;
            }
            let kind = keyword_pir_catalogue::construction_kind(c);
            let expr = to_registry_expr(a).unwrap();
            let verdict = r.evaluate(kind, p.kind.as_str(), &expr, M).unwrap();
            assert_eq!(verdict.cell, Cell::Ok, "{v}: {verdict}");
            assert_eq!(verdict.recipe.as_deref(), Some(res.base_id()), "{v}");
            let canonical = expr.to_string();
            assert!(
                ROWS.iter()
                    .any(|row| resolve_row(row, p.kind.as_str()).unwrap().0 == canonical),
                "{v}: `{canonical}` is not a row of the matrix"
            );
            seen += 1;
        }
    }
    assert!(seen >= 20, "only {seen} zoo variants checked");
}

/// The expected failure of the zoo, `ibff-hom-s`, is `no E-ALIGN` in the matrix and in the erased build.
#[test]
fn the_why_not_recipe_fails_with_its_code() {
    let r = registry();
    let (expr, v) = cell(
        &r,
        "interleave(bff{arity=3})",
        ConstructionKind::Homomorphic,
        "simple",
        M,
    )
    .unwrap();
    assert_eq!(
        v.code.map(keyword_pir_registry::Code::as_str),
        Some("E-ALIGN")
    );
    assert_eq!(v.detail, keyword_pir_core::MISALIGNED_TEXT);
    let e = keyword_pir_catalogue::assemble(
        &r,
        ConstructionKind::Homomorphic,
        tiny_pir(&r, "simple"),
        &expr,
    )
    .err()
    .expect("the erased build must refuse");
    assert_eq!(e.code, v.code);
    assert!(e.to_string().contains("Misaligned"), "{e}");
}

/// The zoo recipe of the adapter suggestion spelled `spelling`; fails if there is no such suggestion.
fn recipe_of(w: &keyword_pir_registry::WhyNot, spelling: &str) -> Option<String> {
    use keyword_pir_registry::Edit;
    let s = w
        .suggestions
        .iter()
        .find(|s| matches!(&s.edit, Edit::Adapter(e) if e.to_string() == spelling))
        .unwrap_or_else(|| panic!("`{spelling}` is not suggested: {:?}", w.suggestions));
    s.verdict.recipe.clone()
}

/// `why-not` also suggests compilers whose parameter has no default (`wholerows{shape}`, `hashlane{lanes}`): the
/// KPIR-index layout is the neighbour of `linear simple pla{..}`, and `hashlane(ribbon)` of a probe-shaped root.
#[test]
fn why_not_suggests_compilers_with_a_required_parameter() {
    use keyword_pir_catalogue::matrix::why_not;
    use keyword_pir_registry::Edit;
    let r = registry();
    let (expr, _) = keyword_pir_catalogue::parse_resolved("pla{eps=4}", Flavor::Simple).unwrap();
    let expr = keyword_pir_catalogue::to_registry_expr(&expr).unwrap();
    let w = why_not(&r, ConstructionKind::Linear, "simple", &expr, M, 50).unwrap();
    assert_eq!(
        w.verdict.code.map(keyword_pir_registry::Code::as_str),
        Some("E-LINEAR-NEEDED")
    );
    let spelled: Vec<String> = w
        .suggestions
        .iter()
        .filter_map(|s| match &s.edit {
            Edit::Adapter(e) => Some(e.to_string()),
            _ => None,
        })
        .collect();
    assert!(
        spelled
            .iter()
            .any(|e| e.starts_with("wholerows{shape=kpir") && e.ends_with("(pla{eps=4,f=64})")),
        "the KPIR-index layout is suggested: {spelled:?}"
    );
    assert!(
        w.suggestions.iter().all(|s| s.verdict.is_valid()),
        "every suggestion is valid"
    );
    // the suggestion is the zoo triple of `kpir-index-s`, not `ok*`
    assert_eq!(
        recipe_of(&w, "wholerows{shape=kpir,slack=1}(pla{eps=4,f=64})").as_deref(),
        Some("kpir-index-s")
    );

    let (expr, _) =
        keyword_pir_catalogue::parse_resolved("ribbon{beta=128}", Flavor::Simple).unwrap();
    let expr = keyword_pir_catalogue::to_registry_expr(&expr).unwrap();
    let w = why_not(&r, ConstructionKind::Linear, "simple", &expr, M, 50).unwrap();
    // the anylane suggestion carries the flavor's defaults: SimplePIR's, then FrodoPIR's
    assert_eq!(
        recipe_of(
            &w,
            "anylane{eta=4,l0=0,rho=fit_square(0.99)}(ribbon{beta=128,f=64})"
        )
        .as_deref(),
        Some("lanepir-s")
    );
    let (expr, _) =
        keyword_pir_catalogue::parse_resolved("ribbon{beta=128}", Flavor::Frodo).unwrap();
    let expr = keyword_pir_catalogue::to_registry_expr(&expr).unwrap();
    let wf = why_not(&r, ConstructionKind::Linear, "frodo", &expr, M, 50).unwrap();
    assert_eq!(
        recipe_of(
            &wf,
            "anylane{eta=4,l0=4,rho=target_load(0.99,0.0025,8)}(ribbon{beta=128,f=64})"
        )
        .as_deref(),
        Some("lanepir-f")
    );
    assert_eq!(
        recipe_of(&wf, "hashlane{lanes=4}(ribbon{beta=128,f=64})").as_deref(),
        Some("hashlane-ribbon-f")
    );
    let spelled: Vec<String> = w
        .suggestions
        .iter()
        .filter_map(|s| match &s.edit {
            Edit::Adapter(e) => Some(e.to_string()),
            _ => None,
        })
        .collect();
    assert!(
        spelled
            .iter()
            .any(|e| e.starts_with("hashlane{lanes=") && e.contains("(ribbon{beta=128")),
        "hashlane(ribbon) is suggested: {spelled:?}"
    );
}

/// Layer 4 of D33: every `ok`, `ok*` and `cond` cell of the matrix builds through `assemble` and round-trips a
/// tiny store; every `no` cell fails with the same code.
#[test]
fn matrix_agrees_with_erased_build() {
    let r = registry();
    let mut bad = Vec::new();
    let (mut valid, mut refused) = (0, 0);
    for row in ROWS {
        for kind in CONSTRUCTIONS {
            for pir in PIRS {
                let (expr, v) = cell(&r, row, kind, pir, M).unwrap();
                if v.cell == Cell::No {
                    refused += 1;
                } else {
                    valid += 1;
                }
                if let Err(e) = agree(&r, kind, pir, &expr, &v) {
                    bad.push(format!("[{}] {e}", construction_id(kind)));
                }
            }
        }
    }
    assert!(
        bad.is_empty(),
        "{} disagreements:\n{}",
        bad.len(),
        bad.join("\n")
    );
    eprintln!(
        "layer 4: {valid} valid cells built and round-tripped, {refused} refused with the matrix code"
    );
    assert!(
        valid >= 40 && refused >= 100,
        "valid {valid}, refused {refused}"
    );
}

fn leaf_params(id: &str) -> ParamMap {
    match id {
        "hashbins" => ParamMap::new().with("mean_load", 16i64),
        "scf" => ParamMap::new().with("sizing", "pow2_load(0.96)"),
        _ => ParamMap::new(),
    }
}

fn compiler_params(id: &str) -> ParamMap {
    match id {
        "wholerows" => ParamMap::new().with("shape", "kpir"),
        "hashlane" => ParamMap::new().with("lanes", 4i64),
        _ => ParamMap::new(),
    }
}

/// Beyond the rows: every leaf under every compiler, so a gap between an entry's declaration and what the erased
/// layer can wrap shows up even where no row names the pair.
#[test]
fn every_leaf_under_every_compiler_agrees_with_the_matrix() {
    let r = registry();
    let mut bad = Vec::new();
    let mut n = 0;
    for leaf in r.adapters() {
        if leaf.meta.maturity == Maturity::InsecureTest || leaf.meta.id == "index" {
            continue;
        }
        for c in r.compilers() {
            let expr =
                keyword_pir_registry::ExprNode::leaf(leaf.meta.id, leaf_params(leaf.meta.id))
                    .wrap(c.meta.id, compiler_params(c.meta.id));
            for kind in CONSTRUCTIONS {
                for pir in PIRS {
                    let Ok(v) = r.evaluate(kind, pir, &expr, M) else {
                        continue;
                    };
                    n += 1;
                    if let Err(e) = agree_or_build(&r, kind, pir, &expr, &v) {
                        bad.push(format!("[{}] {e}", construction_id(kind)));
                    }
                }
            }
        }
    }
    assert!(
        bad.is_empty(),
        "{} disagreements:\n{}",
        bad.len(),
        bad.join("\n")
    );
    eprintln!("{n} leaf x compiler cells agree");
    assert!(n > 200, "only {n} cells");
}

/// The ids written in a row, outermost first.
fn row_ids(row: &str) -> Vec<String> {
    let e = keyword_pir_recipe::expr::parse(row).unwrap();
    let mut ids = Vec::new();
    let mut node = Some(&e);
    while let Some(n) = node {
        ids.push(n.id().to_string());
        node = n.inner();
    }
    ids
}

/// Catalogue ids that no row or column of `matrix.rs` needs, each with its reason. Anything else that the
/// registry knows must appear in `ROWS` (adapters, compilers) or `PIRS` (PIRs). Entries of maturity
/// `InsecureTest` (the mock PIR and the toy adapters of the `mock` feature) are never rows or columns.
const NO_ROW: &[(&str, &str)] = &[
    (
        "index",
        "plan-only baseline of the relative columns, not an adapter that builds",
    ),
    (
        "firstfit",
        "a lane compiler whose cells equal anylane's; no row yet",
    ),
    (
        "single",
        "a lane compiler whose cells equal anylane's; no row yet",
    ),
];
const NO_COLUMN: &[(&str, &str)] = &[
    ("model-sqrt", "plan-only cost model, no Setup"),
    ("model-linear", "plan-only cost model, no Setup"),
];

/// Adding an adapter, a compiler or a PIR to the registry without adding its row or column to
/// `crates/tools/catalogue/src/matrix.rs` leaves it out of `docs/compat-matrix.md` (the generator iterates `ROWS`
/// and `PIRS`). This guard fails with the missing ids instead.
#[test]
fn every_catalogue_entry_has_a_matrix_row_or_column() {
    let r = keyword_pir_catalogue::builtin();
    let in_rows: std::collections::BTreeSet<String> =
        ROWS.iter().flat_map(|row| row_ids(row)).collect();
    // an adapter that is another's lane twin is written with the twin's expression id
    let twins: std::collections::BTreeSet<&str> =
        r.adapters().iter().filter_map(|e| e.lane_twin).collect();
    let mut missing = Vec::new();
    let real = |m: &keyword_pir_registry::EntryMeta| m.maturity != Maturity::InsecureTest;
    for id in r
        .adapters()
        .iter()
        .map(|e| e.meta)
        .chain(r.compilers().iter().map(|e| e.meta))
        .filter(real)
        .map(|m| m.id)
    {
        let excused = NO_ROW.iter().any(|(x, _)| *x == id) || twins.contains(id);
        if !in_rows.contains(id) && !excused {
            missing.push(format!("adapter or compiler `{id}` (add a row to ROWS)"));
        }
    }
    for id in r.pirs().iter().map(|e| e.meta).filter(real).map(|m| m.id) {
        let excused = NO_COLUMN.iter().any(|(x, _)| *x == id);
        if !PIRS.contains(&id) && !excused {
            missing.push(format!("PIR `{id}` (add it to PIRS)"));
        }
    }
    assert!(
        missing.is_empty(),
        "crates/tools/catalogue/src/matrix.rs does not cover the registry (or list the id in the commented exclusions \
         of this test): {}",
        missing.join("; ")
    );
    // an exclusion must name a real entry, so the lists cannot go stale
    for (id, _) in NO_ROW.iter().chain(NO_COLUMN) {
        let known = r.adapters().iter().any(|e| e.meta.id == *id)
            || r.compilers().iter().any(|e| e.meta.id == *id)
            || r.pirs().iter().any(|e| e.meta.id == *id);
        assert!(known, "stale exclusion `{id}`");
    }
}

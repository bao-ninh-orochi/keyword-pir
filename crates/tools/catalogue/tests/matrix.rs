//! The compatibility matrix on the real catalogue: the codes of `07` section 1.4, the zoo, and layer 4 of D33
//! (`matrix_agrees_with_erased_build`).
mod common;
use common::*;
use keyword_pir_catalogue::matrix::{
    CONSTRUCTIONS, PIRS, ROWS, cell, construction_id, resolve_row,
};
use keyword_pir_catalogue::to_registry_expr;
use keyword_pir_core::ConstructionKind;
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

/// The cells `07` section 1.4 prints, with its codes. `interleave(ribbon{beta=32})` is `beta=64` here (the plain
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
        ("scf{sizing=pow2_load(0.96)}", Generic, "frodo", "ok*"),
        (
            "scf{sizing=pow2_load(0.96)}",
            Partite,
            "frodo",
            "ok (risepir-f)",
        ),
        (
            "scf{sizing=pow2_load(0.96)}",
            Partite,
            "simple",
            "ok (risepir-s)",
        ),
        (
            "scf{sizing=pow2_load(0.96)}",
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
            "hashbins{mean_load=256}",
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
    assert_eq!(v.code.map(|c| c.as_str()), Some("E-ALIGN"));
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
                keyword_pir_registry::AdapterExpr::leaf(leaf.meta.id, leaf_params(leaf.meta.id))
                    .wrap(c.meta.id, compiler_params(c.meta.id));
            for kind in CONSTRUCTIONS {
                for pir in PIRS {
                    let Ok(v) = r.evaluate(kind, pir, &expr, M) else {
                        continue;
                    };
                    n += 1;
                    if let Err(e) = agree(&r, kind, pir, &expr, &v) {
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

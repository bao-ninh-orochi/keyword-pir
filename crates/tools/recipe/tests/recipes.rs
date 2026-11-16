//! Every `recipes/*.toml` parses, expands and resolves; ids, overrides, hashing, seeds.
mod common;
use common::*;
use keyword_pir_recipe::recipe::{Sweep, parse_master_seed};
use keyword_pir_recipe::{Construction, DeltaTarget, PirKind, Recipe, VariantId};
use std::collections::BTreeSet;

/// 43 keyword variants of the paper zoo (S9 (d)), the dev and tiny smoke recipes, the sweeps.
fn expected_variants() -> Vec<&'static str> {
    vec![
        // Table II / P-STEPS: 2 x 2 x {s, f}
        "kpir-kvs-s@256,d3",
        "kpir-kvs-s@256,d4",
        "kpir-kvs-s@1024,d3",
        "kpir-kvs-s@1024,d4",
        "kpir-kvs-f@256,d3",
        "kpir-kvs-f@256,d4",
        "kpir-kvs-f@1024,d3",
        "kpir-kvs-f@1024,d4",
        "ibff-s@256,d3",
        "ibff-s@256,d4",
        "ibff-s@1024,d3",
        "ibff-s@1024,d4",
        "ibff-f@256,d3",
        "ibff-f@256,d4",
        "ibff-f@1024,d3",
        "ibff-f@1024,d4",
        // D113: ibff-hom-f and chalamet-layout-f gain @1024 for the AWS run
        "ibff-hom-f@256,d3",
        "ibff-hom-f@1024,d3",
        "ibff-hom-s@256,d3",
        "chalamet-layout-f@256",
        "chalamet-layout-f@1024",
        "chalamet-f@256",
        "chalamet-f@1024",
        "kpir-index-s@256",
        "kpir-index-s@1024",
        "risepir-s@256",
        "risepir-s@1024",
        "risepir-f@256",
        "risepir-f@1024",
        "lanepir-s@256",
        "lanepir-s@1024",
        "lanepir-f@256",
        "lanepir-f@1024",
        "hashlane-ribbon-s@256",
        "hashlane-ribbon-f@256",
        "kpir-hash-s@256",
        "kpir-hash-s@1024",
        "kpir-hash-f@256",
        "kpir-hash-f@1024",
        "liang-mphf-s@256",
        "liang-mphf-s@1024",
        "liang-mphf-f@256",
        "liang-mphf-f@1024",
        // smoke
        "dev-s@32",
        "dev-f@32",
        "tiny-generic@32",
        "tiny-partite@32",
        "tiny-hom@32",
        "tiny-linear@32",
        // sweeps: one variant, the base id
        "expansion-figure",
        "setup-times",
        "appb-servable",
        "costs-table1",
    ]
}

#[test]
fn every_recipe_file_parses_expands_and_resolves() {
    let rs = all_recipes();
    assert_eq!(rs.len(), 29);
    for r in &rs {
        assert!(!r.variants().is_empty());
        for v in r.variants() {
            let x = r.resolve(v).unwrap_or_else(|e| panic!("{v}: {e}"));
            assert!(x.hash().as_str().starts_with("sha256:") && x.hash().as_str().len() == 7 + 64);
            assert_eq!(x.variant, *v);
            assert!(x.holes().is_empty(), "{v} has holes");
        }
    }
}

#[test]
fn variant_id_set_equals_the_expected_list() {
    let got: BTreeSet<String> = all_recipes()
        .iter()
        .flat_map(|r| {
            r.variants()
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
        })
        .collect();
    let want: BTreeSet<String> = expected_variants().into_iter().map(String::from).collect();
    assert_eq!(got, want);
    let n_zoo = want
        .iter()
        .filter(|v| !v.starts_with("dev-") && !v.starts_with("tiny-") && v.contains('@'))
        .count();
    assert_eq!(n_zoo, 43);
}

#[test]
fn variant_ids_follow_d65() {
    for r in all_recipes() {
        for v in r.variants() {
            let s = v.to_string();
            assert_eq!(s.parse::<VariantId>().unwrap(), *v);
            assert_eq!(VariantId::from_csv(&v.to_csv()).unwrap(), *v);
            assert!(!v.to_csv().contains(','));
        }
    }
    let v: VariantId = "kpir-kvs-f@1024,d4".parse().unwrap();
    assert_eq!(
        (v.value_bytes, v.arity, v.pin_key().as_deref()),
        (Some(1024), Some(4), Some("1024,d4"))
    );
    assert_eq!(v.to_csv(), "kpir-kvs-f@1024;d4");
    assert!("Kpir@256".parse::<VariantId>().is_err());
    assert!("a@256,3".parse::<VariantId>().is_err());
    assert!("a@".parse::<VariantId>().is_err());
}

#[test]
fn bare_base_id_means_the_default_variant() {
    let r = recipe("kpir-kvs-f");
    assert_eq!(
        r.find_variant("kpir-kvs-f").unwrap().to_string(),
        "kpir-kvs-f@256,d3"
    );
    assert_eq!(
        r.find_variant("kpir-kvs-f@1024,d4").unwrap().to_string(),
        "kpir-kvs-f@1024,d4"
    );
    assert!(r.find_variant("kpir-kvs-f@256").is_err());
    assert!(r.find_variant("ibff-f@256,d3").is_err());
    assert_eq!(
        recipe("setup-times")
            .find_variant("setup-times")
            .unwrap()
            .to_string(),
        "setup-times"
    );
}

/// `delta_target = -40` on exactly the 13 recipes of the AWS run (D119), none elsewhere. (`kappa` is a required
/// field, so parsing already makes it explicit; `the_aws_recipes_carry_their_per_variant_kappa` checks the values.)
#[test]
fn delta_target_on_the_aws_recipes_and_kappa_is_explicit() {
    for r in all_recipes() {
        let run = PINNED_RECIPES.contains(&r.base_id());
        for v in r.variants() {
            let x = r.resolve(v).unwrap();
            assert_eq!(x.checks.delta_target == DeltaTarget::Log2(-40), run, "{v}");
            if run {
                assert!(x.tags.iter().any(|t| t == "paper" || t == "f1"), "{v}");
            } else {
                assert_eq!(x.checks.delta_target, DeltaTarget::None, "{v}");
            }
        }
    }
}

/// D118: the per-variant `kappa` of the AWS run (the largest value with `delta_PIR <= 2^-41`): 10 for
/// `risepir-f` and `lanepir-f`, 11 at 256 B and 10 at 1024 B for `kpir-hash-f` (two keys in one override),
/// 9 for every other recipe of the run.
#[test]
fn the_aws_recipes_carry_their_per_variant_kappa() {
    for r in all_recipes() {
        if !PINNED_RECIPES.contains(&r.base_id()) {
            continue;
        }
        for v in r.variants() {
            let x = r.resolve(v).unwrap();
            let want = match (r.base_id(), v.value_bytes) {
                ("risepir-f" | "lanepir-f", _) | ("kpir-hash-f", Some(1024)) => 10,
                ("kpir-hash-f", _) => 11,
                _ => 9,
            };
            assert_eq!(x.pir.as_ref().map(|p| p.kappa), Some(want), "{v}");
        }
    }
    let hash = recipe("kpir-hash-f");
    let x = hash.resolve(&"kpir-hash-f@1024".parse().unwrap()).unwrap();
    assert_eq!(
        x.canonical_expr().as_deref(),
        Some("hashbins{mean_load=33,f=64}")
    );
}

/// The pin keys the bench writes (`PIN_KEYS` of `keyword-pir-bench`).
const PIN_KEYS: [&str; 5] = ["n_cells", "rho", "lanes", "map_bytes", "expansion"];

/// The recipes whose paper-scale pins were written for the AWS run (D115).
const PINNED_RECIPES: [&str; 13] = [
    "ibff-s",
    "ibff-f",
    "ibff-hom-f",
    "kpir-kvs-s",
    "kpir-kvs-f",
    "kpir-hash-s",
    "kpir-hash-f",
    "risepir-s",
    "risepir-f",
    "chalamet-layout-f",
    "kpir-index-s",
    "lanepir-s",
    "lanepir-f",
];

#[test]
fn every_pins_table_holds_only_pin_keys_and_the_aws_recipes_are_pinned() {
    for r in all_recipes() {
        let pinned = PINNED_RECIPES.contains(&r.base_id());
        for v in r.variants() {
            let p = r.pins(v);
            if let Some(p) = p {
                assert!(
                    p.keys().all(|k| PIN_KEYS.contains(&k.as_str())),
                    "{v}: unknown pin key in {:?}",
                    p.keys().collect::<Vec<_>>()
                );
            }
            if pinned {
                let p = p.unwrap_or_else(|| panic!("{v}: no [expect] block"));
                assert!(p.contains_key("n_cells"), "{v} is not pinned");
            }
        }
    }
}

#[test]
fn kpir_index_s_has_kappa_9_at_both_sizes() {
    // D111: the CANS-era override to kappa = 8 at 1 kB is gone.
    let r = recipe("kpir-index-s");
    let at = |s: &str| r.resolve(r.find_variant(s).unwrap()).unwrap();
    assert_eq!(at("kpir-index-s@256").pir.unwrap().kappa, 9);
    assert_eq!(at("kpir-index-s@1024").pir.unwrap().kappa, 9);
    assert_eq!(
        at("kpir-index-s@256").canonical_expr().unwrap(),
        "wholerows{shape=kpir,slack=1}(pla{eps=4,f=64})"
    );
}

#[test]
fn canonical_expressions_and_auto_per_flavor() {
    let expr = |b: &str| {
        recipe(b)
            .resolve_default()
            .unwrap()
            .canonical_expr()
            .unwrap()
    };
    assert_eq!(expr("kpir-kvs-f"), "bff{arity=3,f=64}");
    assert_eq!(expr("ibff-s"), "interleave(bff{arity=3,f=64})");
    assert_eq!(expr("chalamet-f"), "onelane(bff{arity=3,f=32})");
    assert_eq!(expr("chalamet-layout-f"), "onelane(bff{arity=3,f=64})");
    assert_eq!(
        expr("lanepir-s"),
        "anylane{eta=4,l0=0,rho=fit_square(0.99)}(ribbon{beta=128,f=64})"
    );
    assert_eq!(
        expr("lanepir-f"),
        "anylane{eta=4,l0=4,rho=target_load(0.99,0.0025,8)}(ribbon{beta=128,f=64})"
    );
    assert_eq!(
        expr("risepir-f"),
        "scf{arity=2,bucket=4,sizing=pow2_load(0.96),f=64}"
    );
    assert_eq!(
        expr("hashlane-ribbon-s"),
        "hashlane{lanes=66}(ribbon{beta=128,f=64})"
    );
    assert_eq!(expr("kpir-hash-s"), "hashbins{mean_load=65,f=64}");
    // D112: Hao's sqrt(m w) bins give mean_load 65 at 256 B and 33 at 1 kB
    for b in ["kpir-hash-s", "kpir-hash-f"] {
        let r = recipe(b);
        let at = |s: &str| r.resolve(r.find_variant(s).unwrap()).unwrap();
        assert_eq!(
            at(&format!("{b}@256")).canonical_expr().unwrap(),
            "hashbins{mean_load=65,f=64}"
        );
        assert_eq!(
            at(&format!("{b}@1024")).canonical_expr().unwrap(),
            "hashbins{mean_load=33,f=64}"
        );
    }
    assert_eq!(expr("liang-mphf-f"), "mphf{algo=phast,f=64}");
    // arity substituted per variant
    let r = recipe("ibff-f");
    let x = r
        .resolve(r.find_variant("ibff-f@1024,d4").unwrap())
        .unwrap();
    assert_eq!(x.canonical_expr().unwrap(), "interleave(bff{arity=4,f=64})");
}

#[test]
fn resolved_fields() {
    let x = recipe("lanepir-f").resolve_default().unwrap();
    assert_eq!(x.construction, Some(Construction::Linear));
    let p = x.pir.unwrap();
    assert_eq!((p.kind, p.kappa, p.n), (PirKind::Frodo, 10, Some(1566)));
    assert_eq!((x.store.m, x.store.value_bytes), (1_000_000, Some(256)));
    assert_eq!((x.checks.present, x.checks.absent), (16, 16));
    let h = recipe("ibff-hom-s").resolve_default().unwrap();
    assert_eq!(h.expect_failure.as_deref(), Some("E-ALIGN"));
    assert!(
        recipe("tiny-linear")
            .resolve_default()
            .unwrap()
            .pir
            .unwrap()
            .kind
            == PirKind::Mock
    );
}

#[test]
fn sweeps_carry_their_driver_tables() {
    let drv = |b: &str| recipe(b).resolve_default().unwrap().sweep.expect("sweep");
    match drv("expansion-figure") {
        Sweep::Expand(s) => {
            assert_eq!(s.lanes, vec![1, 2, 4, 8, 16, 33, 66, 128]);
            assert_eq!(s.single_lanes, vec![1]);
            assert!((s.gate_band - 0.005).abs() < 1e-12);
        }
        o => panic!("{o:?}"),
    }
    assert!(matches!(drv("setup-times"), Sweep::Setup(s) if s.trials == 3));
    assert!(matches!(drv("appb-servable"), Sweep::Appb(s) if s.lanes == vec![69]));
    assert!(matches!(drv("costs-table1"), Sweep::Plan(s) if s.rows.len() == 7));
    assert!(
        recipe("lanepir-s")
            .resolve_default()
            .unwrap()
            .sweep
            .is_none()
    );
}

#[test]
fn recipe_hash_ignores_whitespace_and_comments_but_not_parameters() {
    let base = minimal("");
    let h = |t: &str| {
        let r = Recipe::parse(t).unwrap();
        r.resolve(r.find_variant("t-one@1024,d4").unwrap())
            .unwrap()
            .hash()
    };
    let h0 = h(&base);
    // comments, blank lines, key order, spacing, underscores in numbers
    let noisy = base
        .replace("[pir]", "# a comment\n\n[pir]   # trailing")
        .replace("kappa = 9", "kappa    =    9   # why")
        .replace("1_000_000", "1000000")
        .replace(
            "[profile]\nname = \"reference\"",
            "[profile]\n\nname=\"reference\"",
        );
    assert_eq!(h(&noisy), h0);
    // title, tags and paper text are not part of what is built
    assert_eq!(
        h(&base.replace("title = \"T\"", "title = \"Other title\"")),
        h0
    );
    // pins are not part of the hash
    assert_eq!(h(&minimal("[expect.\"1024,d4\"]\nrho = 5\n")), h0);
    // parameters are
    for changed in [
        base.replace("kappa = 9", "kappa = 8"),
        base.replace("m = 1_000_000", "m = 999_999"),
        base.replace("f=64", "f=32"),
        base.replace("label:keyword-pir/t-one", "label:keyword-pir/other"),
        base.replace("id = \"frodo\"", "id = \"simple\""),
        base.replace("delta_target = \"none\"", "delta_target = -40"),
        base.replace("present = 16", "present = 15"),
    ] {
        assert_ne!(h(&changed), h0);
    }
    // an explicit default equals the omitted one
    assert_eq!(h(&base.replace("kappa = 9", "kappa = 9\nn = \"auto\"")), h0);
    assert_eq!(h(&base.replace("kappa = 9", "kappa = 9\nn = 1566")), h0);
    assert_ne!(h(&base.replace("kappa = 9", "kappa = 9\nn = 1500")), h0);
    // variants of one recipe hash differently
    let r = Recipe::parse(&base).unwrap();
    let hs: BTreeSet<String> = r
        .variants()
        .iter()
        .map(|v| r.resolve(v).unwrap().hash().to_string())
        .collect();
    assert_eq!(hs.len(), 4);
}

#[test]
fn recipe_hash_of_the_files_is_unique_per_variant() {
    let mut seen = BTreeSet::new();
    for r in all_recipes() {
        for v in r.variants() {
            assert!(seen.insert(r.resolve(v).unwrap().hash().to_string()), "{v}");
        }
    }
}

#[test]
fn dev_scale_override_changes_only_m() {
    let x = recipe("lanepir-s").resolve_default().unwrap();
    let d = x.with_store_m(8192).unwrap();
    assert_eq!(d.store.m, 8192);
    assert!(x.is_paper_scale() && !d.is_paper_scale());
    assert_ne!(d.hash(), x.hash());
    assert_eq!(d.canonical_expr(), x.canonical_expr());
    assert_eq!(
        (d.pir.clone(), d.checks, d.seed.clone(), d.variant.clone()),
        (x.pir.clone(), x.checks, x.seed.clone(), x.variant.clone())
    );
    assert_eq!(d.with_store_m(1_000_000).unwrap().hash(), x.hash());
    assert!(x.with_store_m(0).is_err());
}

#[test]
fn value_errors_keep_their_texts() {
    use keyword_pir_recipe::{Construction, ShapePolicy, ValueError};
    assert_eq!(
        "bogus".parse::<Construction>(),
        Err(ValueError::Construction {
            found: "bogus".into()
        })
    );
    assert_eq!(
        "lanes(0)".parse::<ShapePolicy>().unwrap_err().to_string(),
        "shape must be one_per_row, square, lanes(L) or auto, not `lanes(0)`"
    );
    assert_eq!(parse_master_seed("label:"), Err(ValueError::SeedLabelEmpty));
    assert_eq!(
        parse_master_seed("0x12").unwrap_err().to_string(),
        "a hex seed is 0x followed by 64 hex digits (32 bytes)"
    );
    assert_eq!(
        parse_master_seed("plain").unwrap_err().to_string(),
        "seeds.master must be `label:<text>` or `0x` + 64 hex digits"
    );
}

#[test]
fn master_seeds() {
    let a = parse_master_seed("label:keyword-pir/lanepir-s").unwrap();
    assert_eq!(a, parse_master_seed("label:keyword-pir/lanepir-s").unwrap());
    assert_ne!(a, parse_master_seed("label:keyword-pir/lanepir-f").unwrap());
    let hex = format!("0x{}", "ab".repeat(32));
    assert_eq!(parse_master_seed(&hex).unwrap().as_bytes(), &[0xab; 32]);
    for bad in [
        "",
        "label:",
        "0x12",
        &format!("0x{}", "zz".repeat(32)),
        "plain",
        &format!("0X{}", "ab".repeat(32)),
    ] {
        assert!(parse_master_seed(bad).is_err(), "{bad}");
    }
    let r = recipe("lanepir-s").resolve_default().unwrap();
    assert_eq!(r.seed, a);
    assert_eq!(r.seed_source, "label:keyword-pir/lanepir-s");
}

#[test]
fn file_name_must_equal_the_id() {
    assert!(Recipe::parse_named("other", &minimal("")).is_err());
    assert!(Recipe::parse_named("t-one", &minimal("")).is_ok());
}

#[test]
fn schema_rejections() {
    let base = minimal("");
    let bad = |t: String| assert!(Recipe::parse(&t).is_err(), "{t}");
    bad(base.replace("keyword-pir/recipe/v1", "keyword-pir/recipe/v2"));
    bad(base.replace("kappa = 9", "kappa = 17"));
    bad(base.replace("kappa = 9", "kappa = 0"));
    bad(base.replace("kappa = 9", "kappa = \"auto\""));
    bad(base.replace("construction = \"generic\"", "construction = \"gen\""));
    bad(base.replace("tables = []", "tables = [\"I\"]"));
    bad(base.replace("id = \"frodo\"", "id = \"sparse\""));
    bad(base.replace("m = 1_000_000", "m = 0"));
    // F-TOOLB-01: a key-value file workload is not implemented, so it is refused
    let file = base.replace(
        "workload = \"synthetic\"",
        "workload = { file = \"kv.bin\" }",
    );
    let e = Recipe::parse(&file).unwrap_err().to_string();
    assert!(e.contains("not supported"), "{e}");
    bad(base.replace("workload = \"synthetic\"", "workload = \"kv.bin\""));
    // F-TOOLB-09: ranges of the PIR parameters, the correctness target, the value sizes
    bad(base.replace("kappa = 9", "kappa = 9\nn = 70000"));
    bad(base.replace("kappa = 9", "kappa = 9\nn = 8193"));
    assert!(Recipe::parse(&base.replace("kappa = 9", "kappa = 9\nn = 8192")).is_ok());
    bad(base.replace("delta_target = \"none\"", "delta_target = 5"));
    bad(base.replace("delta_target = \"none\"", "delta_target = 0"));
    assert!(Recipe::parse(&base.replace("delta_target = \"none\"", "delta_target = -1")).is_ok());
    bad(base.replace("value_bytes = [256, 1024]", "value_bytes = [0]"));
    bad(base.replace("value_bytes = [256, 1024]", "value_bytes = [0, 256]"));
    bad(base.replace("name = \"reference\"", "name = \"turbo\""));
    bad(base.replace("delta_target = \"none\"", "delta_target = \"maybe\""));
    bad(base.replace("present = 16\n", ""));
    bad(base.replace("[pir]\nid", "[pir]\nunknown_field = 1\nid"));
    bad(base.replace("arity = [3, 4]\n", "")); // ${arity} without the axis
    bad(base.replace("${arity}", "3")); // axis without ${arity}
    bad(base.replace("value_bytes = [256, 1024]", "value_bytes = [256, 256]"));
    bad(base.replace("value_bytes = [256, 1024]", "value_bytes = []"));
    bad(base.replace(
        "expr = \"bff{arity=${arity},f=64}\"",
        "expr = \"bff{arity=${nope},f=64}\"",
    ));
    bad(base.replace("bff{arity=${arity},f=64}", "bff{arity=${arity},eta=4}"));
    bad(format!("{base}[expect.\"512,d3\"]\n")); // pin for a variant that does not exist
    bad(format!("{base}[expect.\"abc\"]\n"));
    bad(format!("{base}[expect.\"256,d3\"]\nrho = [1, 2]\n"));
    bad(format!(
        "{base}[[variants.override]]\nwhen = {{ value_bytes = 7 }}\nset = {{ \"pir.kappa\" = 8 }}\n"
    ));
    bad(format!(
        "{base}[[variants.override]]\nwhen = {{ colour = 1 }}\nset = {{ \"pir.kappa\" = 8 }}\n"
    ));
    // an override that breaks a field fails when the variant is resolved at parse time
    bad(format!(
        "{base}[[variants.override]]\nwhen = {{ value_bytes = 1024 }}\nset = {{ \"pir.kappa\" = 99 }}\n"
    ));
    bad(format!(
        "{base}[[variants.override]]\nwhen = {{ value_bytes = 1024 }}\nset = {{ \"nosuch.kappa\" = 8 }}\n"
    ));
    bad(format!(
        "{base}[[variants.override]]\nwhen = {{ value_bytes = 1024 }}\nset = {{ \"pir.bogus\" = 8 }}\n"
    ));
}

/// F-TOOLB-22/-19: unknown keys are rejected in every table, the inline workload table included, and the
/// untagged fields name themselves in their errors.
#[test]
fn unknown_keys_are_rejected_in_every_table_and_field_errors_name_the_field() {
    let base = minimal("");
    let err = |t: String| Recipe::parse(&t).unwrap_err().to_string();
    for (from, to, what) in [
        ("[recipe]\n", "[recipe]\nextra = 1\n", "recipe"),
        ("[adapter]\n", "[adapter]\nextra = 1\n", "adapter"),
        ("[store]\n", "[store]\nextra = 1\n", "store"),
        ("[seeds]\n", "[seeds]\nextra = 1\n", "seeds"),
        ("[profile]\n", "[profile]\nextra = 1\n", "profile"),
        ("[checks]\n", "[checks]\nextra = 1\n", "checks"),
        ("[variants]\n", "[variants]\nextra = 1\n", "variants"),
    ] {
        let e = err(base.replace(from, to));
        assert!(e.contains("extra"), "[{what}]: {e}");
    }
    // the inline workload table
    let w =
        |inline: &str| base.replace("workload = \"synthetic\"", &format!("workload = {inline}"));
    let e = err(w("{ file = \"x\", extra = 1 }"));
    assert!(e.contains("store.workload") && e.contains("extra"), "{e}");
    let e = err(w("{ file = \"x\", format = \"csv\" }"));
    assert!(e.contains("format"), "{e}");
    let e = err(w("{ extra = 1 }"));
    assert!(e.contains("extra"), "{e}");
    let e = err(w("{}"));
    assert!(e.contains("needs `file`"), "{e}");
    let e = err(w("{ file = 3 }"));
    assert!(e.contains("store.workload.file must be a string"), "{e}");
    let e = err(w("7"));
    assert!(e.contains("store.workload") && e.contains("integer"), "{e}");
    // the one accepted table form is still refused as a file workload
    let e = err(w("{ file = \"x\" }"));
    assert!(e.contains("not supported"), "{e}");
    // wrong types of delta_target and n name the field and the type, not an untagged enum
    for (text, field, found) in [
        (
            base.replace("delta_target = \"none\"", "delta_target = -40.0"),
            "checks.delta_target",
            "float",
        ),
        (
            base.replace("delta_target = \"none\"", "delta_target = true"),
            "checks.delta_target",
            "boolean",
        ),
        (
            base.replace("kappa = 9", "kappa = 9\nn = 1566.0"),
            "pir.n",
            "float",
        ),
        (
            base.replace("kappa = 9", "kappa = 9\nn = [1]"),
            "pir.n",
            "array",
        ),
    ] {
        let e = err(text);
        assert!(e.contains(field) && e.contains(found), "{e}");
        assert!(!e.contains("untagged"), "{e}");
    }
    let e = err(base.replace("kappa = 9", "kappa = 9\nn = -5"));
    assert!(e.contains("pir.n must be in 1..=8192"), "{e}");
    let e = err(base.replace("delta_target = \"none\"", "delta_target = -99999999999"));
    assert!(e.contains("out of range"), "{e}");
    // sweep tables
    let sweep = |driver: &str, extra: &str| {
        format!(
            "schema = \"keyword-pir/recipe/v1\"\n[recipe]\nid = \"t-sweep\"\ntitle = \"T\"\nkind = \"sweep\"\ntables = []\npaper = \"none\"\ntags = []\n[store]\nm = 1000\nworkload = \"synthetic\"\n[seeds]\nmaster = \"label:t\"\n[checks]\ndelta_target = \"none\"\n[sweep]\ndriver = \"{driver}\"\n{extra}"
        )
    };
    let ok = sweep(
        "appb",
        "lanes = [69]\nseeds = [1]\nlayout = \"row-major\"\ncount = \"probes_share_a_lane\"\n",
    );
    assert!(Recipe::parse(&ok).is_ok());
    let e = err(format!("{ok}extra = 1\n"));
    assert!(e.contains("extra"), "{e}");
}

/// F-TOOLB-30: a hex seed hashes the same in either case; an empty `when` or an undeclared axis is named.
#[test]
fn recipe_nits_seed_case_when_and_axis() {
    let hex = "ab12".repeat(16);
    let with_seed = |s: &str| minimal("").replace("label:keyword-pir/t-one", s);
    let lower = Recipe::parse(&with_seed(&format!("0x{hex}"))).unwrap();
    let upper = Recipe::parse(&with_seed(&format!("0x{}", hex.to_uppercase()))).unwrap();
    let (l, u) = (
        lower.resolve_default().unwrap(),
        upper.resolve_default().unwrap(),
    );
    assert_eq!(l.seed, u.seed);
    assert_eq!(l.hash(), u.hash());
    assert_eq!(u.seed_source, format!("0x{hex}"));
    // an empty `when` would match every variant
    let base = minimal("");
    let e = Recipe::parse(&format!(
        "{base}[[variants.override]]\nwhen = {{}}\nset = {{ \"pir.kappa\" = 8 }}\n"
    ))
    .unwrap_err()
    .to_string();
    assert!(e.contains("empty table would match every variant"), "{e}");
    // an axis the recipe does not declare is named as such, not as a bad value
    let no_arity = base
        .replace("arity = [3, 4]\n", "")
        .replace("bff{{arity=${arity},f=64}}", "bff{f=64}")
        .replace("bff{arity=${arity},f=64}", "bff{f=64}");
    assert!(Recipe::parse(&no_arity).is_ok(), "{no_arity}");
    let e = Recipe::parse(&format!(
        "{no_arity}[[variants.override]]\nwhen = {{ arity = 4 }}\nset = {{ \"pir.kappa\" = 8 }}\n"
    ))
    .unwrap_err()
    .to_string();
    assert!(e.contains("`arity` is not an axis of this recipe"), "{e}");
}

/// F-TOOLB-16: the bench's default selection is the `paper` tag; the non-sweep recipes that carry it are exactly
/// the 13 schemes of the final paper's Table II (the AWS run set), and no other recipe claims to be a paper row.
#[test]
fn the_paper_tag_marks_exactly_the_thirteen_schemes_of_the_final_table() {
    let mut tagged: Vec<String> = Vec::new();
    for r in all_recipes() {
        let x = r.resolve_default().unwrap();
        if x.sweep.is_none() && x.tags.iter().any(|t| t == "paper") {
            tagged.push(r.base_id().to_string());
        }
    }
    let mut want: Vec<String> = PINNED_RECIPES.iter().map(ToString::to_string).collect();
    tagged.sort();
    want.sort();
    assert_eq!(tagged, want);
    for r in all_recipes() {
        let x = r.resolve_default().unwrap();
        if x.paper.starts_with("not a row of the final paper") {
            assert!(!x.tags.iter().any(|t| t == "paper"), "{}", x.variant);
        }
    }
}

#[test]
fn sweep_counts_must_be_positive() {
    let text = |name: &str| {
        recipe_texts()
            .into_iter()
            .find(|(s, _)| s == name)
            .unwrap()
            .1
    };
    let setup = text("setup-times");
    assert!(Recipe::parse(&setup).is_ok());
    assert!(Recipe::parse(&setup.replace("trials = 3", "trials = 0")).is_err());
    assert!(
        Recipe::parse(&setup.replace("value_bytes = [256, 1024]", "value_bytes = [0]")).is_err()
    );
    let expand = text("expansion-figure");
    assert!(Recipe::parse(&expand).is_ok());
    assert!(Recipe::parse(&expand.replace("jobs = 8", "jobs = 0")).is_err());
    let plan = text("costs-table1");
    assert!(Recipe::parse(&plan.replace("value_bytes = [256]", "value_bytes = [0]")).is_err());
}

/// R3: the hash of every shipped variant is published provenance (`results/aws-20261011`); a change of what is
/// hashed, of the canonical text or of a recipe file moves it. Regenerate the file only for a deliberate,
/// announced change of a recipe.
#[test]
fn shipped_recipe_hashes_are_frozen() {
    let mut got = String::new();
    for r in all_recipes() {
        for v in r.variants() {
            got.push_str(&format!("{v} {}\n", r.resolve(v).unwrap().hash()));
        }
    }
    assert_eq!(got, include_str!("frozen_hashes.txt"));
}

#[test]
fn the_hash_follows_every_public_field() {
    let x = recipe("lanepir-s").resolve_default().unwrap();
    let mut y = x.clone();
    y.store.m = 5;
    assert_eq!(y.hash(), x.with_store_m(5).unwrap().hash());
    assert_ne!(y.hash(), x.hash());
    let mut z = x.clone();
    z.store.value_bytes = Some(1024);
    assert_ne!(z.hash(), x.hash());
    z.store.value_bytes = x.store.value_bytes;
    assert_eq!(z.hash(), x.hash());
    let mut k = x.clone();
    k.pir.as_mut().unwrap().kappa = 8;
    assert_ne!(k.hash(), x.hash());
}

#[test]
fn equal_numbers_give_one_canonical_text_and_one_hash() {
    let resolved = |expr: &str| {
        let t = minimal("")
            .replace("bff{arity=${arity},f=64}", expr)
            .replace("arity = [3, 4]\n", "");
        let r = Recipe::parse(&t).unwrap_or_else(|e| panic!("{expr}: {e}"));
        r.resolve(r.find_variant("t-one@1024").unwrap()).unwrap()
    };
    for (a, b) in [
        (
            "hashbins{mean_load=65,f=64}",
            "hashbins{mean_load=65.0,f=64}",
        ),
        (
            "scf{arity=2,bucket=4,sizing=pow2_load(1),f=64}",
            "scf{arity=2,bucket=4,sizing=pow2_load(1.0),f=64}",
        ),
        (
            "anylane{eta=4,l0=0,rho=fit_square(1)}(ribbon{beta=128,f=64})",
            "anylane{eta=4,l0=0,rho=fit_square(1.0)}(ribbon{beta=128,f=64})",
        ),
    ] {
        let (x, y) = (resolved(a), resolved(b));
        assert_eq!(x.canonical_expr(), y.canonical_expr(), "{a} / {b}");
        assert_eq!(x.hash(), y.hash(), "{a} / {b}");
    }
    // a fractional number keeps its spelling
    assert_eq!(
        resolved("hashbins{mean_load=65.5,f=64}")
            .canonical_expr()
            .unwrap(),
        "hashbins{mean_load=65.5,f=64}"
    );
    // the integer spelling is the canonical one, so the shipped recipes keep their text
    assert_eq!(
        resolved("hashbins{mean_load=65.0,f=64}")
            .canonical_expr()
            .unwrap(),
        "hashbins{mean_load=65,f=64}"
    );
}

#[test]
fn scf_without_sizing_is_rejected_in_a_recipe() {
    let t = minimal("")
        .replace("bff{arity=${arity},f=64}", "scf{arity=4,bucket=1,f=64}")
        .replace("arity = [3, 4]\n", "");
    let t = t.replace("[adapter]", "[adapter]\n# no ${arity} here");
    let e = Recipe::parse(&t).expect_err("sizing");
    assert!(e.to_string().contains("sizing"), "{e}");
    let ok = t.replace("bucket=1,", "bucket=1,sizing=pow2_load(0.96),");
    assert!(Recipe::parse(&ok).is_ok());
}

#[test]
fn exclude_drops_variants_and_overrides_apply_in_order() {
    let t = minimal("").replace(
        "value_bytes = [256, 1024]",
        "value_bytes = [256, 1024]\nexclude = [{ value_bytes = 1024, arity = 4 }, { value_bytes = 256, arity = 3 }]",
    );
    let r = Recipe::parse(&t).unwrap();
    let ids: Vec<String> = r.variants().iter().map(ToString::to_string).collect();
    assert_eq!(ids, ["t-one@256,d4", "t-one@1024,d3"]);
    assert_eq!(r.default_variant().to_string(), "t-one@256,d4");
    assert!(r.resolve(&"t-one@256,d3".parse().unwrap()).is_err());
    let o = format!(
        "{}[[variants.override]]\nwhen = {{ arity = 3 }}\nset = {{ \"pir.kappa\" = 7, \"checks.present\" = 4 }}\n\
         [[variants.override]]\nwhen = {{ value_bytes = 1024 }}\nset = {{ \"pir.kappa\" = 6 }}\n",
        minimal("")
    );
    let r = Recipe::parse(&o).unwrap();
    let k = |s: &str| {
        let x = r.resolve(r.find_variant(s).unwrap()).unwrap();
        (x.pir.unwrap().kappa, x.checks.present)
    };
    assert_eq!(k("t-one@256,d3"), (7, 4));
    assert_eq!(k("t-one@256,d4"), (9, 16));
    assert_eq!(k("t-one@1024,d3"), (6, 4)); // later override wins
    assert_eq!(k("t-one@1024,d4"), (6, 16));
}

#[test]
fn holes_survive_resolution() {
    let t = minimal("").replace("f=64}", "f=?}");
    let r = Recipe::parse(&t).unwrap();
    let x = r.resolve_default().unwrap();
    assert_eq!(x.holes(), vec![("bff".to_string(), "f".to_string())]);
}

//! The catalogue lists every plugin, ids are unique and agree with the recipe grammar, and the flag layers of
//! D33 have teeth: a declaration that lies is caught.
//!
//! Layer 1 (a compile error) is the `compile_fail` doctest of `keyword_pir_catalogue::adapters`. Layers 2 and 3
//! of the real declarations are the generated tests inside the library (`declared_caps_equal_probed_caps`,
//! `build_matches_declared`, the `conformance` modules). Layer 4 is `tests/matrix.rs`. This file adds the
//! negative controls of layers 2 and 3 and the catalogue-wide checks.
use keyword_pir_catalogue::{adapters, builtin, compilers, pirs};
use keyword_pir_core::Caps;
use keyword_pir_registry::{AdapterCaps, Maturity, check, probe_adapter_caps, probe_pir_caps};
use std::collections::BTreeSet;
use std::process::Command;

/// True for a manifest under `crates/adapters/` or `crates/pir/`, unless its crate directory starts with `_`.
/// Directories named `_*` (such as `_template`) hold copyable examples and are never registered.
fn is_plugin_path(manifest_path: &str) -> bool {
    ["/crates/adapters/", "/crates/pir/"].iter().any(|root| {
        manifest_path
            .split_once(root)
            .and_then(|(_, rest)| rest.split('/').next())
            .is_some_and(|dir| !dir.starts_with('_'))
    })
}

#[test]
fn directories_starting_with_an_underscore_are_not_plugins() {
    assert!(is_plugin_path("/r/crates/adapters/bff/Cargo.toml"));
    assert!(is_plugin_path("/r/crates/pir/lwe/Cargo.toml"));
    assert!(!is_plugin_path("/r/crates/adapters/_template/Cargo.toml"));
    assert!(!is_plugin_path("/r/crates/pir/_template/Cargo.toml"));
    assert!(!is_plugin_path("/r/crates/core/core/Cargo.toml"));
}

/// `[package.metadata.keyword-pir] plugin = true` is not on the plugin manifests (they belong to other crates), so
/// the workspace plugins are found by place: every package under `crates/adapters/` or `crates/pir/`, and the
/// compiler crate `keyword-pir-compose`, must be the `crate_name` of some entry.
#[test]
fn catalogue_lists_every_workspace_plugin() {
    let out = Command::new(std::env::var("CARGO").unwrap_or_else(|_| "cargo".into()))
        .args([
            "metadata",
            "--no-deps",
            "--format-version",
            "1",
            "--offline",
        ])
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .expect("run cargo metadata");
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let meta: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    let packages = meta["packages"].as_array().unwrap();
    let r = builtin();
    let mut listed: BTreeSet<&str> = BTreeSet::new();
    for e in r.pirs() {
        listed.insert(e.meta.crate_name);
    }
    for e in r.adapters() {
        listed.insert(e.meta.crate_name);
    }
    for e in r.compilers() {
        listed.insert(e.meta.crate_name);
    }
    let mut plugins = BTreeSet::new();
    for p in packages {
        let name = p["name"].as_str().unwrap();
        let path = p["manifest_path"].as_str().unwrap().replace('\\', "/");
        if is_plugin_path(&path) || name == "keyword-pir-compose" {
            plugins.insert(name.to_string());
        }
    }
    assert!(plugins.len() >= 8, "found only {plugins:?}");
    let missing: Vec<_> = plugins
        .iter()
        .filter(|p| !listed.contains(p.as_str()))
        .collect();
    assert!(
        missing.is_empty(),
        "plugin crates with no catalogue entry: {missing:?}"
    );
    // The other way: an entry names a crate of the workspace (or the testkit / the catalogue itself).
    let known: BTreeSet<&str> = packages
        .iter()
        .map(|p| p["name"].as_str().unwrap())
        .collect();
    for c in &listed {
        assert!(known.contains(c), "an entry names the unknown crate `{c}`");
    }
}

#[test]
fn catalogue_ids_are_unique_and_every_entry_is_documented() {
    let r = builtin();
    let mut ids = BTreeSet::new();
    for id in r
        .adapters()
        .iter()
        .map(|e| e.meta.id)
        .chain(r.compilers().iter().map(|e| e.meta.id))
    {
        assert!(ids.insert(id), "duplicate expression id `{id}`");
    }
    let pirs: BTreeSet<_> = r.pirs().iter().map(|e| e.meta.id).collect();
    assert_eq!(pirs.len(), r.pirs().len());
    assert!(
        pirs.is_superset(
            &["frodo", "simple", "model-sqrt", "model-linear"]
                .into_iter()
                .collect()
        )
    );
    assert_eq!(r.constructions().len(), 4);
    let metas = r
        .pirs()
        .into_iter()
        .map(|e| e.meta)
        .chain(r.adapters().into_iter().map(|e| e.meta))
        .chain(r.compilers().into_iter().map(|e| e.meta))
        .chain(r.constructions().iter().map(|e| e.meta));
    for m in metas {
        assert!(
            !m.summary.is_empty() && !m.name.is_empty(),
            "`{}` lacks a name or summary",
            m.id
        );
    }
}

/// The recipe grammar knows exactly the ids and parameter names of the catalogue (a lane twin and the plan-only
/// and mock entries aside), so a recipe that validates also resolves in the registry.
#[test]
fn the_recipe_grammar_and_the_registry_agree_on_ids_and_parameters() {
    use keyword_pir_recipe::expr::{IdKind, known_ids};
    let r = builtin();
    let names = |specs: &[keyword_pir_registry::ParamSpec]| -> BTreeSet<String> {
        specs.iter().map(|s| s.name.to_string()).collect()
    };
    let mut grammar = BTreeSet::new();
    for def in known_ids() {
        if def.id.starts_with("toy-") && !cfg!(feature = "mock") {
            continue; // the insecure toys are listed only with feature `mock`
        }
        grammar.insert(def.id);
        let want: BTreeSet<String> = def.params.iter().map(|p| p.name.to_string()).collect();
        let got = match def.kind {
            IdKind::LeafAdapter => r.adapter(def.id).map(|e| names(e.params)),
            IdKind::Compiler => r.compiler(def.id).map(|e| names(e.params)),
        };
        let got =
            got.unwrap_or_else(|| panic!("the grammar knows `{}`, the catalogue does not", def.id));
        assert_eq!(got, want, "parameters of `{}`", def.id);
    }
    for e in r.adapters() {
        let plain = e.meta.id == "index" || e.meta.id == "ribbon-lane";
        assert!(
            plain || grammar.contains(e.meta.id),
            "the grammar lacks the adapter `{}`",
            e.meta.id
        );
    }
    for e in r.compilers() {
        assert!(
            grammar.contains(e.meta.id),
            "the grammar lacks the compiler `{}`",
            e.meta.id
        );
    }
    // `ribbon-lane` takes the parameters of the `ribbon` it twins.
    assert_eq!(
        names(r.adapter("ribbon-lane").unwrap().params),
        names(r.adapter("ribbon").unwrap().params)
    );
    assert_eq!(r.adapter("ribbon").unwrap().lane_twin, Some("ribbon-lane"));
    assert_eq!(
        names(r.pir("frodo").unwrap().params),
        ["kappa", "n", "shape"]
            .map(String::from)
            .into_iter()
            .collect::<BTreeSet<_>>()
    );
}

/// Layer 2 has teeth: dropping or adding a flag of a real declaration is reported, in both directions.
#[test]
fn a_lying_declaration_is_caught_by_the_probe() {
    let probed = probe_adapter_caps!(keyword_pir_bff::Bff);
    let honest = adapters::bff_decl::entry().caps;
    check::adapter_caps_agree("bff", honest, probed).expect("the shipped declaration is honest");
    let under = honest.difference(AdapterCaps::MERGEABLE);
    let e = check::adapter_caps_agree("bff", under, probed)
        .unwrap_err()
        .to_string();
    assert!(e.contains("under-claims") && e.contains("mergeable"), "{e}");
    let over = honest.union(AdapterCaps::PARTITE);
    let e = check::adapter_caps_agree("bff", over, probed)
        .unwrap_err()
        .to_string();
    assert!(e.contains("over-claims") && e.contains("partite"), "{e}");

    let probed = probe_pir_caps!(keyword_pir_lwe::LwePir<keyword_pir_lwe::Frodo>);
    assert!(check::pir_caps_agree("frodo", pirs::frodo_decl::entry().caps, probed).is_ok());
    let e = check::pir_caps_agree("frodo", Caps::ADDITIVE, probed)
        .unwrap_err()
        .to_string();
    assert!(e.contains("under-claims"), "{e}");
    let e = check::pir_caps_agree("frodo", Caps::NONE, probed)
        .unwrap_err()
        .to_string();
    assert!(e.contains("under-claims"), "{e}");

    // the functor rule: interleave keeps the decode kinds of the witness; a signature that forgot one is caught
    let sig = compilers::interleave_decl::entry().sig;
    let bff = (
        Some(keyword_pir_registry::AdapterShape::Probe),
        probe_adapter_caps!(keyword_pir_bff::Bff),
    );
    let out = probe_adapter_caps!(keyword_pir_compose::Interleave<keyword_pir_bff::Bff>);
    check::compiler_agrees(
        "interleave",
        &sig,
        bff,
        (Some(keyword_pir_registry::AdapterShape::Probe), out),
    )
    .expect("the shipped signature matches its witness");
    let mut forgetful = sig;
    forgetful.preserves = AdapterCaps::SUM_DECODE;
    let e = check::compiler_agrees(
        "interleave",
        &forgetful,
        bff,
        (Some(keyword_pir_registry::AdapterShape::Probe), out),
    )
    .unwrap_err()
    .to_string();
    assert!(e.contains("functor") || e.contains("preserves"), "{e}");
}

/// Layer 3 has teeth: the capability suites the hooks call reject an adapter that claims `Mergeable` and is not.
#[test]
fn the_conformance_hook_rejects_a_flag_without_behaviour() {
    use keyword_pir_testkit::toys::{BffFlaw, ToyBff};
    use keyword_pir_testkit::{Knobs, Tier, checks};
    let k = Knobs::new("flags", Tier::Tiny);
    assert!(checks::capability::mergeable(&ToyBff::new(3, 32), &k).is_ok());
    let liar = ToyBff::new(3, 32).with_flaw(BffFlaw::LyingMergeable);
    assert!(checks::capability::mergeable(&liar, &k).is_err());
}

#[test]
fn only_the_mock_entries_are_insecure() {
    let r = builtin();
    let insecure: Vec<_> = r
        .pirs()
        .into_iter()
        .map(|e| e.meta)
        .chain(r.adapters().into_iter().map(|e| e.meta))
        .filter(|m| m.maturity == Maturity::InsecureTest)
        .map(|m| m.id)
        .collect();
    if cfg!(feature = "mock") {
        assert_eq!(insecure, ["mock", "toy-bff", "toy-ribbon-lane"]);
    } else {
        assert!(
            insecure.is_empty(),
            "the default build lists only secure entries: {insecure:?}"
        );
    }
}

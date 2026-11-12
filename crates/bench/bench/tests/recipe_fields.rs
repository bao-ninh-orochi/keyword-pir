//! Recipe fields that are hashed but that the bench reads only as constants (F-TOOLB-02): a recipe that says
//! something else is refused, or the shipped value equals the constant, so editing the field cannot silently
//! change only the recipe hash.
use keyword_pir_bench::cli::DEFAULT_TRIALS;
use keyword_pir_bench::error::BenchError;
use keyword_pir_bench::instance::{SELFCHECK_ABSENT, SELFCHECK_PRESENT};
use keyword_pir_bench::run::{check_gate_band, check_recipe_selfcheck};
use keyword_pir_recipe::{Recipe, Sweep};

fn recipes() -> Vec<Recipe> {
    keyword_pir_zoo::load_embedded().unwrap()
}

fn sweep(base: &str) -> Sweep {
    recipes()
        .iter()
        .find(|r| r.base_id() == base)
        .unwrap()
        .resolve_default()
        .unwrap()
        .sweep
        .unwrap()
}

#[test]
fn every_keyword_recipe_states_the_self_check_counts_the_bench_runs() {
    for r in recipes() {
        for v in r.variants() {
            let x = r.resolve(v).unwrap();
            if x.sweep.is_none() {
                check_recipe_selfcheck(&x).unwrap_or_else(|e| panic!("{v}: {e}"));
            }
        }
    }
}

#[test]
fn a_recipe_with_other_check_counts_is_refused() {
    let r = recipes()
        .into_iter()
        .find(|r| r.base_id() == "lanepir-s")
        .unwrap();
    let mut x = r.resolve_default().unwrap();
    assert_eq!(
        (x.checks.present as usize, x.checks.absent as usize),
        (SELFCHECK_PRESENT, SELFCHECK_ABSENT)
    );
    x.checks.present = 15;
    let e = check_recipe_selfcheck(&x).unwrap_err();
    assert!(matches!(e, BenchError::Recipe { .. }), "{e}");
    assert!(e.to_string().contains("15/16"), "{e}");
    x.checks.present = 16;
    x.checks.absent = 8;
    assert!(check_recipe_selfcheck(&x).is_err());
}

#[test]
fn the_gate_band_of_the_recipe_is_the_gate_of_the_report() {
    let Sweep::Expand(mut es) = sweep("expansion-figure") else {
        panic!("expansion-figure is not an expand sweep");
    };
    check_gate_band(&es).unwrap();
    es.gate_band = 0.01;
    let e = check_gate_band(&es).unwrap_err();
    assert!(e.to_string().contains("gate_band"), "{e}");
}

#[test]
fn the_shipped_sweep_fields_equal_what_the_bench_runs() {
    let Sweep::Setup(s) = sweep("setup-times") else {
        panic!("setup-times is not a setup sweep");
    };
    assert_eq!(
        s.trials, DEFAULT_TRIALS,
        "`setup --trials` defaults to this"
    );
    let Sweep::Expand(e) = sweep("expansion-figure") else {
        panic!("expansion-figure is not an expand sweep");
    };
    // the layouts the `expand` subcommand knows: any-lane, hash-lane, and `single` at L = 1 only (D70)
    let mut p = e.policies.clone();
    p.sort();
    assert_eq!(p, ["anylane", "hashlane", "single"]);
    assert_eq!(e.single_lanes, [1]);
}

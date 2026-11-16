//! `expand` and `appb` at tiny scale: well-formed CSVs with the structure the paper's figure and appendix need.
mod support;

use keyword_pir_bench::csv::Kind;
use keyword_pir_bench::run;
use keyword_pir_recipe::result::{self, Bench};
use support::*;

#[test]
fn expand_dev_writes_a_well_formed_expansion_csv() {
    let dir = tempfile::tempdir().unwrap();
    let variants = ["any-lane".to_string(), "hash-lane".to_string()];
    let rows = run::expand_cmd(
        &common(dir.path(), 3_000),
        &run::ExpandKnobs {
            beta: 64,
            eta: None,
            lanes: &[1, 2, 4],
            seeds: Some("1..2"),
            variants: &variants,
            jobs: Some(2),
        },
    )
    .unwrap();
    assert_eq!(rows.len(), 2 * (3 + 2 + 2));
    let (h, data) = read_csv(&dir.path().join("expansion.csv"));
    assert_eq!(h.join(","), result::header(Bench::Expansion));
    assert_eq!(data.len(), rows.len());
    let mut singles = 0;
    for r in &data {
        let policy = col(&h, r, "policy");
        let lanes_req: u32 = col(&h, r, "lanes_requested").parse().unwrap();
        let used: u32 = col(&h, r, "lanes_used").parse().unwrap();
        let e: f64 = col(&h, r, "expansion").parse().unwrap();
        assert!(["any-lane", "hash-lane", "single"].contains(&policy));
        assert!(used <= lanes_req && used >= 1);
        assert!(e > 1.0 && e < 1.5, "{policy} L={lanes_req}: e = {e}");
        assert_eq!(col(&h, r, "table"), "dev");
        assert_eq!(col(&h, r, "setup_mode"), "none");
        assert_eq!(col(&h, r, "m"), "3000");
        assert_eq!(col(&h, r, "beta"), "64");
        assert!(["0", "1"].contains(&col(&h, r, "search_stable")));
        if policy == "single" {
            singles += 1;
            assert_eq!(lanes_req, 1, "D70: single runs only at L = 1");
        }
    }
    assert_eq!(singles, 2, "one per seed");
    // At one lane the three layouts place identically.
    for seed in ["1", "2"] {
        let at_one: Vec<&Vec<String>> = data
            .iter()
            .filter(|r| col(&h, r, "seed") == seed && col(&h, r, "lanes_requested") == "1")
            .collect();
        assert_eq!(at_one.len(), 3);
        assert!(
            at_one
                .iter()
                .all(|r| col(&h, r, "rho") == col(&h, at_one[0], "rho"))
        );
    }
}

#[test]
fn appb_dev_counts_keys_whose_probes_share_a_lane() {
    let dir = tempfile::tempdir().unwrap();
    let rows = run::appb_cmd(&common(dir.path(), 6_000), &[1, 7], Some("1"), None).unwrap();
    assert_eq!(rows.len(), 2);
    let (h, data) = read_csv(&dir.path().join("appb.csv"));
    assert_eq!(h.join(","), Kind::Appb.header());
    assert_eq!(col(&h, &data[0], "lanes"), "1");
    assert_eq!(
        col(&h, &data[0], "same_lane"),
        "6000",
        "one lane serves every key"
    );
    let seven: u64 = col(&h, &data[1], "same_lane").parse().unwrap();
    let expected: f64 = col(&h, &data[1], "expected_same_lane").parse().unwrap();
    assert!(
        (seven as f64 - expected).abs() < 6.0 * expected.sqrt() + 1.0,
        "{seven} vs {expected}"
    );
    assert_eq!(col(&h, &data[1], "arity"), "3");
    assert_eq!(col(&h, &data[1], "m"), "6000");
    assert_eq!(col(&h, &data[1], "table"), "dev");
}

/// A recipes directory whose two sweep recipes are small studies (`m = 3000`), so that "the recipe's own study"
/// can be run end to end. Returns the directory and a `Common` that uses it at the recipe's scale (no `--dev`,
/// no `--m`), as the paper steps do.
fn small_sweeps(dir: &std::path::Path) -> keyword_pir_bench::cli::Common {
    let recipes = dir.join("recipes");
    std::fs::create_dir_all(&recipes).unwrap();
    let edit = |base: &str, edits: &[(&str, &str)]| {
        let mut t = keyword_pir_zoo::embedded_text(base).unwrap().to_string();
        for (from, to) in edits {
            assert!(t.contains(from), "{base}: {from}");
            t = t.replace(from, to);
        }
        std::fs::write(recipes.join(format!("{base}.toml")), t).unwrap();
    };
    edit(
        "expansion-figure",
        &[
            ("m = 1_000_000", "m = 3000"),
            ("lanes = [1, 2, 4, 8, 16, 33, 66, 128]", "lanes = [1, 2]"),
            ("seeds = [1, 2, 3, 4, 5]", "seeds = [1, 2]"),
        ],
    );
    edit(
        "appb-servable",
        &[
            ("m = 1_000_000", "m = 3000"),
            ("lanes = [69]", "lanes = [7]"),
            ("seeds = [1, 2, 3]", "seeds = [1]"),
        ],
    );
    keyword_pir_bench::cli::Common {
        recipes_dir: recipes,
        dev: false,
        m: None,
        ..common(&dir.join("results"), 0)
    }
}

fn tables(rows: &[keyword_pir_bench::csv::RowBuilder]) -> Vec<String> {
    let mut t: Vec<String> = rows
        .iter()
        .map(|r| r.get("table").unwrap().to_string())
        .collect();
    t.sort();
    t.dedup();
    t
}

/// F-BENA-03: a study is tagged `exp` only when every study parameter is the sweep recipe's.
#[test]
fn an_expansion_study_is_exp_only_with_the_recipes_own_parameters() {
    let dir = tempfile::tempdir().unwrap();
    let c = small_sweeps(dir.path());
    let layouts = ["any-lane".to_string(), "hash-lane".to_string()];
    let run = |beta: u32, eta: Option<u32>, lanes: &[u32], seeds: Option<&str>, v: &[String]| {
        let rows = run::expand_cmd(
            &c,
            &run::ExpandKnobs {
                beta,
                eta,
                lanes,
                seeds,
                variants: v,
                jobs: Some(2),
            },
        )
        .unwrap();
        tables(&rows)
    };
    // The default paper invocation (the recipe's grid, window and seeds; the step passes them explicitly).
    assert_eq!(run(128, None, &[], None, &layouts), ["exp"]);
    assert_eq!(run(128, Some(4), &[2, 1], Some("1,2"), &layouts), ["exp"]);
    // Any other study knob is an exploratory run, which used to be written as `exp` (and to replace the figure).
    assert_eq!(run(64, None, &[], None, &layouts), ["dev"], "beta");
    assert_eq!(run(128, Some(8), &[], None, &layouts), ["dev"], "eta");
    assert_eq!(
        run(128, None, &[], Some("1..1"), &layouts),
        ["dev"],
        "seeds"
    );
    assert_eq!(run(128, None, &[1], None, &layouts), ["dev"], "lanes");
    assert_eq!(run(128, None, &[], None, &layouts[..1]), ["dev"], "layouts");
}

#[test]
fn an_appb_count_is_exp_only_with_the_recipes_own_arity_lanes_and_seeds() {
    let dir = tempfile::tempdir().unwrap();
    let c = small_sweeps(dir.path());
    let run = |lanes: &[u32], seeds: Option<&str>, arity: Option<u32>| {
        tables(&run::appb_cmd(&c, lanes, seeds, arity).unwrap())
    };
    assert_eq!(run(&[], None, None), ["exp"]);
    assert_eq!(run(&[7], Some("1"), Some(3)), ["exp"]);
    assert_eq!(run(&[], None, Some(4)), ["dev"], "arity");
    assert_eq!(run(&[], Some("1..2"), None), ["dev"], "seeds");
    assert_eq!(run(&[3], None, None), ["dev"], "lanes");
}

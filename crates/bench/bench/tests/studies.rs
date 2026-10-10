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
        64,
        None,
        &[1, 2, 4],
        Some("1..2"),
        &variants,
        Some(2),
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

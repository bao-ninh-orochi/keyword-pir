---
paper_label: fig:expansion
paper_number: Figure 7 (expansion)
status: statistical
---

# Figure: expansion of the placements

## Statement

The final paper's Figure 7 plots the expansion at which the placement fits `10^6` keys against the number of lanes,
with `beta = 128` and `eta = 4`; its numbers come from an earlier run of the placement alone and are traced in
`docs/bench.md` (they are not a keyword-pir result). The test checks the shape of the curves at the design's
`m = 2^14` point (D94 (3)): at `m = 2^14` keys and `L` lanes, the any-lane placement needs no more cells than the hash-lane placement:
`e_any = rho_any L / m <= e_hash = rho_hash L / m` for `L >= 4`, on every one of five seeds. At `L = 1` there is
no choice, and the two are equal.

## Hypotheses as traits

`LanePlacement<RibbonLanes<u128>>` with `PlacementPolicy::AnyLane { eta = L, l0 = L }` (a window shorter than `l0` never reaches the oldest pre-opened lanes) and
`PlacementPolicy::HashLane { lanes = L }`, `rho` fitted by `RhoPolicy::TargetLoadNoBump { load = 0.95, step = 0.01, max_retries = 30 }` for `L` lanes.

## Proof sketch

Any-lane steers a rejected key to the next lane, so the load is balanced by the server; the hash lane fixes the
lane by a public hash, so the fullest lane (balls into bins, spread about `sqrt(2 (m / L) ln L)`) fixes `rho`. At
`L = 1` both reduce to the single-lane placement.

## Enforced by

`LanePlacement`, `core::lane::{Placer, target_load_no_bump}`.

## Tests

- `fig_expansion.rs::any_lane_needs_no_more_rows_than_hash_lane_for_four_or_more_lanes_small` and
  `the_two_coincide_at_one_lane_small` (`m = 2^12`, `L` in 4, 16, five seeds; part of the default run)
- `fig_expansion.rs::any_lane_needs_no_more_rows_than_hash_lane_for_four_or_more_lanes` and
  `the_two_coincide_at_one_lane` (the design's `m = 2^14` point, `#[ignore]`: about 85 s and 15 s; run once for
  this PR, both passed: the hash lane needs a larger `rho` at `L = 16`, the two coincide at `L = 4` and `L = 1`)
- `fig_expansion.rs::paper_configuration_chosen_lane_is_near_one_and_hashed_lane_is_worse_small` (the paper's
  configuration, `beta = 128`, `eta = 4`, `l0 = 0`, at `m = 2^14`, `L` in 4 and 16, three seeds: the chosen lane keeps
  `e` at most 1.02 and the hashed lane needs at least 0.01 more) and its `#[ignore]` variant
  `paper_configuration_chosen_lane_is_near_one_and_hashed_lane_is_worse` (`m = 2^20`, `L` in 4, 16 and 66, five
  seeds; 136 s in a release build, run once on 2026-11-16, values in `docs/data/fig_expansion.keyword-pir.csv`)

## Scale

The default test uses `m = 2^12`, `L` in {4, 16} and five seeds. The `m = 2^14` point is a pair of `#[ignore]`
variants (about 85 s and 15 s), passed once by hand. The paper's own scale, `m = 10^6`, is the `expand`
subcommand of the bench (`expand.rs`); its numbers are a bench output, not a test result. **The repository holds no
output of `expand` and the archived AWS run (`results/aws-20261011`) has no `expansion.csv`** (`REPRODUCIBILITY.md`,
"Not claimed"), so the values of the paper's Figure 7 (`docs/data/e2_expansion.paper.csv`, produced outside this
repository) are not reproduced from an archived output and are not mechanically checked here.

What the repository does hold is one run of the `#[ignore]` variant at `m = 2^20`, distinct from the paper's figure
data: `docs/data/fig_expansion.keyword-pir.csv` (means of five seeds; commit, machine class and date are in its
columns). Command: `cargo test --release -p keyword-pir-ribbon --test fig_expansion -- --ignored --test-threads=1
--nocapture paper_configuration_chosen_lane_is_near_one_and_hashed_lane_is_worse`; it passed in 136 s. Next to the
paper's `e_mean` (the range of its five seeds in brackets):

| `L` | any-lane, here | any-lane, paper | hash-lane, here | hash-lane, paper |
|---|---|---|---|---|
| 4 | 1.0147 | 1.0128 (1.0078 to 1.0184) | 1.0381 | 1.0367 (1.0255 to 1.0561) |
| 16 | 1.0100 | 1.0095 (1.0066 to 1.0123) | 1.0353 | 1.0353 (1.0287 to 1.0415) |
| 66 | 1.0093 | 1.0089 (1.0082 to 1.0094) | 1.0424 | 1.0426 (1.0322 to 1.0530) |

The test asserts only the claim's thresholds; the table is a comparison by eye, not a gate (the `report
--figure-baseline` check of `docs/bench.md` still has not been run against a keyword-pir `expansion.csv`). The two
columns come from different code and different seeds, so equal means are not expected; the `m = 2^20` point is
not the paper's `m = 10^6`.

## Known gaps

Two lane counts (the any-lane fit costs seconds per build at `m = 2^14`); the full curves are a bench output, not a test.

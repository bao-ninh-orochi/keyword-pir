---
paper_label: lem:lift
paper_number: Lemma 1
status: exact
---

# Lemma 1: lifting an F2 solve to Z_{2^kappa}

## Statement

Let `B` be an `m' x rho` matrix over `{0, 1}` whose rows are independent over `F_2`, and `Y in Z_{2^kappa}^{m' x w}`
(the paper's notation: `B` for the band matrix, `M` for the solution). Then `B M = Y` has a solution
`M in Z_{2^kappa}^{rho x w}`, found by `kappa` passes of one `F_2` elimination (pass `nu` solves bit `nu` of the
residual `Y - B M_{<nu}`), and every choice of the `rho - m'` free rows extends to exactly one solution. If the rows
are dependent over `F_2`, `B M = Y` is unsolvable for some `Y`.

## Hypotheses as traits

`LaneStructure::solve` receives the accepted items in acceptance order, hence an independent set by the contract
of `try_insert`; `RibbonLanes<W>` implements it with `solve_lane`.

## Proof sketch

1. Hensel induction: if `B M_{<nu} = Y mod 2^nu`, the residual `(Y - B M_{<nu}) / 2^nu` is an integer matrix, and
   its bit `nu` is the right-hand side of an `F_2` system with the same `B`.
2. An echelon form of `B` over `F_2` solves that system for every right-hand side when the rows are independent,
   and the free rows are unconstrained, so any bit choice for them extends uniquely.
3. Replaying the insertions reproduces the echelon form in every pass (the walk reads bands only, never the
   right-hand side), so one elimination serves all `kappa` passes.
4. Dependent rows: reduce mod 2; the image lies in a proper subspace.

## Enforced by

`keyword_pir_ribbon::solve_lane` (pivot-only replay first: a dependent list fails with its exact position),
`verify_lane` (independent recomputation), `RibbonLanes::solve` (free rows from `ribbon/free-rows`, D60).

## Tests

- `lem_lift.rs::exhaustive_lift_for_rho_up_to_four`: for `rho <= 4`, every ordered list of at most four bands over a
  test-only tiny band word (widths 1 to 4), `kappa = 2`, `w = 1`: 3,684 independent and 8,444 dependent lists.
  Against brute force over `Z_4^rho`: the image is everything iff independent; dependent lists fail with
  `DependentBands` at the first dependent position; for every right-hand side and free-row choice there is exactly
  one solution, and it is the one the solver returns with that scripted free-row stream.
- `lem_lift.rs`: `solution_satisfies_system_over_z2k` (all four widths, `kappa` in 1, 2, 5, 9, 16, partial and full
  lanes), `same_echelon_form_serves_all_passes`, `free_rows_uniform` (chi-squared, z = 6), `dependent_bands_are_rejected`,
  `verify_lane_detects_corruption`, `solution_is_deterministic_for_a_seed`, `empty_lane_is_all_random`, error paths

## Known gaps

The exhaustive part covers `rho <= 4`; larger shapes are sampled.

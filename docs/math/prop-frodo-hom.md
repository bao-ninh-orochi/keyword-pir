---
paper_label: prop:frodo-hom
paper_number: Proposition 2
status: statistical
---

# Proposition 2: FrodoPIR is additive (the Frodo merge)

## Statement

Let `Pi` be FrodoPIR over `Z_p`, `p = 2^kappa | q = 2^32`, and let `d` independent instances `Pi_j` use pairwise
independent public matrices `A_j` and a fresh secret `s_j` per keyword query. Define `Agg` as the wrapping
sum in `Z_q` of the `d` answers and `Recover*` as `round(ans - sum_j s_j^T H_j)`. Then `Recover*` returns
`sum_j c_j`, the sum of the `d` queried cells in `Z_p^w`, except with probability `delta_hom`: the failure of
ONE query on the stacked `N = sum_j rho_j` rows over the slot's `w` columns (independent secrets make the
error terms independent, so their sum has the noise of `N` rows).

## Hypotheses as traits

`Pi: IndexPir + AdditivePir` (`LwePir<Frodo>`: `Partial = Answer`, `finalize` is the identity, `aggregate` is a
wrapping `u32` sum); the adapter is `Partite + Mergeable` (see `thm-hom.md`).

**The alignment condition.** Answers add slot by slot. FrodoPIR on one tall column (`OnePerRow`, `Lanes(1)`)
has `Alignment::Any`; a packed shape (`lanes > 1`, SimplePIR-like) is `SameSlot` and `recover_sum` returns
`Misaligned` when the probes sit in different lanes.

## Proof sketch

1. `sum_j ans_j = sum_j (qu_j . D_j)` with `qu_j = s_j^T A_j + e_j^T + Delta u_{r_j}`, so
   `ans - sum_j s_j^T H_j = sum_j Delta c_j + sum_j e_j^T D_j` per column.
2. The `e_j^T D_j` are independent across `j` (independent `A_j`, fresh `s_j`, `e_j`), so the sum is a
   sum over `N = sum_j rho_j` independent ternary terms bounded by `p/2` (FrodoPIR stores centered cells,
   D116; `p` for canonical cells).
3. Bernstein (D117) gives the per-column tail `2 exp(-t^2 / (2V + (2/3) M t))` with `t = Delta/2`, `M = p/2`
   and `V = (2/3) N M^2` (`M = p` for canonical cells), unioned over the `w` columns
   (`log2_correctness_sum`); the labelled sub-Gaussian form
   `3 Delta^2 / (4 N p^2)` (canonical `3 Delta^2 / (16 N p^2)`) is reported next to it
   (`log2_correctness_sum_alt`, D21).
4. Rounding recovers `sum_j c_j mod p` whenever the noise stays inside `(-Delta/2, Delta/2)`.

**Note N2 (D69), resolved by centering (D116) and the Bernstein tail (D117).** LanePIR's Hoeffding bound on the tall
shape at kappa = 9 (N = 1.13e6, w = 918, canonical cells) was `2^-32`, not `2^-40`. The paper form is now the
Bernstein tail: `2^-53.2` for canonical cells (sub-Gaussian `2^-53.4`), and `2^-244.4` for FrodoPIR's centered cells
(sub-Gaussian `2^-246.2`). At kappa = 8, w = 1032 the merged bound is `2^-3985.7` (`2^-1002.4` canonical).
`delta_target` is -40 on the recipes of the AWS run (D119).

## Enforced by

`LwePir::aggregate`, `LwePir::recover_sum` (`engine::recover_sum`: one `matvec_accumulate(y, H_j, -s_j)` per
instance), `LwePir::log2_correctness_sum`, `LwePir::plan_sum`, `bounds::log2_merged_failure`.

## Tests

- `prop_frodo_hom.rs::agg_and_recover_star_formula` (aggregate = wrapping sum; recovered = sum of cells)
- `prop_frodo_hom.rs::instances_are_independent_and_secrets_fresh`
- `prop_frodo_hom.rs::delta_hom_is_on_the_stacked_rows_and_centering_resolves_note_n2`
- `prop_frodo_hom.rs::alignment_condition`
- `prop_frodo_hom.rs::empirical_failure_rate_never_refutes_the_bound` (Clopper-Pearson, alpha = 1e-6; zero
  failures where the bound is at most `2^-30`)
- `prop_frodo_hom.rs::kappa_14_is_the_negative_control` (a rate strictly between 0 and 1)

## Known gaps

At toy sizes no kappa has both a non-vacuous bound and a measurable rate, so the empirical check can only
refute the bound, never confirm its tightness. The shared-secret variant (ibff Corollary 1, `Hint::sum`) is
deferred (D17).

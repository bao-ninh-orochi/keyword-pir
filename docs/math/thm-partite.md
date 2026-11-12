---
paper_label: thm:partite
paper_number: Theorem 2
status: exact + statistical
---

# Theorem 2: the partite reduction Sigma_part

## Statement

Let `R` be a `d`-partite adapter (probe `j` lies in part `j`, Def. 3) and `Pi` an index PIR. Running one instance of
`Pi` on each part, instance `j` on `N_j` cells, and sending probe `j` to instance `j` gives failure probability at
most `delta_R + sum_j delta_j`, false-positive probability at most `xi_R + sum_j delta_j` and advantage
`eps <= sum_j eps_j` whenever `Q_Pi >= Q`. The parts may have unequal sizes; a PIR that needs equal parts gets zero
cells appended and the padding is counted in the costs.

## Hypotheses as traits

`Pi: IndexPir`, `R: Adapter + Partite`. A BFF is not partite: `PartiteReduction::new(pir, bff)` is the compile-fail
case CF1, and `Interleave::new(bff)` is the fix.

## Proof sketch

1. The `d` instances use independent seeds `seed.derive_indexed("part", j)` (rule S4) and independent client keys.
2. A lookup touches exactly one cell in each part, so its failure event is the union of `d` events, instance `j`'s
   having probability `delta_j = delta_Pi(N_j)`; with unequal parts the sum is not `d delta_0`.
3. The hybrid argument needs one query per instance per keyword query, hence `Q_Pi >= Q`, and one `Pi.Setup` per
   instance beyond the first (`d - 1`), one `Pi.Query` per instance beyond the first per query.

## Enforced by

`PartiteReduction`, `compose_bounds` (`Partite` arm: one term `sum_j delta_j` over the actual instance plans),
`pad_zero_cells` and `ComponentInputs::padding_cells`.

## Tests

- `thm_partite.rs::one_instance_per_partition_and_padding_counted`: `d` setups; instance `j` on `N_j` cells (the
  longest part's length when the PIR requires equal parts); `padding_cells` and `answer_cells` count the padding
- `thm_partite.rs::bounds_sum_the_instances_not_d_times_the_first`: `PerRow` failures on unequal parts
- `thm_partite.rs::probe_j_goes_to_instance_j`, `stack_then_unstack_is_the_identity_on_probes`,
  `unequal_parts_appear_when_d_does_not_divide_s`
- `thm_partite.rs::recover_with_a_wrong_answer_count_is_an_error_not_a_panic`: `recover` with fewer or more answers than queries is `ErrorKind::Invariant`, never a panic or a `Some`
- `thm_partite.rs::keyword_failure_rate_respects_delta_r_plus_the_instance_sum`: `Constant` failures over
  `Interleave<ToyBff>`, `d` in `{2, 3}`, 2^14 trials per cell (Clopper-Pearson at alpha = 1e-6): the rate is within
  `delta_R + sum_j delta_j`, not far below the union bound, and absent keys stay within `xi`
- `prop_interleave.rs::worked_case_d_does_not_divide_s` (S = 263, tau = 4096, d = 4)
- `crates/adapters/bff/tests/keyword_lwe.rs`: the keyword laws (KW1 to KW8, cost and bound laws) on real LWE (`FrodoPir`, `SimplePir`, toy `n = 64`) with the real `Bff`
- `crates/compose/compose/tests/review_compose_2.rs::the_strict_mock_catches_states_handed_to_the_wrong_probe`: the strict `MockPir` binds states to their query and instance

## Known gaps

The hybrid argument itself is the paper's proof; the tests check the counts and the arithmetic of the statement,
and one rate test (Clopper-Pearson) the failure bound, which is why the status is `exact + statistical`.

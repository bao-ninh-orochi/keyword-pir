---
paper_label: thm:generic
paper_number: Theorem 1
status: statistical
---

# Theorem 1: the generic reduction Sigma_gen

## Statement

Let `Pi` be an index PIR and `R` a keyword-to-index adapter with `d` probes per key. The keyword PIR that flattens
the relaxed database into one array of `N` cells, runs `Pi.Setup` once on it and answers a lookup with `d` queries
to that one instance has failure probability on a present key at most `delta_R + d * delta_Pi(N)`, false-positive
probability on an absent key at most `xi_R + d * delta_Pi(N)`, and advantage `eps <= d * eps_Pi` for an adversary
making `Q` queries whenever `Q_Pi >= d (Q + 1) - 1`. Its running time adds one `Encode` and `Q + 2` runs of `Locate`.

## Hypotheses as traits

| Hypothesis | Trait |
|---|---|
| `Pi` is an index PIR (Def. 1) | `IndexPir` |
| `R` is an adapter with `d` probes (Def. 2) | `Adapter`; any adapter, a multi-part database is flattened |
| `delta_Pi(N)`, `delta_R`, `xi_R` | `IndexPir::plan_for(pp).bounds.paper.delta`, `Adapter::bounds(pp)` |

## Proof sketch

1. `Setup` flattens the `d`-or-fewer parts (`RelaxedDb::flatten`), so one `Pi.Setup` is on `N = sum_j N_j` cells.
2. `Query` locates `d` probes and maps each `(part, pos)` to the flat index with `Geometry::flat_index`.
3. A lookup fails if `Decode` fails (`delta_R`) or if any of the `d` recoveries returns a wrong cell; each of
   these has probability at most `delta_Pi(N)`, so a union bound gives `delta_R + d delta_Pi(N)`.
4. An absent key is accepted only if `Decode` accepts the cells fetched, which has probability at most `xi_R`, or if
   a recovery error changes the cells into an accepted tuple (at most `d delta_Pi(N)`).
5. The hybrid argument replaces the `d` queries of one keyword query one at a time; the `Q` keyword queries make
   `d (Q + 1) - 1` index queries that the PIR adversary must be allowed (the `+1` is the hybrid's challenge query).

## Enforced by

- `keyword_pir_compose::GenericReduction` (`setup`, `query`, `answer`, `recover`, with the step tags `[F2.*]`)
- `keyword_pir_compose::compose_bounds` (the `Generic` arm) and `compose_costs`
- `BudgetRule::DTimesQPlusOneMinusOne` and `Bounds::q_pi_required`

## Tests

- `thm_generic.rs::counted_costs_over_the_adapters`: `d` queries, `d` answers, `d` runs of `Answer`, each on a
  database of `N` cells, for seven adapters (`ToyBff`, `Interleave`, `Stack`, `ToyCuckoo`, `ToyRibbon`, ...)
- `thm_generic.rs::reduction_structure`: the `d` PIR queries equal `Pi.query` at `flat_index(Locate(k)_j)`, in order
- `thm_generic.rs::bound_grid_including_the_q_budget`: `d` in `{2, 3, 4}`, `delta_Pi` in `{0, 0.02, 0.05}`,
  `delta_R` in `{0, 0.01}` against an independent f64 derivation; `d (Q+1) - 1` for `Q` in `{0, 1, 2, 10}`
- `thm_generic.rs::stateful_budget_gives_floor_b_over_d_keyword_queries`
- `thm_generic.rs::keyword_failure_rate_respects_delta_r_plus_d_delta_pi`: 2^14 trials per cell of the grid from
  many small setups (Clopper-Pearson at alpha = 1e-6), with a lower check against double counting
- `thm_generic.rs::recover_with_a_wrong_answer_count_is_an_error_not_a_panic`: `recover` with fewer or more answers than queries is `ErrorKind::Invariant`, never a panic or a `Some`
- `bounds_formula.rs::grid_matches_the_independent_formulas`
- `crates/adapters/bff/tests/keyword_lwe.rs`: the keyword laws (KW1 to KW8, cost and bound laws) on real LWE (`FrodoPir`, `SimplePir`, toy `n = 64`) with the real `Bff`
- `crates/compose/compose/tests/review_compose_2.rs::the_strict_mock_catches_states_handed_to_the_wrong_probe`: the strict `MockPir` binds states to their query and instance

## Known gaps

- `d = 1` is covered by synthetic inputs in `bounds_formula.rs` only: the toy adapters need `d >= 2`.
- `eps` is a hardness assumption: the code reports the factor `d` and the budget, not a number.

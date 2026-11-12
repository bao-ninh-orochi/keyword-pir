---
paper_label: thm:hom
paper_number: Theorem 3
status: exact
---

# Theorem 3: the homomorphic reduction Sigma_hom

## Statement

Let `R` be a `d`-partite adapter with a key-free `Merge` (all coefficients 1, Def. 5) and `Pi` an additive PIR
(Def. 6). Running `Answer` without the final modulus switch on each of the `d` instances, summing the partial
answers and finalizing once returns **one** answer; the client recovers the merged cell and runs `Chk`. The failure
probability on a present key is at most `delta_R + delta_hom`, where `delta_hom` is the failure of the *summed*
noise on the `w` columns; the false-positive probability is at most `xi_R + delta_hom`; `eps <= sum_j eps_j` for
`Q_Pi >= Q`.

## Hypotheses as traits

`Pi: AdditivePir` (`answer_partial`, `finalize`, `aggregate`, `recover_sum`), `R: Adapter + Partite + Mergeable`.

**The Ribbon is not `Mergeable`** (D26, paper note N1). Its coefficient `theta(k)` depends on the key, so no
key-free `Merge` exists: `HomomorphicReduction::new(pir, Interleave::new(ribbon))` is the compile-fail case CF2,
and `PartiteReduction` accepts it.

**The alignment condition.** The sum adds the `d` answers slot by slot. If one answer record holds several cells
(SimplePIR packs a row of `L` cells), the `d` probes of a key must share a slot. Rules A1 (`new`), A2 (`setup`) and
A3 (`query`, per key) are in `alignment_rules.rs`; the single golden `Misaligned` text is `MISALIGNED_TEXT`.

## Proof sketch

1. `aggregate` accepts `Partial`s only (CF10): the sum is taken before the switch, so the summed noise is the
   noise of one query on `sum_j N_j` rows, which is what `delta_hom` bounds.
2. The merged cell is `sum_j c_j`, which is the `Merge` of the adapter, so `Chk(Merge(c)) = Decode(c)`.
3. Independent per-instance secrets give the same hybrid argument as Sigma_part.

## Enforced by

`HomomorphicReduction`, `AdditivePir::aggregate`, `Mergeable`, `compose_bounds` (`Homomorphic` arm, fed by
`plan_sum` before setup and `log2_correctness_sum` after).

## Tests

- `thm_hom.rs::one_answer_d_partial_runs_one_aggregate`: `d` queries, one answer, `d` runs on `N_j`, one `Agg`
- `thm_hom.rs::sum_before_finalize_matters_for_an_rlwe_like_pir` (`ToyRlwe` correct, the broken variant wrong)
- `thm_hom.rs::bounds_are_delta_r_plus_delta_hom` (`PerRow` failures, `plan_sum == log2_correctness_sum`)
- `thm_hom.rs::hom_decodes_like_partite_on_the_same_store`
- `thm_hom.rs::recover_with_a_wrong_client_count_is_an_error_not_a_panic`: the state and client count guard
  (`Sigma_hom` has one aggregated answer) is `ErrorKind::Invariant`
- `thm_hom.rs::keyword_failure_rate_respects_delta_r_plus_delta_hom`: the mock fails the summed answer with
  probability `delta_Pi`; 2^14 trials per `delta_Pi`, within `delta_R + delta_hom` and not far below it, absent
  keys within `xi`
- `alignment_rules.rs` (A1, A2, A3 and the golden text), compile-fail CF2 and CF3
- `crates/adapters/bff/tests/keyword_lwe.rs`: the keyword laws on real `FrodoPir` (the additive PIR) with the interleaved `Bff`
- `crates/compose/compose/tests/review_compose_2.rs::the_strict_mock_catches_states_handed_to_the_wrong_probe`: the strict
  `MockPir` binds states to their query and instance, in the order `recover_sum` receives them

## Known gaps

The shared-secret variant (`SharedHom`, D17) is deferred. LWE-specific `delta_hom` (the Frodo-fit proposition) is
tested in the LWE crate (`prop_frodo_hom.rs`); here `delta_hom` comes from the mock's failure models.

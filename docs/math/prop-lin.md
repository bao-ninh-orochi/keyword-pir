---
paper_label: prop:lin
paper_number: Proposition 3
status: exact
---

# Proposition 3: FrodoPIR and SimplePIR are linear-answer PIRs

## Statement

For `p | q` and any `x in Z_p^rho`, `Recover(Answer(Query(x), DB~))` equals `x . DB mod p` on ALL
`omega = L w` columns (Def. 7), except with probability `delta_lin`, an event independent of `x`. The query
is `qu = s^T A + e^T + Delta x^T` (queries are never centered; a coefficient `>= p` is rejected), and
`Answer` is one product `qu . D` against the lifted database.

## Hypotheses as traits

`Pi: LinearAnswerPir` (`LwePir<Frodo | Simple>`): `setup_matrix`, `query_vector`, `recover_vector`,
`matrix_shape`, `log2_correctness_vector`. `p = 2^kappa` divides `q = 2^32` by construction (`app-pq.md`).

## Proof sketch

1. `qu . D = s^T (A D) + e^T D + Delta x^T D`, and `s^T H = s^T A D`, so
   `ans - s^T H = Delta (x^T D) + e^T D`.
2. Centering changes the representative of a database cell, not its residue mod `p`; with `Delta p = q`
   the product `Delta x^T D` is independent of the representative of `x` as well.
3. If every entry of `e^T D` lies in `(-Delta/2, Delta/2)`, rounding by `Delta` returns `x^T D mod p` in
   every column. The failure probability is the union of the per-column tails over `omega` columns.
4. `setup(db)` is `setup_matrix(arrange(db))` (law N2): one engine, the shape policy only arranges cells.

## Enforced by

`LwePir::{setup_matrix, query_vector, recover_vector, plan_matrix, matrix_shape}`, `QueryVector::validate`
(laws N4), `bounds::bound_forms` (`delta_lin` over `omega`).

## Tests

- `prop_lin.rs::x_times_db_on_all_columns_frodo` and `..._simple`: Dense, Sparse and Unit vectors against a
  naive `x . DB`, both centerings, shapes 1x1, 1x7, 7x1, 64x64, 100x33
- `prop_lin.rs::p_divides_q_for_every_supported_kappa`
- `prop_lin.rs::linear_matches_the_index_path_on_unit_vectors` (N2)
- in the crate's own tests (`src/lwe_tests.rs`): `warm_path_round_trips_on_every_lane` (the `prepare` /
  `query_prepared` / `recover_prepared` wrappers on a `Lanes(4)` shape), `setup_known_answer_at_the_shipped_defaults`
  (a digest of the encoded `Public` at the shipped defaults) and
  `threads_answering_one_server_state_get_the_serial_answers` (serving outside the timed contract)
- the `linear_answer_conformance!` suites in `conformance.rs` (N1-N5, both flavors, shapes `OnePerRow`,
  `Square`, `Lanes(4)`)

## Known gaps

The shapes are small, so the noise event is never observed; its probability is the analytic `delta_lin`.
Weighted queries are deferred (D60).

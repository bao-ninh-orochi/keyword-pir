---
paper_label: prop:rect
paper_number: Proposition 4
status: exact
---

# Proposition 4: one query reads a rectangle

## Statement

Let a key decode from the plain sum of the cells at a set `P` of positions (row, lane) of `DB in Z_p^{rho x L w}`. If the
client can compute this sum from `x . DB` for one vector `x in Z_p^rho` and every `DB`, then `P = R x M` for a set `R`
of rows and a set `M` of lanes. Conversely a rectangle is always readable: a one in `x` at each row of `R`, and the sum
over the lanes of `M`. Three cells form a rectangle only as one lane or one row. The statement concerns the answer only,
not the hint `A . DB`.

## Hypotheses as traits

None: the statement is about every `DB` and every linear query, so no type of the framework is under test. It explains
why a `LinearAdapter` (Def. 8) needs all probes of a key in one lane (the any-lane Ribbon) or in one row (`WholeRows`),
see `app-layouts.md`.

## Proof sketch

The sum over `P` is a function of `x . DB` iff it is zero on every `DB` with `x . DB = 0`. Arrays that are zero except in
one cell show that every row of `P` has `x_r != 0`; two cells `(r_0, mu_0)` and `(r_1, mu_1)` of `P` in different rows
force `(r_1, mu_0)` into `P`, so `P` is a rectangle. Only multiplication and subtraction are used, never an inverse, so
the argument holds over `Z_{2^kappa}`. Appendix A of the paper gives the proof.

## Enforced by

Nothing in the code: it is not a property that a function of this repository establishes or checks at run time.

## Tests

- `prop_rect.rs` in `keyword-pir-core` decides, for every `x` and every position set `P`, whether the sum over `P` is a
  function of `x . DB` by enumerating every `DB` of the kernel `{x . DB = 0}` (it does not follow the paper's proof), on
  every shape `rho, L in 1..=3` with `w = 1` and `p in {2, 4}`:
  - `what_one_query_reads_is_a_rectangle`: whatever `x` reads is a rectangle, and every row of it has `x_r != 0`
  - `every_rectangle_is_readable`: the indicator of `R` reads `R x M`, for every non-empty `R` and `M`
  - `probes_in_distinct_rows_and_lanes_are_never_readable`: the three probes of a Bff key in three rows and lanes
    (the paper's `fig:lanes`(a)), and any two cells in different rows and lanes
  - `same_lane_is_not_the_condition`: a 2 x 2 rectangle is read by one query, so "all probes in one lane" would be a
    stronger condition than the proposition's

## Known gaps

Exhaustive only on the shapes above (`w = 1`, `rho, L <= 3`, `p <= 4`); larger shapes, `w > 1` and any query
encoding are not tested. The paper's Appendix G says the named tests cover Propositions 1 to 3 and 5 (and the
theorems, the lemma and the corollaries); this test covers Proposition 4 as well.

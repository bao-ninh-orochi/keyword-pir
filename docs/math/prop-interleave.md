---
paper_label: prop:interleave
paper_number: Proposition 1
status: exact
---

# Proposition 1: interleaving a windowed adapter

Alias: the label `app:interleave` (Appendix D, the compiler in full) names this claim too; it has no row, page or test
file of its own.

## Statement

Let `A` be a `d`-windowed adapter over an array of `S` segments of `tau` cells (`S >= d`). Placing segment `b` in
part `b mod d` at segment `b / d` gives a `d`-partite adapter with the same number of cells, the same expansion
and the same error terms, in which every key has exactly one probe in each part. Part `j` has
`ceil((S - j) / d) * tau` cells: the partitions have equal size if `d` divides `S` and otherwise differ in size by at
most `tau` cells.

## Hypotheses as traits

`A: Windowed` (the d probes lie in d consecutive segments). `Interleave<A>` is `Partite`, and `SumDecode`,
`Mergeable` or `PickDecode` exactly when `A` is. It is not `Windowed`.

## Proof sketch

1. d consecutive segments have d distinct residues mod d, so a window has one segment in each part.
2. `pi(b * tau + o) = (b mod d, (b / d) * tau + o)` is a bijection onto `{(j, y) : y < part_len(j)}`.
3. `Decode` of the compiled adapter is `A.Decode` on the cells put back in window order, so the error terms are
   those of `A`.
4. A sum decoder reads coefficients by window position: the coefficients must be permuted with the cells
   (pitfall P3). An all-ones adapter hides a missing permutation; the toy Ribbon exposes it.

## Enforced by

`keyword_pir_compose::Interleave`, `InterleaveMap` (`forward`, `inverse`, `part_len`, `scatter`), and
`SumDecode::coefficients` for `Interleave<A>`.

## Tests

- `prop_interleave.rs::pi_grid_is_a_bijection_onto_the_parts`: `d` in `{2, 3, 4}`, `tau` in `{1, 2, 5}`,
  `S` in `d..=3d+2`: bijection, `inverse(forward(i)) == i`, `sum_j part_len(j) == S * tau`
- `prop_interleave.rs::encode_holds_the_inner_cells_at_pi`: same `Public` bytes, cells at `forward(i)`, same
  expansion and bounds; the plan sizes the parts exactly
- `prop_interleave.rs::differential_decode_matches_the_inner_adapter` and the `sum_decode_conformance!` suites on
  `Interleave<ToyRibbon>` (permanent, D43a)
- `negative_controls.rs::a_missing_coefficient_permutation_is_caught_by_the_ribbon_not_by_the_bff`
- `prop_interleave.rs::capabilities_pass_through` and the compile-fail cases CF1, CF2, CF6

## Known gaps

`Interleave<Ribbon<u128>>` has beta = 128 probes (zero-coefficient ones included): it compiles and is tested through
the toy only.

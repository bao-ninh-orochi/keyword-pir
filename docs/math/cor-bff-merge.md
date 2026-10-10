---
paper_label: cor:bff-merge
paper_number: Corollary 1
status: statistical
---

# Corollary 1: a binary fuse filter is mergeable

## Statement

A binary fuse filter of arity `d in {3, 4}` over `Z_p^w`, `p = 2^kappa`, is a `d`-windowed relaxed database whose
`Decode` is `check(sum_j cells[h_j(k)])`: every coefficient is 1, so `Merge` is the key-free coordinatewise sum
mod `p` (Def. 5). For a present key the merged cell is exactly `fp(k) || v(k)`; for an absent key the merged cell
is arbitrary and `check` accepts it with probability `2^-f`. Hence `delta_R = 0` and `xi_R = 2^-f`, and after
`Interleave` (Prop. 1) the `d` answers of `Sigma_hom` can be added before the final switch.

## Hypotheses as traits

`Bff: Adapter + Windowed + SumDecode + Mergeable`; not `UnitWindowed` (`tau > 1`) and not `LaneStructure`.
`Interleave<Bff>` is `Partite + Mergeable`.

## Proof sketch

1. Peeling orders the keys so that each key has a cell no later key uses; assigning cells in reverse peel order
   sets that cell to `record - (sum of the key's other cells)` mod `p`, so the sum of the `d` cells is the record.
2. The coefficients of `SumDecode` are all 1, which is the definition of a key-free `Merge`.
3. `check` compares the low `f` bits of the merged cell with `fp(k)` (constant time). An absent key's cells are
   independent of its fingerprint oracle, so the comparison succeeds with probability `2^-f`.

## Enforced by

`Bff` (`adapter.rs`: `coefficients` fills 1s, `check`, the provided `Mergeable::merge`), `peel.rs`
(back-assignment), `BffPublic` (60 bytes: codec, arity, `segment_len`, `segment_count`, seed).

## Tests

- `cor_bff_merge.rs`: the testkit macros on `Bff` arity 3 and 4: `adapter_conformance!`,
  `windowed_conformance!` (W1, W2), `sum_decode_conformance!` (S1, S2), `mergeable_conformance!` (M1)
- `merge_is_the_sum_of_the_probed_cells_and_equals_the_record`, `check_is_a_fingerprint_comparison`
- `interleaved_partition_cells_merge_to_the_record` (through `Interleave<Bff>`)
- `absent_keys_pass_check_at_rate_two_to_the_minus_f` (`f = 8`, `2^15` absent keys, Clopper-Pearson)
- unit tests in `keyword-pir-bff`: geometry pins, known-answer positions, reseed pin

## Known gaps

`delta_R = 0` presumes the peeling succeeded; a failed build is `Error::Build`, never a wrong decode. The
shared-secret `Sigma_hom` variant is deferred (D17).

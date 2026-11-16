---
paper_label: prop:anylane
paper_number: Proposition 5
status: statistical
---

# Proposition 5: any-lane Ribbon placement

The code labels this claim `Prop. 5` (`Basis::Proven("Prop. 5")`, the label the emitted bounds carry), the number of
the final paper. The paper numbered it 4 before `prop:rect` was added, so the label was `Prop. 4` until the review round
of 2026-11-12 (no archived output carries the string); the label `prop:anylane` is stable (D71).

## Statement

With the any-lane placement (`eta >= 1`, `l0 >= 0`) over Ribbon lanes of `rho >= beta` rows:

1. `Encode` never fails: a key is offered to the `eta` newest lanes and, if none accepts, to a fresh lane, which
   accepts because `c_0 = 1`. The number `L` of lanes it opens depends only on the keys in input order, `rho`, `l0`,
   `eta` and the hash.
2. Placement sees band vectors only, so which lane holds a key is independent of its fingerprint.
3. With `f`-bit fingerprints and `L` lanes opened, `delta_R <= (L - 1) 2^-f` (the lane holding `k` is found; a
   wrong earlier lane shows `fp(k)` with probability `2^-f`) and `xi_R <= L 2^-f`.

## Hypotheses as traits

`S: LaneStructure` with `Item` = the band (`RibbonLanes<W>`), `LanePlacement<S>: LinearAdapter`; placement is
`core::lane::Placer` with `PlacementPolicy::AnyLane`.

## Proof sketch

1. A fresh lane has no pivots, so any band with `c_0 = 1` lands on a free row.
2. `Placer::offer` has no parameter for a fingerprint or payload (signature fact).
3. Union bound over the lanes the decoder tests; the fingerprint oracle is independent of the band oracle.

## Enforced by

`Placer` (`AnyLane` window: the `eta` newest lane positions, full lanes skipped, D80 (1)), `RibbonLanes`
(`Item` is a band), `LanePlacement` (constant-time lane walk, `fp_seed` in `LanePublic`).

## Tests

- `prop_anylane.rs::encode_never_fails_for_rho_at_least_beta` (eight shapes, three seeds each, `rho` from 128)
- `prop_anylane.rs::failure_and_false_positive_rates_respect_the_bounds` (`f = 8`; 24 stores of 1000 keys for the
  failure rate against the mean of the per-run bounds, `2^15` absent keys for `xi_R`; Clopper-Pearson, alpha = 1e-6)
- `prop_anylane.rs::placement_is_independent_of_the_fingerprint` (same seed, `f = 8` and `64`: same lane map and
  query vectors)
- `placer_ribbon.rs::setup_never_fails_any_lane_{u32,u64,u128,u256}` (proptest at the placer level, every width)

## Known gaps

The rate checks refute only a claim that is too small; they do not show tightness.

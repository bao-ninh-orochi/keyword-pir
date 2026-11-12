---
paper_label: app:anylane
paper_number: Appendix C (any-lane)
status: statistical
---

# Appendix C: design choices of the any-lane Ribbon

## Statement

The final paper's Appendix C explains two choices of the placement of Section VII-B.

1. Filling the lanes. Offering each key to the `eta` newest lanes, newest first, bounds the work per key and fills
   the lanes one after another, so a lane that leaves the `eta` newest is almost full. In the placements of the
   evaluation, all lanes together are 99.0 to 99.2 percent full, the inverse of their expansion `e = 1.008` to
   `1.010`. The paper's number comes from the timed placements (the `expansion` column of the answer rows, IDs
   `T2-LANE-S` and `KPI-E` of `docs/paper-numbers.md`), not from a test; the test asserts the mechanism at test scale:
   closed lanes hold at least 98.5 percent (D80 (8)).
2. Why a Ribbon in each lane. A lane is short (about 15 000 rows for the 66 lanes of LanePIR-S), and the expansion
   of a BFF grows as the array shrinks, while that of a Ribbon does not.

## Hypotheses as traits

`RibbonLanes<u128>` under `core::lane::Placer` (`AnyLane`, `eta = 4`, `l0 = 0`); `Bff` geometry.

## Proof sketch

Measured, not proved. The Ribbon closes a lane when the `eta` newest all reject; rejection becomes likely only when
a lane is within a few percent of full. The BFF size factor is `max(floor, a + b ln(10^6) / ln m)`, which decreases
with `m` towards the floors 1.125 (arity 3) and 1.075 (arity 4); the Ribbon's least expansion `rho / m` of a single
lane does not rise as `m` falls.

## Enforced by

`Placer`, `RibbonLanes`, `BffGeometry::for_keys`.

## Tests

- `app_anylane.rs::closed_lanes_fill_to_at_least_98_5_percent_at_test_scale` (three runs: `rho = 2048, m = 2^16`
  twice, `rho = 4096, m = 2^17`; at least 16 closed lanes each; mean at least 98.5 percent, least lane at least
  95 percent, expansion at most the inverse fill plus the newest lane)
- `app_anylane.rs::ribbon_expansion_does_not_grow_as_the_array_shrinks` (statement 2, Ribbon half: the mean least
  expansion of a single-lane Ribbon at `beta = 128` over eight seeds does not fall as `m` rises from `2^10` through
  `2^12` to `2^14`, measured 1.0093, 1.0146 and 1.0193; every value lies in `[1, 1.06)`)
- `keyword-pir-bff/tests/expansion_trend.rs` (the BFF half sits in the bff crate: plugin crates do not depend on
  each other): `bff_expansion_grows_as_the_array_shrinks` (analytic, decades `10^3` to `10^7`),
  `built_bff_expansion_follows_the_same_trend_at_tiny_scale`

## Scale and paper note

The default test runs at `rho` of 2048 and 4096 with `m` of `2^16` and `2^17`. The paper's 99.0 to 99.2 percent is
the whole-array fill at paper scale, which `docs/paper-numbers.md` takes from the answer rows' `expansion` column;
the test's 98.5 percent threshold is the test-scale bound for closed lanes only. The alias `app:lanepir` of
`cor:lanepir` is noted on that page; the index format has no alias column.

## Known gaps

The fill figure is an empirical threshold, not a theorem.

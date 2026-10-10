---
paper_label: app:anylane
paper_number: Appendix (any-lane)
status: statistical
---

# Appendix: closed-lane fill and BFF expansion

## Statement

1. Under the any-lane placement on Ribbon lanes with `beta = 128`, a lane that is no longer the newest holds
   almost `rho` bands: LanePIR measures a closed-lane fill of 98.7 to 99.3 percent (about 99.2 percent at paper
   scale). The test asserts a mean of at least 98.5 percent at test scale (D80 (8)). The paper sentence "above
   99 percent" needs the qualifier "at paper scale" (a note for the author).
2. The binary fuse filter's expansion `e = N / m` grows as the array shrinks: it decreases with `m` towards the floors
   1.125 (arity 3) and 1.075 (arity 4).

## Hypotheses as traits

`RibbonLanes<u128>` under `core::lane::Placer` (`AnyLane`, `eta = 4`, `l0 = 0`); `Bff` geometry.

## Proof sketch

Measured, not proved. The Ribbon closes a lane when the `eta` newest all reject; rejection becomes likely only when
a lane is within a few percent of full. The BFF size factor is `max(floor, a + b ln(10^6) / ln m)`.

## Enforced by

`Placer`, `RibbonLanes`, `BffGeometry::for_keys`.

## Tests

- `app_anylane.rs::closed_lanes_fill_to_at_least_98_5_percent_at_test_scale` (three runs: `rho = 2048, m = 2^16`
  twice, `rho = 4096, m = 2^17`; at least 16 closed lanes each; mean at least 98.5 percent, least lane at least
  95 percent, expansion at most the inverse fill plus the newest lane)
- `keyword-pir-bff/tests/expansion_trend.rs` (the BFF half sits in the bff crate: plugin crates do not depend on
  each other): `bff_expansion_grows_as_the_array_shrinks` (analytic, decades `10^3` to `10^7`),
  `built_bff_expansion_follows_the_same_trend_at_tiny_scale`

## Scale and paper note

The default test runs at `rho` of 2048 and 4096 with `m` of `2^16` and `2^17` (at least 16 closed lanes each). The
paper's "above 99 percent" holds at paper scale (about 99.2 percent measured by LanePIR); the test's 98.5 percent
threshold is the test-scale bound (paper note for the author). The alias `app:lanepir` of `cor:lanepir` is
noted on that page; the index format has no alias column.

## Known gaps

The fill figure is an empirical threshold, not a theorem.

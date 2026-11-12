---
paper_label: app:layouts
paper_number: Appendix B (layouts)
status: exact
---

# Appendix B: whole-row layouts and their repetition

## Statement

The final paper's Appendix B compares three layouts that serve a key with one query; by Proposition 4 (`prop:rect`)
one query reads a plain sum of cells only from a rectangle of rows and lanes, which for the three probes of a key is
one lane or one row. This page tests the whole-rows layout.

`WholeRows<A>` lays a unit-windowed adapter `A` (`tau = 1`, window `d`) out in `rho` rows of `L` lanes so that
every window lies in one row, and the query is the unit vector of that row. Row `r` owns the `stride` cells
`[r * stride, (r + 1) * stride)` and repeats the next `d - 1 + slack` cells, so `L = stride + d - 1 + slack`.
With `shape = kpir`: `rho = ceil(sqrt(N w))`, `stride = max(ceil(N / rho), d)`, `slack = 1`, which is the
KPIR-index baseline's `2 eps + 3` repeated cells per column (`eps` is the paper's `gamma`, the error of the PLA) (`eps + 1` above, `eps + 2` below). A window needs
only `d - 1` repeats, so the `slack` lanes are never read by decode. With `shape = tight` and `slack = 0` the
matrix keeps only the needed rows and is a few percent smaller.

## Hypotheses as traits

`A: UnitWindowed` (one part, `tau = 1`): `WholeRows::new(bff, ..)` does not compile (CF-cases of the compose
crate). Tested on `Pla` (`d = 2 eps + 3`).

## Proof sketch

1. A key whose window starts at `s` is routed to row `r = min(s / stride, rho - 1)`; its window cells are
   `s .. s + d - 1`, at lanes `q = pos - r * stride <= (stride - 1) + (d - 1) < L`.
2. Hence `L` needs `stride + d - 1` lanes at least, and lane `L - 1` is read only when `slack = 0`.
3. `rows * stride + slack >= N - d + 1` makes every window start routable.

## Enforced by

`keyword_pir_compose::WholeRows::{layout, locate, decode, plan}`.

## Tests

- `crates/adapters/pla/tests/app_layouts.rs::lanes_are_stride_plus_window_plus_slack`
- `crates/adapters/pla/tests/app_layouts.rs::the_slack_lane_is_never_read`
- `crates/adapters/pla/tests/app_layouts.rs::tight_is_a_few_percent_smaller_than_kpir`
- `crates/adapters/pla/tests/app_layouts.rs::every_window_fits_its_row`
- `crates/adapters/pla/tests/kpir_shapes.rs::kpir_index_shape_pins` (256 B, kappa 9: 15 330 rows, stride 66, 77
  lanes, e = 1.1804; 1 kB, kappa 9 since D111: 30 299 rows, 45 lanes, e = 1.3635, which the paper prints as 1.363;
  the earlier kappa 8 shape, 32 125 rows, 43 lanes, e = 1.3814, is also pinned)

## Known gaps

The other half of the claim, BFF on the SimplePIR shape with expansion growing as `L^-2`, needs `keyword-pir-bff`
and is not tested here (the PLA crate has no BFF dev-dependency).

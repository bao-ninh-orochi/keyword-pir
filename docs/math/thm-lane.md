---
paper_label: thm:lane
paper_number: Theorem 4
status: statistical
---

# Theorem 4: the linear reduction Sigma_lane

## Statement

Let `Pi` be a linear-answer PIR (it answers `y = x . DB` on all `omega = L w` columns, Def. 7) and `R` a linear
adapter whose `Locate(k)` is a query vector `x` and whose `Decode` reads `y` (Def. 8). Sending `x` as the PIR query
gives one query, one answer and one run of `Answer` on `rho * L` cells; the failure probability on a present key is
at most `delta_R + delta_lin`, with `delta_lin` the union over **all** `omega` columns, the false-positive
probability at most `xi_R + delta_lin`, and `eps <= eps_lin` for `Q_Pi >= Q`. For any-lane Ribbon placement
(Prop. 5, `prop:anylane`), `delta_R <= (L - 1) 2^-f` and `xi_R <= L 2^-f` for the `L` lanes actually opened.

## Hypotheses as traits

`Pi: LinearAnswerPir`, `R: LinearAdapter` (not a subtrait of `Adapter`, P6). `OneLane<A: SumDecode>`,
`WholeRows<A: UnitWindowed>` and `LanePlacement<S: LaneStructure>` are linear adapters; a plain `Adapter` is the
compile-fail case CF4, an index-only PIR is CF5.

## Proof sketch

1. The reduction forwards `Locate(k)` to `Pi.query_vector` unchanged, so the PIR query *is* the adapter's vector.
2. `y = x . DB` is the sum of the rows selected by `x`; every adapter decodes from `y` alone (merged cell for
   `OneLane`, the lanes of one row for `WholeRows`, the lane holding `fp(k)` for `LanePlacement`).
3. Placement sees bands only, never a fingerprint, so which lane holds a key is independent of `fp`; a lane that
   does not hold the key shows `fp(k)` with probability `2^-f`, giving the two error terms.

## Enforced by

`LinearReduction`, `LanePlacement` (`Placer`, `fit_square`, constant-time lane walk), `OneLane`, `WholeRows`,
`compose_bounds` (`Linear` arm, `delta_lin` of the PIR plan).

## Tests

- `thm_lane.rs::counted_costs_over_the_linear_adapters`: one query, one answer, one run on `rho * L` cells for
  `OneLane`, `WholeRows` (`Kpir`, `Tight`, slack variants) and `LanePlacement` (AnyLane, HashLane, FirstFit,
  Single, both lane structures)
- `thm_lane.rs::the_query_is_locate_forwarded_to_query_vector`: byte for byte with the same rng
- `thm_lane.rs::bounds_use_all_omega_columns_and_the_lanes_actually_opened`
- `thm_lane.rs::any_lane_failure_and_false_positive_rates_respect_prop_4` (the test and label names keep `prop_4`;
  Clopper-Pearson, `f = 8`)
- `thm_lane.rs::lane_that_holds_the_key_shows_its_fingerprint_others_at_2_pow_minus_f` (law L3)
- `thm_lane.rs::lane_decode_compares_all_64_fingerprint_bits`: at `f = 64`, any-lane and hash-lane reject a flip
  of fingerprint bit 0, 31, 32, 40 or 63 in the key's lane (a stored key decodes as the control)
- `thm_lane.rs::keyword_failure_rate_respects_delta_r_plus_delta_lin`: `PerRow` failures corrupt each of the `L`
  lane groups with probability `rho * delta_row`; 2^14 trials, rate within `delta_R + delta_lin` (the union over all
  `omega` columns) and not below half of the key's own lane term, absent keys within `xi_R + delta_lin`
- `thm_lane.rs::placement_never_sees_the_fingerprint`, `a_wrong_policy_tag_in_pp_gives_none`,
  `hash_lane_has_exactly_the_configured_lanes`, `hash_lane_failure_is_a_build_error_after_the_retries`
- `lane_encode_pin.rs::encode_output_is_pinned`: the complete output of `LanePlacement::encode` (cells, `Public`
  bytes, lane map, attempts, metrics) for several configurations, so that reusing the fit's placement (D122) is shown
  to be output-identical
- `lane_reuse_and_limits.rs`: one placement per chosen `rho`, the allocation limit checked before any lane is
  allocated, and the structure's `check_public` hook on every client path
- `review_compose_1.rs`: consistency checks of a `Public` against the PIR's, empty plan shapes for builds that
  cannot happen, pre-sized parts and overflow-free limit arithmetic

## Known gaps

The any-lane proposition (Prop. 5 in the final paper, `Basis::Proven("Prop. 5")` in the code) is tested here on the toy
Ribbon lane structure and, for the real Ribbon, in `prop_anylane.rs` (Ribbon crate). `delta_lin` for LWE PIRs is the
LWE crate's claim.

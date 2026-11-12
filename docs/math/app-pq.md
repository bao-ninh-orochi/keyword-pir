---
paper_label: app:pq
paper_number: Appendix A-I (the condition p | q)
status: exact
---

# Appendix A-I: the plaintext modulus divides the ciphertext modulus

## Statement

Proposition 3 (`prop:lin`) assumes `p | q`, which an index query does not need. With `Delta = floor(q / p)` and
`p` not dividing `q`, as in the published SimplePIR, write the integer product as `x . DB~ = z + p o` with
`z in [-p/2, p/2)^omega`, where `DB~` holds the centered representatives of its cells. Then

```text
Delta (x . DB~) = Delta z - (q mod p) o   (mod q),    since Delta p = q - (q mod p).
```

The last term is an extra error beside `e . DB~`: zero for a unit vector (then `o = 0`), small for a `0/1` vector
with few ones and growing with `o` for a general `x`. So Proposition 3 needs `p | q` for a general `x`, and
`p = 2^kappa` dividing `q = 2^32` serves both this condition and Lemma 1 (`lem:lift`).

In this crate `q = 2^32` (native `u32` wrapping arithmetic) and `p = 2^kappa` with `kappa in 1..=16`, so `p | q`,
`q mod p = 0` and `Delta = 2^(32 - kappa)` is exact. The choice of `kappa` is limited by the correctness bound.
`LwePir::max_kappa` is an analytic helper over `delta_lin` only (no read count, no adapter term) and no recipe path
calls it; the `delta_target` gate is `keyword_pir_bench::rows::check_delta_target` on the composed `Bounds`, and
D118's `kappa` per variant is checked by `recipes.rs::the_aws_recipes_carry_their_per_variant_kappa`. At the paper
geometry `max_kappa` for the `2^-41` target of SimplePIR's Appendix C gives 9 for SimplePIR (`kappa = 10` misses it)
and 10 for FrodoPIR on the default centered cells (D116, D117).

## Hypotheses as traits

`PlainSpace::pow2(kappa)` is the only constructor of a plaintext space, so a modulus that is not a power of
two, or `kappa` outside `1..=16`, cannot be expressed. `LwePir::new` additionally validates the LWE
dimension (`1..=8192`).

## Proof sketch

`Delta * p = 2^(32 - kappa) * 2^kappa = 2^32`, so `q mod p = 0` and the extra term above vanishes. Hence
`Delta x` for `x in Z_p` is independent of the representative of `x` (so both flavors may store centered database
cells, D116), rounding `y -> floor((y + Delta/2) / Delta)` is a right shift, and a query is never centered. `kappa`
and the record width `w = ceil((f + 8 l) / kappa)` are circular, so `max_kappa` takes the geometry as a closure and
judges `delta_lin` over `omega = L w`; recipes choose `kappa` explicitly (D50). The identity itself is checked
by arithmetic over `Z_{2^32}`, not through the crate.

## Enforced by

`PlainSpace::pow2`, `LweParams::from_bits` (range checks); `LwePir::max_kappa` (`bounds::max_kappa`) is the helper that
judges `delta_lin`, not the gate.

## Tests

- `app_pq.rs::p_divides_q_guard`
- `app_pq.rs::p_not_dividing_q_adds_the_r_times_o_term`: the identity `Delta (x . DB~) = Delta z - r o` over `Z_{2^32}`
  (`r = q mod p`) for several `p` that do not divide `q`; the term is zero for a unit vector and for `r = 0`
- `app_pq.rs::delta_through_the_crate_is_q_over_p`
- `app_pq.rs::round_trip_at_every_small_kappa`
- `app_pq.rs::round_trip_at_toy_sizes_up_to_kappa_15`
- `app_pq.rs::lwe_dimension_out_of_range_is_a_configuration_error`
- `app_pq.rs::max_kappa_at_the_paper_geometry` (S-256: 9; F-256 on the default centered cells: 10 and, through the
  plan, `kappa = 10` meets `2^-41` and `kappa = 11` does not; F-256 on canonical cells: 9; D117, D118)
- `app_pq.rs::max_kappa_skips_invalid_geometries_and_reports_none`
- `app_pq.rs::bernstein_tail_for_the_tall_rows_meets_2_pow_minus_40_at_kappa_9_only` (D114, D117: the tall `rho = N`
  rows under the crate's paper form, `delta <= 2 exp(-t^2 / (2V + (2/3) M t))`, `V = (2/3) rho M^2`, `t = Delta/2`,
  `M = p/2` on the default centered cells, unioned over the `w` columns and the reads: log2 between -242.6 and -246.2
  at kappa 9 and between -3.8 and -7.3 at kappa 10, so only kappa 9 meets `2^-40`)

## Known gaps

Round trips run deterministically up to kappa = 15 at toy sizes (`round_trip_at_toy_sizes_up_to_kappa_15`: at most
four rows at kappa 13 and 14, one row at kappa 15); kappa 16 can fail even at one row, because the toy sizes are
inside the cliff of the bound (see `prop-frodo-hom.md`). The `2^-41` target and the centered-cell bounds are the
LWE crate's claim (D116, D117, D118), not part of this identity.

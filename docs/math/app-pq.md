---
paper_label: app:pq
paper_number: Appendix (plaintext modulus)
status: exact
---

# Appendix: the plaintext modulus divides the ciphertext modulus

## Statement

The ciphertext modulus is `q = 2^32` (native `u32` wrapping arithmetic) and the plaintext modulus is
`p = 2^kappa` with `kappa in 1..=16`, so `p | q` and `Delta = q / p = 2^(32 - kappa)` is exact. The choice of
`kappa` is limited by the correctness bound: `max_kappa` returns the largest `kappa` whose `delta_lin` meets
a target, which is 9 at the paper geometry for the `2^-41` target of Appendix C (kappa = 10 misses it).

## Hypotheses as traits

`PlainSpace::pow2(kappa)` is the only constructor of a plaintext space, so a modulus that is not a power of
two, or `kappa` outside `1..=16`, cannot be expressed. `LwePir::new` additionally validates the LWE
dimension (`1..=8192`).

## Proof sketch

`Delta * p = 2^(32 - kappa) * 2^kappa = 2^32`. Hence `Delta x` for `x in Z_p` is independent of the
representative of `x` (so both flavors may store centered database cells, D116), rounding
`y -> floor((y + Delta/2) / Delta)` is a right shift, and a query is never centered. `kappa` and the record
width `w = ceil((f + 8 l) / kappa)` are circular, so `max_kappa` takes the
geometry as a closure and judges `delta_lin` over `omega = L w`; recipes choose `kappa` explicitly (D50).

## Enforced by

`PlainSpace::pow2`, `LweParams::from_bits` (range checks), `LwePir::max_kappa` (`bounds::max_kappa`).

## Tests

- `app_pq.rs::p_divides_q_guard`
- `app_pq.rs::round_trip_at_every_small_kappa`
- `app_pq.rs::lwe_dimension_out_of_range_is_a_configuration_error`
- `app_pq.rs::max_kappa_is_nine_at_the_paper_geometry` (S-256 and F-256 geometries, and through the plan)
- `app_pq.rs::max_kappa_skips_invalid_geometries_and_reports_none`

## Known gaps

Round trips are exercised up to kappa = 12; at kappa 13..=16 the toy sizes are inside the cliff of the bound
(see `prop-frodo-hom.md`).

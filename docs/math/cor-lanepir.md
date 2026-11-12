---
paper_label: cor:lanepir
paper_number: Corollary 2
status: statistical
---

# Corollary 2: LanePIR

Alias: the label `app:lanepir` names this claim too (D95); it has no row, page or test file of its own.

## Statement

LanePIR is `Sigma_lane` (Theorem 4) on a linear-answer LWE PIR with the any-lane Ribbon adapter: one query, one
answer, one run of `Answer` on `rho L` cells, failure probability at most `(L - 1) 2^-f + delta_lin` on a present
key (`delta_lin` over all `omega = L w` columns) and false-positive probability at most `L 2^-f + delta_lin`, where `L` is the number of lanes, or the target when
`Encode` meets one.
LanePIR-S is the SimplePIR shape (`l0 = 0`, `rho` by `fit_square`); LanePIR-F is the FrodoPIR shape
(`l0` lanes, `rho` by `target_load_no_bump`).

## Hypotheses as traits

`LinearReduction<LwePir<Simple | Frodo>, LanePlacement<RibbonLanes<u128>>>`: `LwePir: LinearAnswerPir`,
`LanePlacement: LinearAdapter`.

## Proof sketch

Theorem 4 with the adapter bounds of Prop. 5 (`prop:anylane`) and the LWE crate's `delta_lin`.

## Enforced by

`LinearReduction`, `LanePlacement`, `RibbonLanes`, `keyword-pir-lwe`.

## Tests

- `cor_lanepir.rs::lanepir_s_end_to_end_on_simplepir`, `lanepir_f_end_to_end_on_frodopir` (tiny: `n = 64`,
  `kappa = 8`, 1200 pairs; every 7th present key and 60 absent keys through query, answer, recover; counters read
  1, 1, 1; bounds are Theorem 4's with the `Prop. 5` basis label, the paper's number of the any-lane proposition)
- `cor_lanepir.rs::lanepir_{s,f}_conformance::*`: `keyword_pir_conformance!` (KW1 to KW4, KW6 to KW8, plan vs
  built)

## Known gaps

The paper-scale shapes (loads of 0.99, `rho` of 15,274 (LanePIR-S, 256 B; 30,537 at 1 kB) and 252,526 (LanePIR-F) at `m = 10^6`) are bench pins, not tests; the
tiny shapes use lower loads because a `beta = 128` band fills lanes to 99 percent only at large `rho`.

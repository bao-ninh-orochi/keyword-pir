# keyword-pir-compose

The compilers, the four reductions and the composition of Theorems 1-4 into bounds and of the cost columns into a
`CostReport`. Depends on `keyword-pir-core` and `keyword-pir-hash` only; the
testkit is a dev-dependency.

## Compilers (adapter to adapter)

| Compiler | Bound on `new` | Is | Pass-through |
|---|---|---|---|
| `Interleave<A>` | `A: Windowed` | `Adapter + Partite` | `PickDecode`, `SumDecode` (coefficients permuted with the cells), `Mergeable` |
| `Stack<A>` | `A: Adapter` | `Adapter` (one part) | `PickDecode`, `SumDecode`, `Mergeable` |
| `OneLane<A>` | `A: SumDecode` | `LinearAdapter` (`N x 1` matrix) | none |
| `WholeRows<A>` | `A: UnitWindowed` | `LinearAdapter`; `RowShape::{Kpir, Tight, Explicit}` and `slack` (D46) | none |
| `LanePlacement<S>` | `S: LaneStructure` | `LinearAdapter`; `any_lane`, `hash_lane`, `first_fit`, `single` | none |

The capability bound sits on the impl block of `new`, so a wrong combination reads as the `on_unimplemented` text
of the missing capability with the fix (compile-fail cases CF1-CF10, CF12 and CF9b in `tests/compile_fail/`; CF11 `declare_overclaim` lives in
`keyword-pir-registry`, which owns `declare_adapter!`).
`LanePlacement` keeps the fingerprint seed in `LanePublic::fp_seed` (D80 (2)) and walks the lanes with the
constant-time comparison of `keyword_pir_core::ct`.

## Reductions (keyword PIR)

| Type | Paper | Bounds on the components |
|---|---|---|
| `GenericReduction<P, A>` | Sigma_gen, Thm 1 | `P: IndexPir`, `A: Adapter` |
| `PartiteReduction<P, A>` | Sigma_part, Thm 2 | `P: IndexPir`, `A: Adapter + Partite` |
| `HomomorphicReduction<P, A>` | Sigma_hom, Thm 3 | `P: AdditivePir`, `A: Adapter + Partite + Mergeable`; alignment rules A1-A3 |
| `LinearReduction<P, A>` | Sigma_lane, Thm 4 | `P: LinearAnswerPir`, `A: LinearAdapter` |

Comments carry the step tags of the figures (`[F2.S1]`, ...; `[F3h.*]` for the shaded Sigma_hom lines of Fig. 3). `Public` types are named structs and carry the store
size `m` (8 bytes, counted in `adapter_seed_bytes`) so that a built `pp` can report its own expansion.
`compose_bounds` and `compose_costs` take a `ComponentInputs` built from plans (`KeywordPir::plan`) or from a
built `pp` (`bounds`, `cost`), so planned and built byte columns agree exactly once the built shape is substituted.

## Tests

`tests/`: `thm_generic`, `thm_partite`, `prop_interleave`, `thm_hom`, `thm_lane` (claim tests, pages in
`docs/math/`), `bounds_formula` (the composition grid with the Q-budget clauses), `alignment_rules` (golden
`Misaligned` text), `paper_tables` (the thirteen Table II rows, from the recipes' `kappa` and pins), `compilers` and `matrix` (every compiler and every valid
construction on MockPir under the testkit macros), `negative_controls` (compiler, reduction and keyword mutants),
`security_smoke` (the client paths and wire hardening of every reduction and compiler `Public`), `review_compose_*` (the regression tests of the review rounds), `compile_fail` (trybuild, one binary, a passing control per case; `.stderr` from rustc 1.85.0).

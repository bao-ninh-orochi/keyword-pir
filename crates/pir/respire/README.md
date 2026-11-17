# keyword-pir-respire

Respire (Burton, Menon, Wu, CCS 2024) as an index PIR, ported from `AMACB/respire` through the author's
scalar, safe, single-threaded port in `interleaved-bff-pir` (`crates/ibff-respire` @ 7e440a7).

**Status: phase 1, math only.** The crate holds the vendored scheme and its helpers; the `IndexPir`
implementation, the registry entry and the recipes come later. Nothing here is registered in the catalogue.

## What is here

| Module | Contents |
|---|---|
| `respire/scheme.rs` | `RespireImpl` with its 34 const generics, the `respire!` macro, the `Respire` trait: `setup`, `encode_db`, `query_one`, `answer_one` (the answer before Compress), `answer_sum` / `answer_sum_compress`, `answer_compress_chunk`, `extract_one`, the size functions and the noise estimate |
| `respire/math/` | the arithmetic: rings `Z_n`, `Z_n[X]/(X^D+1)`, CRT and NTT forms, matrices, gadgets, the discrete Gaussian (a CDT sampler) |
| `noise.rs` | the failure bound of `d` pre-Compress answers summed before one Compress, and the negative control |
| `db.rs` | `RespireDb::from_cells`: framework cells (`CellArray`) to the preprocessed first-dimension buffer |
| `params.rs` | `RespireConfig` (allocation ceiling), `ShapeInfo`, `check_shape` |

**Shapes are types.** The parameter set and the database shape `(DIM1, nu2)` are const generics of
`RespireImpl`; `respire!(PARAMS)` names the type of a `const PARAMS: RespireParamsExpanded`.

**Free first dimension.** `DIM1 <= D1` real first-dimension rows (not a power of two), as in the source.

## Deviations from the source (each also in the file headers)

- Errors are `keyword_pir_core::Error`, not a crate-local type.
- rand_core 0.10: no `rand`, no `rand_distr`. The discrete Gaussian is a cumulative-distribution-table sampler on
  one `u64` draw over the same table of weights (P4).
- The RLWE/GSW secret is uniform over `[-7, 7]`, the paper's distribution; the source sampled `[-7, 6]` (P7).

## Invariants

- Scalar, single-threaded, no SIMD, no `unsafe`.
- No panic on caller data: a wrong-length database, query or response, an out-of-range record index and an empty
  batch of answers are typed errors (`tests/end_to_end.rs`).
- Answers are summed before Compress, never after (`tests/sum_before_compress.rs`).

## Tests

`cargo test -p keyword-pir-respire --all-features`: the vendored unit tests, the CDT and secret-distribution
tests, `free_first_dim`, `sum_before_compress`, `lemma_rlwe_respire` (merged sum at every position `gamma`, the
four paper parameter sets at a toy shape) and `end_to_end`.

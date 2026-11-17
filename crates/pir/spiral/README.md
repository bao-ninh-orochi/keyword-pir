# keyword-pir-spiral

Spiral (SpiralPack) index PIR, ported from spiral-rs.

**Status: phase 1, math only.** The crate holds the scalar, safe, single-threaded port of the
Spiral arithmetic and protocol steps (`src/spiral/`), the noise estimators (`src/noise.rs`), the
parameter set (`src/params.rs`) and the database layout (`src/db.rs`). Nothing is public API yet and
no `IndexPir` is implemented; the wrapper comes in phase 2.

## Provenance

The Spiral code is `blyssprivacy/sdk` `lib/spiral-rs` @ `fdb7206` (MIT, Copyright (c) 2023, Blyss
Inc.), vendored and revised in the author's repository `interleaved-bff-pir`
(`crates/ibff-spiral` @ `7e440a7`), from which it is ported here. Every ported file starts with a
`PORTED-FROM` header and a `Changed:` list; `NOTICE.md` lists the files and carries the upstream
licence text, `ported.lock` the source commit and the body hash.

## What is in the port

- `src/spiral/{params,poly,ntt,arith,gadget,number_theory,discrete_gaussian,client,server,noise_estimate,util}.rs`:
  the vendored Spiral. `server.rs` keeps the split of an answer into `answer_partial`,
  `add_partial_into` and `pack_and_encode`, so that `d` answers can be summed before the one
  modulus switch.
- `src/spiral/shuffle.rs`: the `rand` shuffle used by the ternary-key generation, so that `rand` is
  not a normal dependency.
- `src/params.rs`: `SpiralConfig`, `SpiralParams`, with the free first dimension (`dim0` real rows).
- `src/db.rs`: `SpiralDb`, the record matrix to the first-dimension buffer.
- `src/noise.rs`: the estimators (Rust, Rust x32, paper-conservative) and the dual `2^-40` bound.

## Invariants

- No `unsafe`, no explicit SIMD, no threads; constant-time sampling of the secret and the noise.
- Client secrets come only from the `rng` argument (`R: CryptoRng`); public material (the `a`
  components) comes from seeds that are part of the public parameters or the query.
- No panics on caller input: sizes, shapes and byte lengths are checked and returned as
  `keyword_pir_core::Error`.

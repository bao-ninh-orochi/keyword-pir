# NOTICE: keyword-pir-spiral

Files ported from other repositories. Each ported file starts with a `PORTED-FROM` header listing its
edits; `ported.lock` records the source commit and the body hash. Files marked verbatim in the lock have a
body byte-identical to the source file's body (only the header differs).

## Spiral (spiral-rs)

Source: interleaved-bff-pir `crates/ibff-spiral` @ 7e440a716e416635608548d506045081bfbf953b (Apache-2.0, same
author). Its `src/spiral/` is the vendored `blyssprivacy/sdk` `lib/spiral-rs` @ fdb7206 (MIT, Copyright (c)
2023, Blyss Inc.), made scalar, safe, single-threaded and lifetime-free there; the original headers are kept
below the new ones. The upstream licence text is reproduced at the end of this file.

| File | Source (`ibff-spiral/`) | Changes |
|---|---|---|
| `src/spiral/gadget.rs`, `number_theory.rs` | `src/spiral/<same>` | none (verbatim body) |
| `src/spiral/params.rs` | `src/spiral/params.rs` | P14 (ring degree 4096): `Q2_VALUES` is the largest prime below `2^bits` that is `1 mod 8192` (`tests/q2_table.rs`), `MIN_Q2_BITS = 16`, new `MAX_Q2_BITS = 30` |
| `src/spiral/noise_estimate.rs` | `src/spiral/noise_estimate.rs` | P14: the one test builds its parameters at ring degree 2048 explicitly; the estimator is unchanged (its digit is one bit short where a gadget divides 56, `README.md`) |
| `src/spiral/mod.rs` | `src/spiral/mod.rs` | `pub mod shuffle;`, `allow(missing_debug_implementations)` |
| `src/spiral/poly.rs` | `src/spiral/poly.rs` | rand_core 0.10 `Rng`; `random_rng` draws `next_u64` (same stream) |
| `src/spiral/ntt.rs`, `arith.rs` | `src/spiral/<same>` | rand_core 0.10 in the tests only; P14: two `ntt.rs` tests take the buffer size from `params.poly_len` instead of 2048 |
| `src/spiral/discrete_gaussian.rs` | `src/spiral/discrete_gaussian.rs` | rand_core 0.10 `Rng`, `next_u64` |
| `src/spiral/util.rs` | `src/spiral/util.rs` | rand_core 0.10 `SeedableRng`; P14: ring degree, moduli and error width are `params::LATTICE` (4096) instead of the literals |
| `src/spiral/client.rs` | `src/spiral/client.rs` | `R: CryptoRng`; shuffle and seed draws without `rand` (same stream); `keyword_pir_core::Error`; the secret matrices are wiped on drop (`zeroize`) and `Client::resident_bytes` |
| `src/spiral/server.rs` | `src/spiral/server.rs` | `keyword_pir_core::Error`; rand_core 0.10 in the tests |
| `src/params.rs` | `src/params.rs` | `keyword_pir_core::{Limits, Error, Result}`; the range checks are `SpiralConfig::validate`; P14: the constant `LATTICE` (ring degree 4096), `q2_bits` in `16..=30` |
| `src/db.rs` | `src/db.rs` | input is `&CellMatrix`; `keyword_pir_core::Error`; one doc line; P14: items of `n^2 * 4096` coefficients |
| `src/noise.rs` | `src/noise.rs` | doc comments; P14: constants from `params::LATTICE`, `base` is the gadget digit of the vendored code (`2^(floor(q_bits / t) + 1)`), the tests use a configuration whose gadgets do not divide 56 |

Written for this crate, with no `PORTED-FROM` header: `src/pir.rs` (the `IndexPir` implementation, following the
structure of the source's `backend.rs`, which implements the additive trait of `interleaved-bff-pir`), `src/layout.rs`,
`src/wire.rs`, and `src/presets.rs`, whose sets are not the source's `presets.rs` (those are for ring degree 2048) but the sets of the
parameter study of this crate's ring degree 4096 (`README.md`, "128-bit parameters").

Not ported: `backend.rs` as such (its role is `src/pir.rs`, without the additive trait), the `presets.rs` modes
`merge` and `partite` and the `d = 3` and `d = 4` sets (ring degree 2048), `error.rs`
(replaced by `keyword_pir_core::Error`), and the tests `backend_roundtrip.rs`, `presets.rs`, `keyword_e2e.rs`. The parts of
`tests/free_first_dim.rs`, `tests/sum_before_switch.rs` and `tests/lemma_rlwe_spiral.rs` that need only the ported
modules are in `tests/`, driven by the helper in `tests/common/mod.rs` instead of the trait.

## rand (shuffle)

`src/spiral/shuffle.rs` ports `SliceRandom::shuffle` (with `IncreasingUniform` and the `u32` case of
`random_range`) from `rust-random/rand` @ rand-0.10.3 (MIT OR Apache-2.0, Copyright 2018-2023 Developers of the
Rand project), over `rand_core::Rng`, so that `rand` is not a normal dependency. A unit test compares it with
`rand::seq::SliceRandom::shuffle` (rand is a dev-dependency).

## Upstream licence (blyssprivacy/sdk lib/spiral-rs)

```
MIT License

Copyright (c) 2023, Blyss Inc.

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

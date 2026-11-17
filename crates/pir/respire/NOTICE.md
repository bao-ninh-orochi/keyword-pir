# NOTICE: keyword-pir-respire

Files ported from other repositories. Each file starts with a `PORTED-FROM` header listing its edits;
`ported.lock` records the source commit and the body hash. The files whose body is byte-identical to the
source are marked `verbatim=true` there (`gadget.rs`, `int_mod_poly.rs`, `number_theory.rs`, `ring_elem.rs`,
`simd_utils.rs`, `utils.rs`, all under `src/respire/math/`).

## Source

interleaved-bff-pir `crates/ibff-respire/src/` @ 7e440a716e416635608548d506045081bfbf953b (the author's
repository, Apache-2.0). That crate is a scalar, safe, single-threaded vendoring of AMACB/respire; the
`PORTED-FROM` header of each ported file names the ibff file on its first line and keeps the ibff header,
which names the upstream file, below it.

## Upstream

AMACB/respire @ fd20d38, <https://github.com/AMACB/respire>, MIT licence, "Copyright 2024 Alexander Burton
and others". The paper is Burton, Menon, Wu, "Respire: High-Rate PIR for Databases with Small Records",
ACM CCS 2024. The licence text, as `interleaved-bff-pir` keeps it in `third_party/LICENSE-respire`:

> Copyright 2024 Alexander Burton and others
>
> Permission is hereby granted, free of charge, to any person obtaining a copy of this software and
> associated documentation files (the "Software"), to deal in the Software without restriction, including
> without limitation the rights to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
> copies of the Software, and to permit persons to whom the Software is furnished to do so, subject to the
> following conditions:
>
> The above copyright notice and this permission notice shall be included in all copies or substantial
> portions of the Software.
>
> THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT
> LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO
> EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER
> IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR
> THE USE OR OTHER DEALINGS IN THE SOFTWARE.

The root `NOTICE` says vendored third-party code keeps its licence text under `third_party/`; that
directory does not exist in this repository yet (lead item: add `third_party/LICENSE-respire`).

## Files

| File (`src/`) | Source (`crates/ibff-respire/src/`) | Upstream (`AMACB/respire`) | Changes |
|---|---|---|---|
| `respire/scheme.rs` | `respire/scheme.rs` | `src/pir/respire.rs` | `keyword_pir_core::Error` instead of `RespireError`; rand_core 0.10; seed by `fill_bytes`; P7: secret uniform over `[-B, B]` (the source sampled `[-B, B)`); `pub(crate) use respire_impl;` |
| `respire/math/discrete_gaussian.rs` | same | `src/math/discrete_gaussian.rs` | P4: a CDT sampler on one `u64` draw replaces `rand_distr`'s alias method (same table); tests added |
| `respire/math/int_mod.rs`, `int_mod_crt.rs`, `int_mod_cyclo.rs` | same | `src/math/*` | rand_core 0.10 `Rng`; `next_u64` and `uniform_below` replace `random`/`random_range` |
| `respire/math/int_mod_cyclo_crt.rs`, `int_mod_cyclo_crt_eval.rs`, `int_mod_cyclo_eval.rs`, `matrix.rs`, `rand_sampled.rs` | same | `src/math/*` | the `Rng` import only |
| `respire/math/ntt.rs` | same | `src/math/ntt.rs` | the test's `SeedableRng` import |
| `respire/math/mod.rs`, `respire/mod.rs` | same | `src/math/mod.rs`, `src/lib.rs`, `src/pir/mod.rs` | `pub mod uniform;`; the vendored subtree allows a few more lints |
| `respire/math/{gadget,int_mod_poly,number_theory,ring_elem,simd_utils,utils}.rs` | same | `src/math/*` | none (verbatim) |
| `noise.rs` | `noise.rs` | (the estimator is a port of `params_error_rate_estimate`) | module docs only |
| `db.rs` | `db.rs` | none (ibff's own) | `from_cells(&CellArray)` instead of `from_records(RecordMatrix)`; `keyword_pir_core::Error` |
| `params.rs` | `params.rs` | none (ibff's own) | `keyword_pir_core::{Error, Limits}` |
| `presets.rs` | `presets.rs` | none (ibff's own; the parameters are the paper's, Sec. 4.1, and the study's) | the parameter sets and the `full` shape types only, `ToyShape` added; no keyword modes, study numbers or registry |

Not ported: `backend.rs` (the `AdditivePir` implementation; `src/pir.rs` is a new, client-keyed `IndexPir`, not a
port of it, though it follows its structure), the rest of `presets.rs` (the keyword modes, the study's numbers, the
registry), `error.rs` (replaced by `keyword_pir_core::Error`).

Written in this crate, not ported: `src/respire/math/uniform.rs` (Lemire's bounded draw on `Rng::next_u64`, the
replacement for `rand`'s `random_range`), `src/lib.rs`, `src/pir.rs`, `src/shape.rs` (wire codec and key wipe),
`src/bits.rs` (bit packing), `src/secret.rs` (`Zeroize` impls), and the tests. The test parameter sets in
`tests/common/mod.rs` are the study's, as `presets.rs` of the source lists them. Upstream has no wire format and no
seed-compressed public parameters: `src/shape.rs` serializes the evaluation keys as built.

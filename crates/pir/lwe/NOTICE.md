# NOTICE: keyword-pir-lwe

Files ported from other repositories (Apache-2.0, same author). Each file starts
with a `PORTED-FROM` header listing its edits; `ported.lock` records the source
commit and the body hash. Only `src/kernel/matvec.rs` and `src/arith.rs` are
verbatim (D82 (1)).

Source: LanePIR `crates/lanepir-lwe` @ 13b6a5a4cc3f17970893baf998638be9bd0509ad.
The kernel, arithmetic, samplers, parallel fan-out and the hint loop of that crate
were themselves ported from IKPIR `crates/ikpir-common/src/backend` @ fcfb2b5 (the
original headers are kept below the new ones). `log2_merged_failure` and the
canonical sub-Gaussian ternary tail follow interleaved-bff-pir `crates/ibff-frodo`
`bounds.rs` @ 7e440a7 (D82 (2): its shared-secret `Hint::sum`, `Secret` and
`query_with_secret` are not ported).

| File | Source (`lanepir-lwe/`) | Changes |
|---|---|---|
| `src/kernel/matvec.rs` | `src/matvec.rs` | none (verbatim) |
| `src/arith.rs` | `src/arith.rs` | none (verbatim) |
| `src/scheme.rs` | `src/scheme.rs` | rand 0.10 paths (`rand_core::CryptoRng`); `Frodo::DEFAULT_CENTERING` is `Centered` (D116); `LweScheme::WIRE_ID` |
| `src/sampler.rs` | `src/sampler.rs` | rand 0.10 renames (`Rng`, `rand_core`); env-var doc line dropped; branch-free ternary mapping and Gaussian sign (same stream) |
| `src/parallel.rs` | `src/parallel.rs` | environment variable and `setup_threads()` deleted; `PAR_MIN_*` are `pub(crate)`; threads come from `BuildCtx`; `spawn_or_run` falls back inline when a thread cannot be spawned |
| `src/params.rs` | `src/params.rs` | `Limits` moves to core (`check_limit` helper); `Seed`, `LweParams`, `Shape` crate-private; `LweParams::new`/`for_scheme`/`delta` are `#[cfg(test)]` |
| `src/matrix.rs` | `src/matrix.rs` | `Database::lift(CellMatrix, ..)` (one fused u16 to u32 pass); `from_zp`, `zp_cell`, `into_zp` test-only; `expand_public_matrix_parallel_with_threads` is `pub(crate)`; env-var wrappers deleted; `lift` checks `c < p`; `compute_hint*` take `&Limits`; short `Debug` |
| `src/engine.rs` | `src/pir.rs` | crate-private; `setup`/`setup_parallel_with_threads`/`Setup` are `#[cfg(test)]`; `Zeroizing` secrets with redacted `Debug`; `sample_secret` + `public_half` split; `recover_sum`; `answer_fast` (feature `fast-kernel`); `validate_query` split from the apply step; hint bounded by `u32::MAX` words; wiped pre-rounding vector |
| `src/bounds.rs` | `src/bounds.rs` | `Log2Prob` boundary, `u64` rows, labelled sub-Gaussian forms, merged bounds, `bound_forms`, `max_kappa`; `log2_add` dropped; the ternary paper form is the Bernstein tail (D117, LanePIR: Hoeffding), the Hoeffding values are a test-local reference |
| `src/size.rs` | `src/size.rs` | `public_bytes`, `client_resident_bytes` added |
| `src/error.rs` | `src/error.rs` | crate-private; `From<LweError> for Error` |
| `src/engine_tests/{lemma_1,validation,parallel_equivalence}.rs` | `tests/*.rs` | moved into the crate (the engine is crate-private); imports retargeted; `compute_hint*` call sites take `&Limits` |
| `tests/noise_margin.rs` | `tests/noise_margin.rs` | rand 0.10 import; four `#[ignore]` paper-scale probes |

Not ported: LanePIR's `README.md` and `CLAUDE.md` (this crate has its own README).
The golden digests in `src/engine_tests/golden.rs` come from LanePIR @ 13b6a5a and an
independent Python recomputation made during the port; the script is `tests/kat/golden_verify.py` (it recomputes the `D`, `A` and `H` digests, not the query, answer and sampler known answers). LanePIR stored FrodoPIR cells canonical, so the Frodo checks pass
`Centering::Canonical` explicitly (this crate's FrodoPIR centers by default, D116).

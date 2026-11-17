# keyword-pir-respire

Respire (Burton, Menon, Wu, "Respire: High-Rate PIR for Databases with Small Records", ACM CCS 2024) as a
**client-keyed index PIR** (`RespirePir<S>`, D144), ported from `AMACB/respire` @ fd20d38 (MIT) through the
author's scalar, safe, single-threaded port in `interleaved-bff-pir` (`crates/ibff-respire` @ 7e440a7, Apache-2.0).
Provenance: `NOTICE.md`, `ported.lock`, the `PORTED-FROM` header of each ported file.

Nothing here is registered in the catalogue yet (a later serial PR). Catalogue id `respire`, citation key
`burton2024respire`, `security: Some(128 bits, RLWE, lattice estimator 7d59f86 full (MATZOV) >= 128.5, P10)` for every shape
of this crate (the claim is present exactly at the P10 widths below, `src/pir.rs::security_claim`).

## Parameters (PROVISIONAL)

The numbers are the parameter study's, copied in `src/presets.rs` (one place; line citations of ibff `presets.rs`
there), except the two error distributions, which follow the security ruling P10 (the full lattice estimator,
commit 7d59f86, `RC.MATZOV`, at least 128 bits; `reports/S0-security.md` sections 3.2 and 5.2). The lattice part
follows the paper (Sec. 4.1, Table 3): ring `D1 = 2048`, `Q1 = 268369921 * 249561089` (about 2^55.9), RLWE/GSW
secret uniform over `[-7, 7]`. **Ring-1 error (and the vectorisation key's secret and error): width 11.279828,
standard deviation 4.5, 128.77 bits** (the paper and the study: width 9.9, 127.97). **Ring 2 at `D2 = 512`
(`Q2 = 16760833`): secret and error width 275.73, standard deviation 110, 129.65 bits** (the paper and the study:
width 253.6, 127.89); the `D2 = 2048` sets keep width 2.001 (355 bits). The widths are rounded up to the next
millionth. The gadget lengths and the dev and toy shapes do not enter the estimate (the dev and toy shapes share the
`D2 = 512` ring parameters). The estimators ignore the key-dependent (circular) part of the paper's assumption.
Correctness (`log2 delta` of one answer before Compress, old widths -> P10 widths): `L256D3Full` -70.6 -> -55.7,
`L256D4Full` -82.9 -> -65.8, `L1024D3Full` -112.3 -> -88.4, `L1024D4Full` -114.0 -> -89.9, `DevShape` -79.6 -> -63.0,
`ToyShape` -102.0 -> -82.6; all below -40 (`tests/p10_params.rs`).
`p = 32` (`kappa = 5`, ibff's D23). The gadget lengths are the study's re-tuning, not the paper's Table 5
(`T_PROJ_LONG = 26` instead of 20, `T_RLWE_TO_GSW = 3` instead of 4, `T_GSW = 9` instead of 8, `p = 32` instead of 16).

| Type | `(DIM1, nu2)` | records | `D3` (= `D2`) | `Q2` | `Q3` | note |
|---|---|---|---|---|---|---|
| `L256D3Full` | (552, 9) | 1130496 | 512 | 16760833 | 512 | 256-byte cells, `d = 3` |
| `L256D4Full` | (526, 9) | 1077248 | 512 | 16760833 | 1024 | 256-byte cells, `d = 4` |
| `L1024D3Full` | (1104, 10) | 1130496 | 2048 | 249857 | 512 | 1024-byte cells, `d = 3` |
| `L1024D4Full` | (1052, 10) | 1077248 | 2048 | 249857 | 512 | 1024-byte cells, `d = 4` |
| `DevShape` | (64, 4) | 4096 | 512 | 16760833 | 1024 | development set (`T_GSW = 8`), not paper parameters |
| `ToyShape` | (8, 1) | 64 | 512 | 16760833 | 1024 | the conformance suite's instance; new here |

## Layout

One record is one cell. A cell of `w <= D3` elements of `Z_32` is record `i`, in its first `w` coefficients (the
rest are zero); `w > D3` is a typed error. The shape type fixes the number of processed records,
`DIM1 * 2^nu2 * D1/D3` (the *capacity*): the cells beyond the array are zero records the server still processes.
`arrangement` is `capacity x 1 x D3`, `Work::cells_processed` counts the padding, `requires_equal_parts()` is true, and
`plan` / `setup` reject more cells than the capacity. Only the first `N` records can be queried
(`index >= N` is `IndexOutOfRange`). `DIM1` is free (any value up to `D1`), as in the source.

## Keys (D144)

`setup(db, ctx, rng)` draws the client key (`s_encode`, `s_vec`, `s_small`) from `rng` into `ClientPriv`, builds the
evaluation keys with it, and stores them with the processed database in `ServerDb` (setup simulates the one-time
upload). `Public` holds the shape id, the cell count and width, and a salt derived from the build seed (Respire has
no public randomness; the salt only makes `Public` depend on the seed, as law I3 needs): it is byte-identical for any
client rng. `client_init` is `Unsupported`. The client key is zeroized on drop (`zeroize`; the ported scheme's
temporaries during a query are not wiped) and `Debug` prints no key material. No `AdditivePir`: summing answers needs
one key shared by the `d` partitions (`setup_group`, deferred).

## Sizes

Payload bytes, equal to the wire (`tests/pir.rs`, law `wire`):

- `query = 64 + ceil(RLWE_COUNT * 56 / 8) + ceil(GSW_COUNT * 56 / 8)`: the two 32-byte seeds, then the coefficients
  modulo `Q1` at `ceil(log2 Q1) = 56` bits. This is the vendored `params_query_one_size()` plus 64 (Respire's own
  figure leaves the seeds out). No counts are sent: both are constants of the shape type.
- `answer = ceil(D2 * (ceil(log2 Q2) + ceil(log2 Q3)) / 8)` (2112 B at `L256D3Full`, 6912 B at `L1024D3Full`).
- `public = 28` (shape id 8, cells 8, width 4, salt 8).
- `upload` = the length of `RespireServer::upload_bytes()`, the evaluation keys as built, every matrix in full:
  10 301 440 B at the 256-byte shapes, 10 172 416 B at the 1024-byte shapes. **Respire's paper reports these keys
  seed-compressed (5.15 MB)**; neither `AMACB/respire` nor the vendored scheme implements the PRG compression (the
  vendored `params_public_param_size` says so in a comment), so this PIR does not claim it. The unseeded upload is
  exactly twice the vendored count (test).
- `client_resident = (2 D1 + 2 D1 + D2) * 8` bytes (three ring elements in evaluation form). `server_resident` =
  the processed database `D1 * DIM1 * 2^nu2 * 8` bytes plus the evaluation keys in memory.

**Memory of the server's database.** The processed database is `D1 * DIM1 * 2^nu2` `u64` words (both CRT residues of
an evaluation point packed in one): 16 KiB per ring element, which holds `D1/D3` records, so 4 KiB per 256-byte
record against the 2 bytes per element of the cells. That is 4.3 GiB at `L256D3Full` (282624 ring elements) and
17.25 GiB at `L1024D3Full`. The default ceiling `Limits::DEFAULT` (8 GiB) refuses the 1024-byte shapes at `plan`; use
`RespirePir::with_limits(presets::PRESET_LIMITS)`.

## Bound

`plan.bounds.paper` is `respire-estimator`: `noise::log2_failure` for one answer before Compress, the port of
Respire's `params_error_rate_estimate` (a union bound over the `D3` coefficients of a record, so it also covers the
`w <= D3` read back); `delta_lin = delta`; `alt = None`. The estimate is below `-40` at every shape listed above
(`tests/pir.rs::paper_shapes_plan`).

## Tests

`cargo test -p keyword-pir-respire --all-features`:

- `tests/conformance.rs`: the `IndexPir` laws on `ToyShape`, including the keyed variants of S1 and S2 and
  `upload_matches_caps` (tier capped at Tiny).
- `tests/pir.rs`: metadata, round trips (dev shape, full-width cells), wire sizes against the plan and the vendored
  size functions, the upload length, the paper shapes' plans, the ceiling, and the unhappy paths: wrong or
  mutated wire bytes, unreduced coefficients, `Public` out of bounds or of another shape, index out of range,
  another client's server, `Public` independent of the client rng.
- `tests/security_smoke.rs`: sanity checks, not proofs (query indistinguishability with a plaintext negative
  control, key-seed search, wire hardening, shape independence).
- `src/pir.rs` unit test: the key wipe. The phase-1 claim tests (P4 sampler, P7 secret, free first dimension,
  sum before Compress, `lemma_rlwe_respire`, end to end) are unchanged.

Timing at the test profile on the shared machine: the conformance suite about 40 s (one `Answer` on the toy shape is
about 0.1 s, on the development shape 0.37 s), the other tests a few seconds.

## What is not ported

- The `AdditivePir` backend (`backend.rs`) and the keyword modes of the study's `presets.rs`.
- PRG compression of the public parameters (not in upstream).
- Respire's batch packing and the multi-record response (`BATCH_SIZE = N_VEC = 1` only; `check_shape`).
- Multi-threading and SIMD (the reference code has them; this port is scalar and single-threaded).

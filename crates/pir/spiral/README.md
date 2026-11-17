# keyword-pir-spiral

`SpiralPir`: Spiral (SpiralPack; Menon and Wu, "Spiral: Fast, High-Rate Single-Server PIR via FHE
Composition", IEEE S&P 2022, citation key `menon2022spiral`) as a client-keyed `IndexPir` of
`keyword-pir-core` (D144). Catalogue id `spiral`; capabilities `HINTLESS | CLIENT_KEYS`; no
`AdditivePir` and no `LinearAnswerPir`; `PirInfo.security` is `None` (pending the security ruling P10).
`client_init` is `Unsupported`: the secret key exists only in the `ClientPriv` that `setup` returns.

## Provenance

The Spiral code is `blyssprivacy/sdk` `lib/spiral-rs` @ `fdb7206` (MIT, Copyright (c) 2023, Blyss
Inc.), vendored and revised in the author's repository `interleaved-bff-pir` (`crates/ibff-spiral` @
`7e440a7`, where its wrapper `backend.rs` implements the additive trait of that repository), from which it is ported here.
Every ported file starts with a `PORTED-FROM` header and a `Changed:` list; `NOTICE.md` lists the
files and carries the upstream licence text, `ported.lock` the source commit and the body hash. The
files of the wrapper (`src/pir.rs`, `src/layout.rs`, `src/wire.rs`, `src/presets.rs`) and the tests of this
crate are written for it and carry no header; `src/pir.rs` follows `backend.rs`, `src/presets.rs` copies
constants of the source's `presets.rs` (each cites its line).

## Parameters

All **provisional**: the lead may change them after the security ruling P10, and they are all in
`src/presets.rs`. `n`: an item is `n^2` polynomials; `kappa`: `p = 2^kappa`; gadgets are
`t_gsw/t_conv/t_exp_left/t_exp_right`; `q2` is the response modulus.

| set | constructor | `n` | `kappa` | gadgets | `q2` bits | `nu2` | `dim0` max | source |
|---|---|---|---|---|---|---|---|---|
| 256-byte cells | `SpiralPir::l256()` | 2 | 7 | 8/4/8/28 | 19 | 6 | 1024 | ibff `presets.rs` `SPIRAL_L256_D3` (the re-optimised set), `full` mode |
| 1024-byte cells | `SpiralPir::l1024()` | 2 | 7 | 8/5/8/56 | 25 | 8 | 1024 | ibff `presets.rs` `SPIRAL_L1024_D3`, `full` mode as built (`nu2 = 8`) |
| conformance | `SpiralPir::tiny()` | 1 | 8 | 8/4/8/28 | 20 | 2 | 128 | this crate: the smallest set with a paper bound below `2^-100` |

Fixed by the vendored code and the paper, not by the set: ring degree `2048`, `q = 268369921 *
249561089` (about `2^56`), Gaussian width `6.4`, ternary secrets of Hamming weight `2 * 256` per
polynomial (`spiral/util.rs`, `spiral/client.rs`). The `d = 3` presets are used; the `d = 4` sets and the
`merge` and `partite` shapes of the source are not ported. `SpiralPir::new(config)` takes any
`SpiralConfig` that `SpiralConfig::validate` accepts.

## Layout

One Spiral item is `n^2 * 2048` coefficients of `Z_p`. A cell of `w` elements is stored at coefficients
`[slot * w, (slot + 1) * w)` of an item, and an item holds `Lambda = floor(n^2 * 2048 / w)` cells side by side:
cell `i` is item `i / Lambda`, slot `i % Lambda`, and the arrangement is
`MatrixShape { rows = items, lanes = Lambda, width = w }`. A cell wider than one item (`w > n^2 * 2048`) is a
`ShapeMismatch`. The template's `dim0` is the largest first dimension and its `nu2` the fold dimension of a
large database; a database of `N` cells has `items = ceil(N / Lambda)` items, `nu2 = min(nu2, ceil(log2
items))` and `dim0 = ceil(items / 2^nu2)` real first-dimension rows (the free first dimension), and more
than `dim0 * 2^nu2` items is `TooLarge`. The server holds `dim0 * 2^nu2` items, the last ones zero. Indices in
`[N, items * Lambda)` read zero cells; at or beyond `items * Lambda` they are `IndexOutOfRange`.

## Key model (D144)

`setup(db, ctx, rng)` draws the client secret key from `rng` into `ClientPriv`, generates the evaluation
keys (`PublicParameters`: packing, expansion and conversion keys) and stores them in `ServerDb` next to
the preprocessed database; it simulates the interactive protocol in which the client uploads the keys
once. `Public` is the template configuration, `(cells, width)` and an 8-byte salt derived from
`ctx.seed()` (`SALT_LABEL`), 56 bytes, byte-identical for any client rng; it holds no key. A query is a
seed and one ciphertext polynomial under the client key with fresh randomness from the query `rng`; the
server answers with the stored keys; `recover` decodes the item and returns the slot's `w` elements.
Two clients with the same database and seed therefore have equal `Public`, different keys and answers
that the other client does not decode. The client secret matrices are wiped on drop and no `Debug`
prints them or the queried cell.

Not implemented: `AdditivePir`. Sigma_hom needs one key shared by the `d` partitions (`setup_group`,
deferred), and the sum-before-switch merge of the vendored server (`add_partial_into`,
`pack_and_encode`) is exercised only by the tests of the math (`tests/sum_before_switch.rs`,
`tests/lemma_rlwe_spiral.rs`).

## Payload sizes (bytes, asserted against the real buffers in `tests/sizes.rs`)

| quantity | size |
|---|---|
| query | `32 + 2048 * 8 = 16416` (no framing) |
| answer | `ceil((q2_bits * n * 2048 + (kappa + 2) * n^2 * 2048) / 64) * 8`; `encoded_len = 4 + answer` |
| public | `56` |
| hint | `0` |
| upload (one time) | `32 + 8 * 2048 * (n^2 t_conv + g t_exp_left + (r + 1) t_exp_right + 2 t_conv)`, the seed-compressed keys; `g = ceil(log2 max(2 dim0 - 1, 2 t_gsw nu2))` (`ceil(log2 dim0)` if `nu2 = 0`), `r = ceil(log2(t_gsw nu2))` |
| server resident | `8 * n^2 * dim0 * 2^nu2 * 2048` (database) `+ 32 + 8 * 2 * 2048 * (n (n + 1) t_conv + 2 g t_exp_left + 2 (r + 1) t_exp_right + 4 t_conv)` (keys in NTT form) |
| client resident | `8 * 2048 * (n^2 + 3 n + 3)`: five secret matrices held as `u64` words (the secret itself is 2 bits per coefficient) |

At the full shape of 1,130,496 cells: `l256` (302 elements per cell, `Lambda = 27`, 41871 items, `dim0 = 655`)
has upload 5,046,304, answer 18,944 and server resident 2.77 GB; `l1024` (1180 elements, `Lambda = 6`, 188416
items, `dim0 = 736`) has upload 8,355,872, answer 22,016 and server resident 12.4 GB. Work per run of Answer:
`macs = n^2 * dim0 * 2^nu2 * 2048` multiply-adds (one per `u64` word of the preprocessed database; the two CRT
residues of a coefficient share a word), `cells_processed = dim0 * 2^nu2 * Lambda`.

## Correctness bounds

Both forms are estimates of the noise of one decoded item, computed per shape by `plan` from the
estimators of `src/noise.rs` (the union bound runs over all `n^2 * 2048` coefficients, so `delta_lin = delta`).
Neither is the Bernstein-form bound of the paper that LWE uses; both are labelled:

- `Plan.bounds.paper`, label `spiral-paper`: the paper-conservative estimator (the factor `d = 2048`
  restored in the key-switching terms, the GSW term scaled by `d (5 sigma)^2`).
- `Plan.bounds.alt`, label `spiral-rust-x32`: the vendored Rust estimator with a `x32` (5 bit) allowance on the
  pre-switch variance. The plain Rust estimator omits the factor `d` the paper has and is not reported.

At the full shapes: `l256` paper `-54.91` (the source's `log2_delta_paper` for this shape), alt `-206.8`;
`l1024` paper `-125.2`, alt `-42800`; conformance set `-115.5` to `-104.4` paper over 1 to 512 items. The PIR does not
enforce a target such as `2^-40`: a caller reads the bounds of `plan`.

## What is not ported or claimed

- No security claim: the ring and noise are the vendored Blyss version's, and no estimator run is recorded
  in this repository (P10).
- Not constant time throughout: the vendored ternary shuffle uses rejection sampling for its indices (like
  `rand`'s); the Gaussian sampler and the ternary-to-polynomial mapping are constant time.
- The server's `answer` runs single-threaded and scalar, as in the source; no `unsafe`, no SIMD.
- The vendored serialization is native-endian; the crate refuses to build on a big-endian target.
- Evaluation keys never come from the wire in this PIR; `wire::check_key_bytes` (length and range) is the
  check a deployment that reads them must run before `PublicParameters::deserialize`.

## Hardening

`wire.rs`: `SpiralQuery::decode` takes exactly 16416 bytes and requires every coefficient below `q`;
`SpiralPublic::decode` validates the configuration and shape fields; `SpiralAnswer::decode` bounds the length
(`MAX_ANSWER_BYTES`), and `recover` checks the exact length and that every first-row entry is below `q2`
before the vendored decode. The checks run before the vendored deserializers, whose bodies are not edited.
`plan_for`, `query`, `answer` and `recover` refuse a `Public` of another configuration, a key or a database of
another shape (`Mismatch`) and size every buffer against `Limits` before allocating.

## Tests

`tests/conformance.rs` (the testkit laws, keyed variants included), `tests/round_trip.rs` (named sets and the
layout cases), `tests/unhappy.rs`, `tests/sizes.rs`, `tests/bounds.rs`, `tests/security_smoke.rs` (sanity
checks, not proofs) and the tests of the math from the first phase of the port (`tests/end_to_end.rs`,
`tests/free_first_dim.rs`, `tests/lemma_rlwe_spiral.rs`, `tests/sum_before_switch.rs`).

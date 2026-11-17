# keyword-pir-spiral

`SpiralPir`: Spiral (SpiralPack; Menon and Wu, "Spiral: Fast, High-Rate Single-Server PIR via FHE
Composition", IEEE S&P 2022, citation key `menon2022spiral`) as a client-keyed `IndexPir` of
`keyword-pir-core` (D144). Catalogue id `spiral`; capabilities `HINTLESS | CLIENT_KEYS`; no
`AdditivePir` and no `LinearAnswerPir`; `PirInfo.security` is a 128-bit claim for every set (P10, P14, section "128-bit parameters").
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

## 128-bit parameters (P10, P14)

**The lattice** is one crate constant, `params::LATTICE`, and not a field of `SpiralConfig`: ring degree `d = 4096`,
`q = 268369921 * 249561089` (about `2^56`, both primes `= 1 mod 8192`), discrete Gaussian error of width `6.4`
(`std = 6.4 / sqrt(2 pi) = 2.55`), and the sparse ternary secret of `256` coefficients `+1` and `256` coefficients
`-1` per polynomial. It is read by `spiral/util.rs` (the vendored parameter object), `layout.rs`, `wire.rs`, `db.rs` and
`noise.rs`; `POLY_LEN` and `layout::Q` are its ring degree and modulus. Because it is a constant, the `Wire` decoders
stay context-free (a query is `32 + 4096 * 8` bytes whatever the configuration), and the `Public` format has the same
nine configuration words as before: it changes only through the values it already carries (a width above
`n^2 * 4096` is refused where `n^2 * 2048` was, and `q2_bits` must be in `16..=30`).

**Security.** The full lattice estimator (`malb/lattice-estimator` @ `7d59f86`, every attack but `bkw` and `arora-gb`,
which are `>= 2^280` or not applicable here, MATZOV cost model, sparse ternary secret `256/256`, `m = oo`) gives
**244.81 bits** for this lattice (`reports/S0-security.md` 5.1, row `v_sp_ii_d4096_sp256`; the minimum is
`dual_hybrid`; `usvp` 254.40, `bdd` 253.26, `dual` 258.01). The Blyss ring `d = 2048` with the same `q`, error and secret
is **118.33 bits** and fails the 128-bit yardstick of P10. `PirInfo.security` is
`Some(SecurityClaim { bits: 128.0, assumption: "RLWE d=4096, lattice-estimator 7d59f86 full (MATZOV) 244.8 bits (P10)" })`
for every configuration: the claim is the yardstick, the estimate is in the assumption. The circular-security
(key-dependent message) assumption of Spiral's key-switching keys is not modelled, and the sparse secret is the weak
spot of this ring (S0 5.1 (iv)); `d = 4096` is the least sensitive to both (116 bits of margin over the yardstick).

**Why `d = 4096`.** The parameter study (`P-SPIRAL-study.md`) compared three ways to reach 128 bits: F1, the ring
`d = 4096` (same `q`, error and secret: 244.8 bits), F2, `d = 2048` with error std 56 (128.63 bits; the sampler reads a
1124-entry table per sample, key generation is 14 times slower, and it is the slowest at 1024 bytes), and **F3**, `d = 2048` with
`q = 51142657 * 62267393` (about `2^51.5`: 128.60 bits). F3 keeps today's query and answer size (16416 B and 16.9 KB)
but is rejected: its margin over the rule "smallest grid value giving `>= 128.5`" is 0.1 bit, the exact prime pair
was never run through the estimator, its correctness bound is `-41.7` at 1024 bytes, and `dual_hybrid` moves by 0.03 to
0.1 bit between estimator commits. F1 is the fastest of the three. **The price of `d = 4096` is a query and an answer
twice as large** (query 32,800 B instead of 16,416 B; answer 31 to 34 KB) and a one-time upload 20 to 35 % larger (6.5 and 9.6 MiB, against 4.8 and 8.0 MiB for the `d = 2048` shipped sets).

**Two fixes ride along** (both found by the study).

1. *The gadget digit.* The vendored gadget cuts `q` into digits of `floor(q_bits / t) + 1` bits (`gadget::get_bits_per`,
   `q_bits = ceil(log2 q) = 56`; one bit if `t = q_bits`). The vendored estimator (`noise_estimate::get_base`) and the first
   version of `noise.rs` took `ceil(q_bits / t)`, one bit less whenever `t` divides 56. Every gadget of the old presets
   did, and the measured pre-switch variance was 8 times the shipped estimate (3 bits). `noise::base` is now the digit
   of the code, in both models; `tests/lattice.rs` and a unit test pin it against `get_bits_per` for all `t`, and a unit
   test records that the vendored estimator is the smaller where a gadget divides `q_bits`. The vendored estimator is left
   as upstream wrote it.
2. *The response modulus.* `Client::init` builds NTT tables over `q2` at the ring degree, which needs a prime
   `q2 = 1 mod 2d = 8192`. Four entries of upstream's `Q2_VALUES` (for 14, 15, 16 and 19 bits) are `4097 mod 8192`,
   so `Client::init` panicked there at `d = 4096`; its entries of 31 bits and more cannot run in the vendored `u32` NTT
   (the first multiplication overflows at 31 bits, the prime does not fit at 33 and above), which already held at
   `d = 2048`. `Q2_VALUES` is now **the largest prime below `2^bits` that is `1 mod 8192`** (`0` below 16 bits, where there
   is none), `tests/q2_table.rs` recomputes it by that rule, and `SpiralConfig::validate` accepts exactly
   `q2_bits` in `16..=30`; that test also runs keys, a query, an answer and a decode for every accepted size.

## Parameters

All **provisional**, all in `src/presets.rs`. `n`: an item is `n^2` polynomials; `kappa`: `p = 2^kappa`; gadgets are
`t_gsw/t_conv/t_exp_left/t_exp_right`; `q2` is the response modulus. The sets come from the study's search of family F1
at `N = 10^6`, `f = 64` (objective: modelled single-thread server time), **re-derived under the exact digit** (fix 1):
the study's first search used the short digit, and its sets `L256 = 7/3/4/20`, `L1024 = 8/3/6/20` (paper `-60.6` and
`-43.6` there) come out at paper `-4.1` / `-1.0` and `x32` `-34.1` / `-21.1` with the digit of the code, above `2^-40`
(`tests/bounds.rs` pins this). The sets below are rows of the study's `dualx` search, which gates on both
bounds with the exact digit; each is the smallest-answer set within 3 % of that search's time optimum
(`kappa = 5`, 9/3/5/20, 2.68 s, paper `-43.3` for 256 bytes; 9/3/6/20 with `q2` of 22 bits, 6.74 s, paper `-40.3` for 1024
bytes).

| set | constructor | `n` | `kappa` | gadgets | `q2` bits | `nu2` | `dim0` max | modelled time at `N = 10^6` | paper | alt (`x32`) |
|---|---|---|---|---|---|---|---|---|---|---|
| 256-byte cells | `SpiralPir::l256()` | 2 | 4 | 8/3/5/20 | 19 | 6 | 1024 | 2.74 s | `-60.20` | `-152.66` |
| 1024-byte cells | `SpiralPir::l1024()` | 2 | 5 | 9/3/6/32 | 19 | 7 | 1024 | 6.88 s | `-97.46` | `-103.78` |
| conformance | `SpiralPir::tiny()` | 1 | 8 | 15/3/7/15 | 22 | 2 | 128 | not a deployment set | `-90.8` | `-226.6` |

The times are the study's model (counted operations times unit costs measured on one core, within 6 % of a measured run at four
small shapes), not a measurement at full size. `dim0 max` is half of what the ring admits (`2 dim0 - 1 < 4096`); the
study's choice. `tiny` is this crate's own: of a grid of gadget lengths and `q2` sizes, the set with the fewest
evaluation-key polynomials (155) whose two bounds are both below `2^-60` at its template shape; paper `-1778.8` for
one item to `-90.8` for 512. Fixed by `LATTICE`, not by the set: ring degree, `q`, error width and secret weight.
`SpiralPir::new(config)` takes any `SpiralConfig` that `SpiralConfig::validate` accepts.

## Layout

One Spiral item is `n^2 * 4096` coefficients of `Z_p`. A cell of `w` elements is stored at coefficients
`[slot * w, (slot + 1) * w)` of an item, and an item holds `Lambda = floor(n^2 * 4096 / w)` cells side by side:
cell `i` is item `i / Lambda`, slot `i % Lambda`, and the arrangement is
`MatrixShape { rows = items, lanes = Lambda, width = w }`. A cell wider than one item (`w > n^2 * 4096`) is a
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
| query | `32 + 4096 * 8 = 32800` (no framing) |
| answer | `ceil((q2_bits * n * 4096 + (kappa + 2) * n^2 * 4096) / 64) * 8`; `encoded_len = 4 + answer` |
| public | `56` |
| hint | `0` |
| upload (one time) | `32 + 8 * 4096 * (n^2 t_conv + g t_exp_left + (r + 1) t_exp_right + 2 t_conv)`, the seed-compressed keys; `g = ceil(log2 max(2 dim0 - 1, 2 t_gsw nu2))` (`ceil(log2 dim0)` if `nu2 = 0`), `r = ceil(log2(t_gsw nu2))` |
| server resident | `8 * n^2 * dim0 * 2^nu2 * 4096` (database) `+ 32 + 8 * 2 * 4096 * (n (n + 1) t_conv + 2 g t_exp_left + 2 (r + 1) t_exp_right + 4 t_conv)` (keys in NTT form) |
| client resident | `8 * 4096 * (n^2 + 3 n + 3)`: five secret matrices held as `u64` words (the secret itself is 2 bits per coefficient) |

At `N = 10^6` cells: `l256` (528 elements per cell, `Lambda = 31`, 32259 items, `dim0 = 505`) has upload 6,815,776
(6.5 MiB), answer 31,744 and server resident 3.97 GiB; `l1024` (1652 elements, `Lambda = 9`, 111112 items, `dim0 = 869`)
has upload 10,092,576 (9.6 MiB), answer 33,792 and server resident 13.6 GiB. Work per run of Answer:
`macs = n^2 * dim0 * 2^nu2 * 4096` multiply-adds (one per `u64` word of the preprocessed database; the two CRT
residues of a coefficient share a word), `cells_processed = dim0 * 2^nu2 * Lambda`. The study's modelled `d = 2048`
shipped sets for comparison: query 16,416, answer 18.9 and 22.0 KB, upload 4.8 and 8.0 MiB.

## Correctness bounds

Both forms are estimates of the noise of one decoded item, computed per shape by `plan` from the
estimators of `src/noise.rs` (the union bound runs over all `n^2 * 4096` coefficients, so `delta_lin = delta`).
Neither is the Bernstein-form bound of the paper that LWE uses; both are labelled:

- `Plan.bounds.paper`, label `spiral-paper`: the paper-conservative estimator (the factor `d = 4096`
  restored in the key-switching terms, the GSW term scaled by `d (5 sigma)^2`).
- `Plan.bounds.alt`, label `spiral-rust-x32`: the vendored Rust estimator with a `x32` (5 bit) allowance on the
  pre-switch variance, at the gadget digit of the code. The plain Rust estimator omits the factor `d` the paper has and
  is not reported.

Both models use the digit of the code (fix 1). Each named set meets `max(paper, alt) <= 2^-40` at `N = 10^6` (table
above; `tests/bounds.rs` compares them with the study's `log2d_paper_exactdig` and `log2d_x32_exactdig`). The PIR does
not enforce a target such as `2^-40`: a caller reads the bounds of `plan`.

## What is not ported or claimed

- The security claim is the estimator's, for the stated lattice and secret distribution, and nothing more (section "128-bit
  parameters"): no proof of the circular-security assumption, and the estimator run is not in this repository (it is
  `reports/S0-security.md` of the study). A change of `LATTICE` needs a new run.
- Not constant time throughout: the vendored ternary shuffle uses rejection sampling for its indices (like
  `rand`'s); the Gaussian sampler and the ternary-to-polynomial mapping are constant time.
- The server's `answer` runs single-threaded and scalar, as in the source; no `unsafe`, no SIMD.
- The vendored serialization is native-endian; the crate refuses to build on a big-endian target.
- Evaluation keys never come from the wire in this PIR; `wire::check_key_bytes` (length and range) is the
  check a deployment that reads them must run before `PublicParameters::deserialize`.

## Hardening

`wire.rs`: `SpiralQuery::decode` takes exactly 32800 bytes and requires every coefficient below `q`;
`SpiralPublic::decode` validates the configuration and shape fields; `SpiralAnswer::decode` bounds the length
(`MAX_ANSWER_BYTES`), and `recover` checks the exact length and that every first-row entry is below `q2`
before the vendored decode. The checks run before the vendored deserializers, whose bodies are not edited.
`plan_for`, `query`, `answer` and `recover` refuse a `Public` of another configuration, a key or a database of
another shape (`Mismatch`) and size every buffer against `Limits` before allocating.

## Tests

`tests/conformance.rs` (the testkit laws, keyed variants included), `tests/round_trip.rs` (named sets and the
layout cases), `tests/unhappy.rs`, `tests/sizes.rs`, `tests/bounds.rs`, `tests/lattice.rs`, `tests/q2_table.rs`, `tests/security_smoke.rs` (sanity
checks, not proofs) and the tests of the math from the first phase of the port (`tests/end_to_end.rs`,
`tests/free_first_dim.rs`, `tests/lemma_rlwe_spiral.rs`, `tests/sum_before_switch.rs`).

## YPIR+SP (`YpirSp`)

`YpirSp` is YPIR with a SimplePIR first pass (Menon and Wu, "YPIR: High-Throughput Single-Server PIR with Silent
Preprocessing", USENIX Security 2024, Sec. 4.3, citation key `menon2024ypir`) as a **stateless, hintless** `IndexPir`.
Catalogue id `ypir`; capabilities `HINTLESS` only (no `CLIENT_KEYS`, `upload = 0`; no `AdditivePir`, no `LinearAnswerPir`,
both deferred); `PirInfo.security` is the 128-bit claim at the reference ring (section "128-bit parameters of YPIR+SP" below) and `None`
on the tiny test ring. The code is `src/ypir/`, a scalar, safe,
single-thread port of `menonsamir/ypir` @ `a73e550` (MIT, Copyright (c) 2024, Samir Menon), which needs AVX-512 and nightly;
files, deviations and licences are in `NOTICE.md` and the `Changed:` paragraph of each ported file. The module is
`#[doc(hidden)]`; the public API is `YpirSp` and its wire types, re-exported at the crate root.

**Stateless model (P9).** YPIR's query `a`-polynomials are the fixed public matrix `A` (the server precomputes `A^T DB`:
the "silent preprocessing"), so a client that kept one secret would give the server fresh samples of one RLWE instance with
a fixed `A` and the same `s` on every query, and averaging the coordinates that carry no message shrinks the noise like
`1 / sqrt(Q)`: after about 2^10 queries the instance is far below 128 bits. The reference therefore draws a **fresh secret
and fresh packing keys in every query**, and so does `YpirSp`, all from the query `rng`. `ClientPriv` is `()`; the secret
lives in the `YpirSpState` until `recover` (wiped on drop; its `d` words are not counted in `client_resident`); `client_init` is supported and does nothing. The keys travel in
the query and **count in `Sizes.query`**, as the paper's upload counts them. `Public` (the shape, `kappa`, the ring degree and
two 32-byte public seeds) and `ServerDb` (the digit matrix and the offline tables) are pure functions of `(config, db,
ctx.seed())`: the seeds of the query `a`-polynomials and of the keys' `a`-parts derive from the build seed with the labels
`spiral/ypir-query-a` and `spiral/ypir-key-a`; the reference's fixed seeds appear only in the known-answer test and the
phase-1 tests.

**Layout (design 4.3, "tight").** A row is `c` instances of `d` columns of 14-bit digits (`p = 2^14`), `14 c d` bits. A cell of
`w` elements is `W = w kappa` bits (element `j` at bits `[j kappa, (j + 1) kappa)`), a row holds `b = floor(14 c d / W)` cells
back to back as one bit stream cut into digits, a cell may straddle digits, rows are padded with zero rows to a multiple of
`d`. Cell `i` is row `i / b`, slot `i % b` (arrangement `rows = ceil(N / b)`, lanes `b`, width `w`); the answer is the whole
row and the client reads the slot. `kappa` is a constructor parameter (`YpirSp::new(kappa)`, `1..=16`); a cell wider than the
widest row (`14 d * 4096` bits) is a `ShapeMismatch`. `layout::choose_layout` picks `c` to minimise `query + answer` bytes
among the `c` whose server fits the allocation ceiling (`Limits`, 8 GiB by default; 4 to 8 instances for `N = 10^6` cells of
256 bytes).

**Sizes** (payload bytes, each asserted against the real wire payload or buffer in `tests/ypir_pir.rs`; `rho` padded rows, `c`
instances, ring degree `d`, `t = 3` key digits):

| size | formula | `d = 2048`, `c = 4`, `rho = 18432` |
|---|---|---|
| query | `7 (rho + log2(d) t d)` (`rho` words below `q`, then the keys, 7 bytes a word) plus 8 bytes of framing | 129,024 + 473,088 = 602,112 |
| answer | `6 c d` (one modulus-switched ciphertext of `d (28 + 20)` bits per instance) plus 4 bytes of framing | 49,152 |
| public | 84 (`kappa`, `log2 d`, cells, width, two seeds) | 84 |
| hint, upload, partial | 0 | 0 |
| client resident | 0: bytes held by `ClientPriv`, which is `()`; the per-query secret (`d` words) is query state, as FrodoPIR's | 0 |
| server resident | `2 rho c d` (the `u16` digit matrix) + `c ((d - 1) t d 8 + 4 d 8 + log2(d) d 8)` (the CDKS tables of `d - 1` nodes, the public part of the packed ciphertext, the automorphism tables) + the constants and the fake keys | about 302 MB + 403 MB |

The keys (473,088 bytes at `d = 2048`) are the floor of the query and do not depend on `N`; the whole row comes back, so an
answer holds `b` cells and the response rate is `3584 / 12288` per ciphertext. The plan is analytic (`plan(shape)` equals
`plan_for(pp)`, law I4, and allocates nothing).

**Bound** (`bounds.paper`, label `ypir-sp`): Theorem 3.3 of the paper as `noise_analysis.rs` writes it, for the ring pass of
the SimplePIR variant, with **the gadget digit of the code** (`2^19`, `gadget::get_bits_per`) instead of the reference's
`ceil(2^(ceil(log2 q) / t)) = 2^18.67` (the dominant key-switching term scales with the square of the digit), and with
`sigma^2` **doubled** (`noise::NOISE_MARGIN`): the measured noise of the packed response is 0.71 to 1.46 times the formula
with the code's digit (the 33 key polynomials' noise is fixed within a query, so one query's variance is not the formula's
average; `tests/ypir_noise.rs`), the formula being a subgaussian parameter and not an upper bound on the realised variance.
The factor 2 is the study's gate G2 and the tolerance of the noise test. The result is `log2 delta = -56.3` per coefficient
at `d = 2048` (the formula alone: `-113.6`), union-bounded over the `ceil(W / 14) + 1` digits one cell reads: **`-49.1` for
256-byte cells and `-47.1` for 1024-byte cells at `N = 10^6`**, below the `-40` gate. The first pass (`rho p^2 sigma^2 / 4`)
is negligible even at `rho = 2^29`. No `alt` form.

### 128-bit parameters of YPIR+SP (P10, P16)

**The lattice** is one constant, `ypir::params::YPIR_LATTICE`: ring degree `d = 2048`, `q = 268369921 * 249561089` (both
primes `= 1 mod 8192`, `q = 1 mod 2^16`), error width `6.4 sqrt(2 pi) = 16.042421` (std 6.4), `p = 2^14`, `t = 3` key digits
of 19 bits, `q'_1 = 2^20`, `q'_2 = 268369921`: **every constant of the reference**. The one change is the secret: **the
paper's discrete Gaussian of the error's width (Sec. 3 and 4, "the secret is sampled from the error distribution")**,
drawn by the crate's constant-time Gaussian sampler from the query rng, **in place of the reference code's sparse ternary
secret** (256 `+1`, 256 `-1`; `spiral-rs` `client.rs:13`), a deliberate deviation from the reference *code* to follow the
*paper*. Why: the sparse secret is 121.35 bits by the full lattice estimator, below the yardstick; the Gaussian secret is
**131.50 bits** (`docs/security/`, set `ypir_sp`; minimum `bdd` 131.50, `bdd_hybrid` 131.52, `usvp` 132.56, `dual_hybrid`
134.48, `dual` 134.52, `bdd_mitm_hybrid` 241.75, `bkw` `2^524.1`, `arora-gb` no finite cost; the same at the finite
`m = rho + 11 * 3 * 2048` of the workloads; study `reports/Y2a-ypir-params.md`). `PirInfo.security` is
`Some(128, "RLWE d=2048 Gaussian secret, lattice-estimator 7d59f86 full (MATZOV) 131.5 bits (D145)")` for the reference ring;
the claim is the yardstick, the estimate is in the assumption. Not modelled: the circular-security assumption of the packing
keys (paper Thm 3.4), the ring structure, side channels. `YpirSp::tiny()` and `YpirSp::with_ring_degree` run the same code
on rings of degree 64 to 4096 for the conformance suite and the layout tests: **no claim, not a deployment set** (`security`
is `None` off the reference degree).

Changing the secret changes the measured noise by about 1.5 % (the mean ratio to the formula with the code's digit went from
1.39 / 1.44 / 0.83 to 1.41 / 1.46 / 0.84 on the same shapes and seeds): the only term that involves `s` is the rounding of the
first row to `q'_2` times `s`, which the formula already models with a Gaussian secret (`d s^2 / 4`), and the key-switching
term, which dominates, does not involve it. The known-answer test of the reference packing is unchanged (its first row
depends only on public streams).

**Hardening.** `YpirSpQuery::decode` takes `u32` counts, then 7-byte words, and requires every `b` word below `q` and every
key limb below its prime before anything is reserved from a count (the reads are bounded by the input); `answer` checks the
counts against the instance and the keys again (`packing::check_pub_params_row_1s`); `YpirSpAnswer::decode` bounds the length
and `recover` checks it exactly and that every first-row field is below `q'_2` (`modswitch::recover`); `YpirSpPublic::decode`
checks `kappa` and the ring degree range. Every size is checked against `Limits` before allocating (`layout::choose_layout`,
`YpirShape`). The secret and the noise are sampled by the same constant-time discrete Gaussian sampler (no shuffle, no rejection
sampling). `Debug` of a state, a database or a query prints
no key material.

**What is not ported or claimed.** Standard YPIR (the DoublePIR first pass, `lwe.rs`, `matmul`, `transpose`,
`convolution`, `bits`), the `K`-client batching and the `Measurement` plumbing of the reference; `AdditivePir` and
`LinearAnswerPir` (the design's digit layout for them, one element of `Z_{2^kappa}` per digit, needs `setup_group` and a
shared key group; deferred); a security claim beyond the estimator's number above; seed-compressed keys (the keys are sent as the reference counts them, 56 bits
per NTT word). The offline tables are `c * 100,614,144` bytes at `d = 2048` (a 1 GiB database at `c = 10` has about 1 GiB of
tables, as in the reference), and the reference's own optimisation of skipping the row-1 work of the offline packing is not
taken.

*Checks:* the external known-answer value of the reference packing test (`47649720264253743`, `src/ypir/packing_ref.rs`), the
layers against textbook arithmetic (first pass, hint, the LWE layer alone, the automorphism tables, the bit packing for every
`kappa`), end-to-end round trips at the reference ring and at the conformance ring for every `kappa` from 1 to 16
(`tests/ypir_round_trip.rs`, `tests/ypir_pir.rs`), the testkit's `IndexPir` laws on `YpirSp::tiny()`
(`tests/ypir_conformance.rs`), sanity checks of the query (`tests/ypir_smoke.rs`, not proofs), adversarial keys, queries,
databases and responses (errors, never panics), and the noise of the recovered response against the analysis
(`tests/ypir_noise.rs`). Heavy tests (1000 queries, `rho = 2^17`, `N = 10^6`) are `#[ignore]`.

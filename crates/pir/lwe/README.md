# keyword-pir-lwe

`LwePir<S>`: FrodoPIR and SimplePIR as one engine behind the three PIR traits of
`keyword-pir-core` (`IndexPir`, `AdditivePir`, `LinearAnswerPir`). The engine is
ported from `lanepir-lwe`; its Answer kernel (`src/kernel/matvec.rs`) and
arithmetic (`src/arith.rs`) are verbatim.

## Parameters

| | `FrodoPir` | `SimplePir` |
|---|---|---|
| catalogue id | `frodo` | `simple` |
| LWE dimension `n` | 1566 | 1275 |
| secret / error | ternary / ternary | uniform over `Z_q` / discrete Gaussian, sigma = 6.4 |
| database cells | centered in `[-p/2, p/2)` (D116; the LanePIR repository stored them canonical in `[0, p)`) | centered in `[-p/2, p/2)` |
| default shape policy | `OnePerRow` | `Square` |

`q = 2^32` is native `u32` wrapping arithmetic, `p = 2^kappa` with `kappa` in 1..=16
(so `p | q`), and `Delta = 2^(32 - kappa)`. Queries are never centered; a coefficient
`>= p` is rejected rather than reduced. Flavor and shape are orthogonal: LanePIR-F is
Frodo noise on `Lanes(4)`, LanePIR-S is Simple noise on `Square`, ChalametPIR is Frodo
on `OnePerRow`.

Shape policies resolve `N` cells of width `w` into `rho` rows and `L` lanes
(`omega = L*w`): `OnePerRow` gives `(N, 1)`, `Square` gives `L = round(sqrt(N/w))` and
`rho = ceil(N/L)`, `Lanes(L)` gives `rho = ceil(N/L)`, `Fixed { rows, lanes }` requires
`N <= rows*lanes` and builds exactly `rows` rows (the slack is zero cells). A cell is addressed as row `i / L`, lane `i % L`; indices in
`[N, rho*L)` read zero padding and `index >= rho*L` is `IndexOutOfRange`.

## Payload sizes (bytes, asserted against the wire)

| quantity | size |
|---|---|
| query | `4 rho` (`encoded_len = 4 + 4 rho`) |
| answer = partial | `4 omega` |
| hint `H` | `4 n omega` |
| public | `4 n omega + 52` (20-byte header, 32-byte matrix seed, hint); `encoded_len = 56 + 4 n omega` |
| server resident | `4 rho omega` |
| client resident | `4 rho n + 4 n omega` while `A` is resident |

Work per run of Answer on a database of `rho * omega` cells: `rho * omega` multiply-adds.

## Correctness bounds (both forms are reported)

`Plan.bounds.paper` is the Bernstein tail of the CANS 2026 paper for a ternary error (D117),
labelled `bernstein`, or the Gaussian tail of SimplePIR App. C, labelled `gaussian`.
LanePIR's own `bounds.rs` printed the weaker Hoeffding tail for the ternary error; this
crate does not. `Plan.bounds.alt` is the labelled `subgaussian` form for a ternary error,
which the paper does not prove (paper note N2); it is `None` for the Gaussian flavor.
Per-column tail `2 e^-E`, with `Delta = 2^(32-kappa)`, `t = Delta/2`, `M` the cell bound
(`p` canonical, `p/2` centered) and `V = (2/3) rho M^2`:

| error x centering | paper form `E` | sub-Gaussian form `E` |
|---|---|---|
| ternary, canonical | `t^2 / (2V + (2/3) M t)`, `M = p` | `3 Delta^2 / (16 rho p^2)` |
| ternary, centered | `t^2 / (2V + (2/3) M t)`, `M = p/2` | `3 Delta^2 / (4 rho p^2)` |
| Gaussian, centered | `Delta^2 / (2 sigma^2 p^2 rho)` | none |
| Gaussian, canonical | `Delta^2 / (8 sigma^2 p^2 rho)` | none |

`delta` unions the tail over the `w` columns of one record, `delta_lin` over all `omega`
columns. `log2_correctness_sum` (delta_hom) uses the stacked rows `sum_j rho_j`. Values
checked in the tests for FrodoPIR's centered cells (N = 1.13e6 stacked rows, kappa = 9):
`-246.3` / `-248.2` at w = 235, `-244.4` / `-246.2` at w = 918 (Bernstein / sub-Gaussian);
Sigma_hom at kappa = 8, w = 1032: `-3985.7`; LanePIR-F: delta_lin `-1090.74`, delta
`-1092.74`. With canonical cells (LanePIR's, `with_centering(Centering::Canonical)`):
`-55.2` / `-55.4`, `-53.2` / `-53.4`, `-1002.4`, and `-267.41` / `-269.41`. LanePIR's
Hoeffding values for those canonical cells (`-34.0`, `-32.0`, `-176.996` /
`-178.996`) are pinned as a test-local reference in `src/bounds.rs`. At LanePIR's paper
geometry (rho = 255 000, omega = 940 and 3672, which are the kappa = 9 widths) the centered
Bernstein form reaches `-59.7` and `-57.8` at kappa = 10 (at the kappa = 10 widths of the
AWS run, omega = 848 and 3304, it reaches `-60.6` and `-58.6`), so the Frodo shapes pass the `2^-41` target there and
fail at kappa = 11; the SimplePIR shapes fail at kappa = 10.

## Setup

`setup(db, ctx, rng)`: check the limits on the words of `D`, `A` and `H` before
allocating, reshape (`into_matrix`), then the phases `lift` (one fused `u16 -> u32`
pass, centering included), `expand` (ChaCha20 from `ctx.seed().derive("lwe/matrix")`),
`hint`. The reference path is single-threaded; with `ctx.threads() > 1` the parallel
twins run and are bit-identical. The library reads no environment variable. `rng` is
unused: LWE secrets are drawn per query.

## Security claim

`PirInfo.security` is `128 bits` with the assumption string `LWE (classical core-SVP, LanePIR
docs/parameters.md)`, reported exactly for the default `n` and centering of each flavor (D105,
D82 (7)) and `None` otherwise. What the repository and the final paper state about the estimate:

| | `FrodoPir` | `SimplePir` |
|---|---|---|
| LWE dimension `n` | 1566 | 1275 |
| modulus | `q = 2^32` | `q = 2^32` |
| secret | ternary | uniform over `Z_q` |
| error | ternary | discrete Gaussian, sigma = 6.4 |
| claim | 128 bits of core-SVP hardness | 128 bits of core-SVP hardness |

The paper (Section VIII-A, paragraph "Parameters") takes `n = 1275` and `n = 1566` from RisePIR "for 128 bits of
core-SVP hardness" and cites the lattice estimator; the secret and error laws are in the paragraph "Settings" of its
Appendix F. **Not recorded in this repository:** the estimator invocation and its output, namely the
number of samples `m` the estimate assumes (the query uses `m = rho` samples), the cost model, the
estimator version and the reported bit-security per row. The LanePIR page that the claim string cites
also states only the 128-bit figure. The author must supply the script and output before the claim is
reproducible from this repository; until then it is the paper's claim, not a measured one.

## Limits, targets, secrets

The crate builds on 64-bit targets only (`compile_error!` otherwise): `Limits::DEFAULT`
admits 2^31-word buffers. A hint of more than `u32::MAX` words is refused at plan and
setup whatever the `Limits` (its wire form counts words in a `u32`). A client made by
`client_init` expands `A` under `Limits::DEFAULT` (an 8 GiB ceiling for a received
`Public`); `client_init_with_limits` sets another. A query state carries the matrix seed of
its instance in memory, so `recover*` and `recover_sum` refuse a foreign or permuted state
with `Mismatch`. The negated secret, `sᵀH`, the pre-rounding vector and the decoded
`omega`-vector are wiped on drop; no `Debug` prints the secret or the queried lane.

Constant time: the ternary sampler (the FrodoPIR secret and error) maps a draw to
`0, 1, -1` without a branch or lookup on the value; the Gaussian sampler (the SimplePIR
error) applies its sign without a branch but indexes a weight table by the candidate and
branches on acceptance, so it is **not** constant time (a constant-time sampler would change
the RNG stream and every pinned answer). The reference profile is not otherwise hardened
against co-located cache or branch observers.

## Concurrent serving

Outside the timed contract, one `LweDb` can serve many threads: `answer` takes `&self` and the
server state by reference and writes nothing shared, `LwePir`, `LweDb` and `LwePublic` are `Sync`, and
each thread gets the answers a serial run gives (`threads_answering_one_server_state_get_the_serial_answers`).
The timed paths stay single-threaded; `KernelProfile::Fast` only fans one answer out over row blocks.
A client (`LweClient`, `query`, `recover`) is per-user mutable state and is not shared.

## Features

`fast-kernel` enables `KernelProfile::Fast`: threaded row blocks over the same kernel,
bit-equal to `Reference`, reported separately (`Profile::Fast`). Products under 2^20 words
of `D` per thread run as one call on the calling thread; the worker count is resolved once.

## Tests

Unit and ported tests run with `cargo test -p keyword-pir-lwe --all-features`. The seven
paper-scale `noise_margin_*` probes are `#[ignore]`; run them in release, one at a time:
`cargo test -p keyword-pir-lwe --release -- --ignored noise_margin`. Four are LanePIR's port-fidelity
probes (canonical FrodoPIR cells at kappa 9, a cliff at 11); three probe the shipped centered
FrodoPIR shapes of the AWS run (`lanepir-f` and `risepir-f` at kappa 10, `kpir-hash-f@256` at 11,
clean at the recipe kappa and a cliff two bits above it).

## DoublePIR (`DoublePir`)

`DoublePir` is DoublePIR (Henzinger, Hong, Corrigan-Gibbs, Meiklejohn, Vaikuntanathan, USENIX Security 2023, Section 5;
ePrint 2022/949; citation key `henzinger2023onesimple`), ported from `ahenzinger/simplepir` @ e9020b0 (MIT) into
`src/double/` next to `LwePir`, which it does not touch. It implements `IndexPir` only (`Caps::NONE`): the second level
decodes the first-level answer, so answers do not add and the answer is not `y = x . DB`. `kernel.rs` (`pir.c` and
`matrix.go`), `protocol.rs` (`double_pir.go`) and `params.rs` (`params.go`, `database.go`) are ported files; `bounds.rs`
(Theorem E.1) and `wire.rs` are written for the framework.

| parameter | value | source |
|---|---|---|
| ciphertext modulus `q` | `2^32` (`u32` wrapping) | paper Appendix E.1, `params.csv` `log(q)` |
| error | discrete Gaussian, sigma = 6.4; uniform secret | paper Appendix E.1, `params.csv` `sigma`; the samplers are `Simple`'s |
| LWE dimension `n` | `DoublePir::DEFAULT_LWE_DIM = 1088`, `with_lwe_dim(n)` | D145: the smallest multiple of 64 with a full lattice-estimator minimum of at least 128.5 bits (129.44; `docs/security/results.md` section 2.4). The paper and `params.csv` use `n = 1024` (`log(n) = 10`, Section 4.2), which the same estimator puts at 121.53 |
| plaintext `p` | `2^kappa`, `kappa` in `1..=10` | the caller's; the reference picks a non-power-of-two `p` from `params.csv`. The packed database holds three 10-bit entries per word (`Basis = 10`, `Squishing = 3` in `database.go`), so `p <= 2^10` |
| digits `delta` | `ceil(32 / kappa)` | `params.go`, `delta()` |
| `Delta` | `2^(32 - kappa)` | `params.go`, `Delta()` |
| database `(l, m)` | `l * m >= N w`, `w | l`, `m >= 64 n` | `database.go` `ApproxDatabaseDims`, `COMP_RATIO = 64` in `double_pir.go` |
| `X` | `w` (a record is `w` rows of one column) | `SetupDB` sets `X = Ne` |

Layout: cell `i` is the `w` rows `(i / m) w ..` of column `i % m` of the `l x m` database, so the arrangement is
`rho = l / w` rows, `L = m` lanes, width `w` and the index bound is `rho * m` (indices in `[N, rho m)` read zero
padding). `plan(shape)` computes `(l, m)` from `N`, `w` and `n` alone (law I4). The matrices `A1` (`m x n`) and `A2`
(`l/w x n`) are expanded by ChaCha20 from `ctx.seed().derive("lwe/double-a1")` and `("lwe/double-a2")`.

### Sizes (bytes, asserted against the wire)

With `delta = ceil(32 / kappa)`, `rho = l / w`, `m3 = ceil(m / 3)`, `rho3 = ceil(rho / 3)`:

| quantity | size |
|---|---|
| query | `4 (m + rho)`: `q1` and `q2`, unpadded (`encoded_len` adds two 4-byte counts) |
| answer | `4 delta w (2 n + 1)`: `h1` (`delta w x n`), `a2` (`w n delta`), `h2` (`delta w`); three counts |
| hint `H2` | `4 w n delta n` |
| public | `84 + 4 w n delta n` (20-byte header with flavor 3, two 32-byte matrix seeds, hint); one count |
| server resident | `4 (l m3 + w n delta rho3 + 3 n rho3)`: packed database, packed `H1'`, transposed padded `A2` |
| client resident | `4 (m + rho) n + hint` while `A1` and `A2` are resident |

The hint grows with `w` (the reference runs the scheme once per element of a record: `X = Ne`); at `w = 235`, `kappa = 9`,
`n = 1088` it is 4.45 GB. At `w = 918` it is `918 * 1088 * 4 * 1088 = 4,346,707,968` words (17.4 GB), above the `u32`
word count of the wire (4,294,967,295), so `plan` and `setup` refuse it (`TooLarge`) at the default `n`; at the paper's
`n = 1024` it was 3,850,371,072 words (15.4 GB), which `plan` reported and `setup` refused under `Limits::DEFAULT` (2^31
words). Work per run of Answer: `l m + delta l (2 n + 1)` multiply-adds, on a packed database of `l m3` words.

### Correctness bound

`Plan.bounds.paper` (label `gaussian`) is the union bound of the proof of Theorem E.1 (Appendix E.2), for a record of `w`
elements: `w` first-level reads over rows of length `m` and `w delta (n + 1)` second-level reads over rows of length
`l / w`, each tail `2 exp(-Delta^2 / (2 sigma^2 p^2 r))` for a row of length `r` with entries in `[-p/2, p/2)` (the
centered Gaussian tail of the table above). For `w = 1` and `l = m` it is the paper's equation (3),
`(delta (n + 1) + 1) 2 exp(-Delta^2 / (2 sigma^2 p^2 m))`. `delta_lin = delta` (one Answer decodes the reads of one record
and nothing else); `bounds.alt` is `None`. At the rows of `params.csv` (`n = 1024`, `l = m = 2^(log m)`) the largest `p`
with failure at most `2^-40` is `p_double` or `p_double + 1` (test
`params_csv_double_rows_agree_with_the_bound`); the paper's table after Theorem E.1 (`p = 929, 781, 657, 464, 328, 231` at
`N = 2^26 .. 2^42`) meets `2^-40` and `p + 2` does not. The `params.csv` agreement tests stay at an explicit `n = 1024`. At `N = 10^6`, `kappa = 9`, `n = 1088`: `-59.0` at `w = 235`
(`l = 3525`, `m = 69632`); at `w = 918` the plan is refused (above). The previous default `n = 1024` gave `-63.3` at
`w = 235` (`l = 3760`, `m = 65536`) and `-61.3` at `w = 918`.

### LWE samples (for the security estimate)

Level 1 exposes `m` samples (the rows of `A1`, one query `q1 = A1 s1 + e1 + ..`), level 2 exposes `l / w` samples (the rows of
`A2`); each query uses a fresh secret per level. At `N = 10^6`, `n = 1088` and `w = 235` it is `m = 69632` and `l / w = 15`.

### Security claim

`PirInfo.security` is `128 bits` with the assumption string `LWE, lattice-estimator 7d59f86 full (MATZOV) 129.4 bits at
n = 1088 (D145)`, exactly for the default `n = 1088` and `None` for any other `n` (as D105 does for `LwePir`). The number is
the minimum over all attacks of malb/lattice-estimator at commit 7d59f86 for `q = 2^32`, error sigma = 6.4, secret in normal
form, `m = 2^17` samples (the estimate does not depend on `m` between `2^16` and `2^17`): `docs/security/results.md`
sections 1 and 2.4, script `docs/security/estimate.py`. The paper's `n = 1024` is 121.53 bits and carries no claim. The
second level uses the same `q`, sigma and `n` with fewer samples (`l / w`); the estimate covers the LWE problem at that
`n`, not the paper's argument for composing the two levels.

### What is not ported

Batching (`batch_index`, the list of second-level queries), the packing branch of `Num_DB_entries`, the compressed-state
variants, the benchmarks and the Go samplers; `PickParams` (the non-power-of-two `p`). Threads: setup is single-threaded.
`client_init` expands `A1` and `A2` on the first query under `Limits::DEFAULT`; `client_init_with_limits` sets another. The
secrets of a query state are wiped on drop and no `Debug` prints them.

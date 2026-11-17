# Bench: the measurement contract, the CSVs and the commands

`keyword-pir-bench` is the only crate that produces contract numbers (D37). The CLI crate has no Criterion
dependency; the paper CSV sink needs a proof that only `measure::criterion_contract` can mint. Decisions: D13,
D34, D36, D37, D40, D45, D46, D51, D65 to D70, D74, D81, D83. Server work is described as "Answer runs k times,
each on a database of N cells".

## Targets and subcommands

Bench targets (`harness = false`), run as `cargo bench -p keyword-pir-bench --bench <name> -- <flags>`:

| Target | What it does | Flags |
|---|---|---|
| `answer` | one contract row in `answer.csv`: setup with the parallel twins (untimed), self-check of 16 present and 16 absent keys, size assertion of every message, pool of 64 keyword queries, then Criterion | `--recipe <variant>` |
| `setup` | three single-threaded wall-clock trials with their phases, one row per trial in `setup.csv` | `--recipe <variant> --trials 3` |
| `kernel_parity` | the typed Sigma_lane `answer` against the PIR's own `answer` on the same matrix, gate 3 percent, measured typed, PIR, PIR, typed (the ratio of the pooled means); it exits 1 on FAIL. A manual author step, never run in CI | `--recipe lanepir-f@256` |

The recipe is dispatched through `keyword-pir-zoo`, so the timed call is the typed `K::answer`. For a Sigma_hom
recipe the timed closure is `d` partial answers plus the aggregation (D70); the aggregation alone is measured next to
it with the calibrated harness (`agg_*` columns), on inputs that a full `Answer` has just produced (the `d` partial
answers are recomputed for every input, untimed: cloning one set would warm the caches differently and change the
published `Agg` time, so it is not done). The Sigma_part time of the same shape is the row of the matching
`ibff-*` recipe.

The binary `keyword-pir-bench` is on no `PATH`: run every subcommand below as
`cargo run --release --locked -p keyword-pir-bench -- <subcommand> <flags>`. Exit codes: 0 ok, 1 error, 2 usage, 3 pin drift, 4 `report --verify` failed, 5 `drift` FAIL, 6 the
expansion gate alone failed (the `keyword-pir` CLI has its own codes, `docs/cli.md`).

| Subcommand | Output |
|---|---|
| `list [--format table\|json\|sh]` | the recipes and variants; `sh` prints the bash 3.2 arrays `KWPIR_T2_VARIANTS` (23), `KWPIR_T3_VARIANTS` (12), `KWPIR_SETUP_VARIANTS` (4), `KWPIR_DEV_VARIANTS`, `KWPIR_MOCK_VARIANTS`, `KWPIR_PAPER_RECIPES` and nothing else |
| `params [--recipe .. --tag .. --tables 2,3]` | `params.csv`: plans only, nothing allocated, no Setup |
| `pins [--write \| --verify-only]` | writes missing pins, verifies the rest, exit 3 on drift. Paper scale: into the recipe's `[expect."<variant>"]` block by a text patch (comments kept). `--dev`, `--m`: into `<results>/pins.dev.toml` |
| `expand` | `expansion.csv`: smallest rho placing every key, lanes {1,2,4,8,16,33,66,128}, any-lane and hash-lane, `single` only at L = 1 (D70); `--dev`: m = 16384, lanes 1,4,16, seeds 1..2 |
| `appb` | `appb.csv`: keys whose BFF probes share a lane of a row-major layout (`--lanes 69 --seeds 1..3`); `--dev`: m = 20000, lanes 7 |
| `setup` | as the `setup` bench target |
| `report` | the report generator, read from the final paper's contract (`docs/paper-numbers.md`, D125): `tables.tex` (the bodies of Tables II to IV), `setup.tex` (Table V and the phases), `summary.md`, `est-map.md`, the figure data and, when `baselines/` exists, the drift table, from the CSVs. `--table2-from` is the directory whose `answer.csv` feeds Tables II to IV (rows are selected by recipe, whatever their `table` tag); its `expansion.csv`, `appb.csv` and `params.csv` feed the expansion study, Appendix B and the plan columns when they exist. `--setup-from` names a directory whose `setup.csv` feeds Table V and is repeated for several instances (the paper run: 256 B and 1024 B); `--table3-from` is the earlier two-machine layout (a second `answer.csv` directory whose rows join the first). `--paper FILE` compares the contract's hash with the paper's `main.tex` and warns when they differ. `--verify` exits 4 on a contract violation, a missing or incomplete row, pin drift or a failed gate, 6 on the expansion gate alone (`--figure-baseline`). `--session` compares the session of two run ids, the part before the first `+`. `summary.md` lists the directory of each input |
| `drift` | optional: drift of the native rows against the authors' code at the native configurations (a pair of another configuration is a SKIP row); exit 5 on FAIL, on an unreadable file or when nothing was compared. The paper run had no authors' code, so it has no drift table |

Scale flags (all subcommands that run a recipe): `--dev` is `m = 8192` with 32-byte values; `--m` and `--value-bytes`
override either. A rescaled run (a value size alone, and a seed override, included) has `table = dev` and `dev = 1`, and its pins live in
the results-directory cache `pins.dev.toml`, keyed by `variant#m#vb#seed`; the recipe's `[expect]` block is read and
written only for the recipe as written at `m = 10^6`. A `KWPIR_TABLE` that is not `t2`, `t3`, `setup` or `dev`, or that
names a table for a recipe that feeds none, and a `KWPIR_SETUP_THREADS` that is not a whole number of at least 1, are
errors. `--recipe` cannot be combined with `--tag` or `--tables`.
`--recipes-dir` (default `recipes`) is where paper-scale pins are written; the embedded copies are used if it does
not exist. `--max-mem-gb` sets the pre-flight ceiling (default 90 percent of RAM).

## The measurement contract (D40)

Criterion `=0.5.1` (default features off, `cargo_bench_support`), one `bench_function` driven by `iter_custom`, 100
samples, 3 s warm-up, 5 s measurement, throughput `Elements(1)`, `black_box` on every input and output. Each
`iter_custom` call pushes one ns/iteration sample, warm-up calls included (bug-compatible with the baselines), so
`answer_mean_ns` is the mean over all pushed samples and `answer_meas_mean_ns` the mean of the last 100. The report
warns when they differ by more than 2 percent.

Before any timer starts: the self-check runs 16 present keys (evenly spaced over the store) and 16 absent keys end to
end and aborts on a wrong value (`--selfcheck-keys` is at least 1); the payload bytes of every query and answer of the
self-check, the absent keys included, and of the public parameters are asserted equal to the built cost report
(`SizeMismatch`, D51); the correctness bound is gated on both `delta` and `xi` against the recipe's `delta_target`; the pins are verified (`PinDrift`, exit 3); the process is
checked to have one thread on Linux.

Any override clears `contract` and names its reason in `non_contract` (`;`-joined): `--samples`, `--warmup-secs`,
`--measurement-secs`, `--seed`, `--selfcheck-keys` (other than 16), `--allow-debug`, an unpinned paper-scale recipe
(`--allow-unpinned`), an insecure MockPir arm (`insecure`). The bench adds the reasons `dev` (a scale flag, or a recipe
not at the paper scale), `fast` (the fast profile), `threads` (the CPU time of a timed region exceeded its wall time,
Linux), `build` (the binary was built with codegen `RUSTFLAGS` or `CARGO_PROFILE_*` variables; lint flags such as
`-D warnings` do not count) and `no-security-claim` (an LWE dimension or centering the PIR makes no security claim
for). The report reads only rows with `contract = 1`, `path = typed`, `insecure = 0` (D36); `report --dev` also reads a
`table = dev` row whose only reason is `dev`.

`ContractToken` is a tuple struct with a private field inside `measure`; `Measured` owns one and keeps its verdict,
knobs and statistics private behind getters. `PaperSink::append` takes a row together with its `Measured` and refuses a
non-contract proof, a `dyn` or insecure row, and a row whose knob and timing columns (`Measured::columns`) differ from
the proof's. `PlainSink::append` takes every other row and refuses an `answer` row that claims `contract = 1`.

## CSV files (append-only, header checked on every open)

A header is generated from `keyword_pir_recipe::result::columns` (`schema/*.v1.toml` describe the same columns). No
field is quoted: a `,` in a variant id or an adapter expression is written `;` (D81 (1)). A row and its newline are one
write, a new file is created exclusively with its header in one write, and a file that does not end in a newline (a
writer killed in the middle of a row) is refused before the next row is glued to it.

* Provenance, 16 columns, every row: `bench, recipe, variant, config, schema, table, run_id, git_commit, machine,
  rustc, rustflags, target_features, setup_mode, profile, path, insecure`. `config` is the first 12 hex digits of the
  recipe hash.
* `answer.csv` (77 columns): provenance, configuration (`construction, pir, adapter, shape, value_bytes, m, d, f,
  kappa, w, n, rho, omega, lanes, beta, eta, l0, cells_total, dev, contract, non_contract, seed`), measurement
  (`pool, selfcheck_*, sample_size, warmup_s, measurement_s, samples_total, answer_{mean,min,max,stddev,median}_ns,
  answer_meas_{mean,stddev}_ns`), `agg_*` (Sigma_hom only), cost (`num_queries, num_answers, query_bytes,
  answer_bytes, hint_bytes, public_bytes, map_bytes, answer_runs, cells_per_run, cells_touched, work_factor,
  expansion, log2_delta_pi, delta_form, log2_delta_r, log2_xi_r, delta_target, basis`) and `db_digest, hint_digest`.
  `hint_digest` is the SHA-256 of the encoded public parameters (they contain the hint); `db_digest` is blank in
  answer rows. The schema is frozen (v1): what the CSVs have no column for is in `run.json` (below). `basis` is `pinned` when the pins were verified, else `fit`.
* `setup.csv`: provenance, configuration, then `trial, trials, fit_s, place_s, solve_s, peel_s, hint_s, encode_s,
  total_s, db_digest, hint_digest, attempts, selfcheck`. `encode_s = fit + place + solve + peel`; `hint_s` covers the
  PIR's `lift`, `expand` and `hint` records; `total_s` is one `Instant` around the whole `Setup` call, on a
  materialised store: the synthetic values are built once, untimed, before the trials (the bytes are those of the
  generating store, `tests/setup_store.rs`), so `total_s` excludes the generation of the values and setup rows made on
  this code are not comparable with `results/aws-20261011` by that amount (about 1 percent of a setup at small scale).
  `db_digest` is the SHA-256 of the relaxed database of one untimed encode for (config, store, seed), identical on every
  row of a run by construction; `hint_digest` is computed per trial from that trial's own public parameters and is the
  determinism check of the timed trials (SETUP-DET): a failed check writes no row. What `solve` covers depends on the
  adapter (`src/phases.rs`: for `LanePlacement` the fingerprints and the record encoding run outside every phase, so
  they are in the remainder of `total_s`, the paper's "other"). The phase names keep their published meaning (D121). The duplicate-key pass is not a phase
  of its own: it runs inside `place` for `HashBins` and `Mphf` and outside every phase for `Scf`, `Pla` and the
  template.
* `params.csv`: provenance, configuration, cost (basis `analytic`), `p, sigma, log2_fp_present, log2_fp_absent,
  log2_delta_col, pin_rho, pin_lanes, pin_status`. `log2_delta_col` is blank.
* `expansion.csv` and `appb.csv`: provenance and the study columns (`policy, m, beta, eta, lanes_requested,
  lanes_used, seed, rho, expansion, search_*, steps_per_key, last_lane_fill, max_lane_load, min_lane_load, wall_s,
  jobs`; for `appb`: `m, arity, seed, array_len, w, lanes, same_lane, expected_same_lane, same_row, lane_or_row,
  wall_s, jobs`). `appb.csv` is a fifth schema local to this crate.
* `run.json`: the sidecar (`keyword-pir/run/v1`): provenance of the first writer and, per variant, the recipe hash,
  its canonical resolved form, the pin state and whether every row met the contract (those keys are unchanged). A
  `runs` list holds one record per run, so a dev and a paper-scale run of a variant, or an `answer` and a `setup` run,
  all survive, each with its own `run_id`, `git_commit` and `utc`: `bench`, `variant`, `table`, `hash`, `m`,
  `value_bytes`, `dev`, `contract`, `non_contract`, `threads_check` (`single`, `violated`, or `unchecked` where the CPU
  time cannot be compared: not Linux), `cpu_affinity` and `governor` at the start of the run (`unknown` where
  unreadable), `build` (`rustc -vV`, the encoded `RUSTFLAGS`, `OPT_LEVEL`, the target and its full feature set and the
  `CARGO_PROFILE_*` variables, captured by `build.rs` at compile time), for `answer` runs of an LWE PIR
  `kernel_rows_per_pass` and `kernel_omega` (the Answer kernel's dispatch arm for the answer width, which differs
  between x86-64 and aarch64), and for `setup` runs `other_s`, per trial the seconds of the phases under other names
  (for example `interleave`). A sidecar without `runs` (the archived ones) still reads. For a client-keyed PIR
  (`Caps::CLIENT_KEYS`, D144) the planned and built cost maps also carry `upload_bytes`, the one-time key upload at setup;
  the CSVs have no column for it (schema v1 is frozen), and a PIR without the flag writes no such key. The `drift` list of
  the sidecar then has an `Exact` `upload_bytes` row too (`CostReport::drift`), again only for a client-keyed PIR.

## Pins

Pin keys: `n_cells, rho, lanes, map_bytes, expansion` (`rho` and `lanes` for linear adapters only). `pins` finds them
with the adapter alone (fit, place, solve, peel; no PIR setup, `BenchKeyword::probe_shape`), which is what
`answer` re-derives from the built instance. A pin block with none of those keys (an empty block, or candidate keys
such as `b_max` only) is no pin: the run is unpinned; a block that lacks facts the adapter fixes is used and reported
on stderr. `pins` lists a variant that fails as its recipe expects (`expect_failure`) and goes on. A paper-scale recipe without pins refuses to run unless
`--allow-unpinned`. The recipes of the AWS run (D115) carry their paper-scale pins; the others keep every block empty until the author's first run of them.

## The expansion gate baseline (D70)

`docs/data/e2_expansion.paper.csv` is the figure data the paper has today, copied byte for byte on 2026-10-11 from
the paper's own figure data (identical to `crates/bench/bench/tests/fixtures/golden/e2_expansion.csv`; sha256
`514019a6a64b87e8d3359a0e3201c25f5218a7e8467bf4915f1d618d34347d56`). The final paper's Figure 7 plots it, and the
paper says it is "from an earlier run of the placement alone". **Provenance.** The file predates this repository:
it was produced by the placement-lanes experiment of the earlier LanePIR work, outside this repository, with the
settings the paper states (`m = 10^6`, `beta = 128`, `eta = 4`, five seeds). The repository holds no run that
produced it, and neither the producing code revision nor the seeds are recorded in it, so the figure, `ONE-RIBBON`
1.037, `ANY-RANGE` 1.009 to 1.013 and `HASH-RANGE` 1.03 to 1.05 of the paper cannot be traced to a keyword-pir
result. The AWS run had no `expand` step (D115), so no `expansion.csv` is archived. The `expand` subcommand, with the
settings above, is the way to produce a keyword-pir `expansion.csv`; `report --figure-baseline
docs/data/e2_expansion.paper.csv` then checks that a new `e_mean` lies in `[e_min - 0.005, e_max + 0.005]` of the old
line (exit 6 otherwise). That gate has not been run against a keyword-pir `expansion.csv`; the claim test of the
figure (`docs/math/fig-expansion.md`) checks the shape of the curves, not these numbers. One keyword-pir run of the claim
test at `m = 2^20` is recorded in `docs/data/fig_expansion.keyword-pir.csv` (means only, not an `expansion.csv`, and
not the paper's figure data). The command is
`reproduce-paper.sh --only expansion` or `expand` by hand (`REPRODUCIBILITY.md`, section 11).

## What the author runs (nothing here runs during development)

```
# shorthand for the binary (it is on no PATH)
BB="cargo run --release --locked -p keyword-pir-bench --"
# once, on the laptop: write the pins into recipes/*.toml, review, commit, tag
$BB pins
# a variant (cargo runs a bench target in the package directory, so a relative default `results/` would land in
# crates/bench/bench/results: point every command at one directory)
export KWPIR_RESULTS_DIR=$PWD/results
cargo bench -p keyword-pir-bench --bench answer -- --recipe lanepir-s@256
cargo bench -p keyword-pir-bench --bench setup  -- --recipe lanepir-f@256 --trials 3
cargo bench -p keyword-pir-bench --bench kernel_parity -- --recipe lanepir-f@256
$BB expand && $BB appb
# smoke / rehearsal (minutes; MockPir needs --features mock)
$BB pins --dev && $BB params --dev
```

`scripts/reproduce-paper.sh` drives these steps for the optional two-session pipeline, and `scripts/cloud/run-set.sh`
ran the paper run (`REPRODUCIBILITY.md`, sections 3 and 11). The manual gates (kernel parity within 3
percent, the LanePIR A/B at 5 percent on the square shape and 10 percent on the tall one) cannot run in CI.
The comparison with the raw `matvec_accumulate` loop needs a crate-private item of `keyword-pir-lwe`; `kernel_parity`
therefore compares the typed `answer` with `IndexPir::answer` of the same PIR, and the comparison with LanePIR is
made by running both benches in one session.

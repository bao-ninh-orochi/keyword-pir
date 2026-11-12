# Paper numbers

The contract between the paper (`paper/final/main.tex`, the evaluation of Section
VIII and Appendix E) and the pipeline: every number or sentence-level claim the
paper prints has a stable **ID**, and this document says where its value comes
from. The report generator (`keyword-pir-bench report`, library
`keyword_pir_bench::report`) recomputes every ID from the bench CSVs, writes
`tables.tex` and `setup.tex` (the bodies of Tables II to V), `est-map.md` (ID,
value, paper location) and audits each recomputed value against what the paper
prints. Where this document and the code disagree on meaning, the document wins.

**This document never carries a measured value.** The *Current* column is the
string the final paper prints: `paper/final/main.tex`, 3070 lines, sha256
`1aa7436a7c15f150b3e46c4deedb428029058ac08fc9025f18b4443055988a33` (the constants
`PAPER_SHA256` and `PAPER_LINES` of `report/ids.rs`). The prose audit reports PASS
if the recomputed string equals it and DIFFERS otherwise. A *Current* that is a
phrase ("half") is compared by eye (`PROSE`); `none (new)` marks an ID the paper
does not print. The *Paper location* column names a section, table or figure, not a
line, because lines move. When the paper changes, `report --paper PATH/main.tex`
warns (`PaperMismatch`) that its hash is not the recorded one: re-read the paper,
re-extract the tables and update the *Current* strings (see below), then the
constants.

**Reproducing the paper's tables.** On the archived paper run (`results/aws-20261011`,
tag `aws-run-1`, D115) the report prints every cell of the final Tables II to V
(`tests/report_paper.rs` compares `tables.tex` and `setup.tex` with
`tests/fixtures/paper_final_tables.tex`, the paper's own rows), and `--verify`
passes:

```
A=results/aws-20261011
cargo run --release --locked -p keyword-pir-bench -- report --results-dir $A \
  --table2-from $A/kwpir-a/aws-answer \
  --setup-from $A/kwpir-a/aws-setup-256 --setup-from $A/kwpir-b/aws-setup-1024 \
  --paper ../paper/final/main.tex --out-dir report --verify
```

The answer directory holds all 26 variants (tagged `t2`, D115): each table takes its
rows by recipe, not by tag. The setups of the two value sizes ran on two instances;
`--setup-from` is repeated, once per directory. One audited claim does not hold:
`CLIENT-RATIO` (the paper says the client does 4.4 times fewer multiplications for
LanePIR-F than for the layout; the rows give 4.46, which prints 4.5).

The tables of the paper are extracted by
`crates/bench/bench/tests/fixtures/extract_paper_tables.py PAPER` (rows joined,
whitespace normalised; `--ids` also prints the `T2` to `T5` lines of `SPECS`).

The ID tables in section 3 are generated from `SPECS` in
`crates/bench/bench/src/report/ids.rs` (exposed as `paper_ids()`); a test fails when
they drift apart and `KWPIR_BLESS_IDS=1 cargo test -p keyword-pir-bench --test
report_ids` rewrites them. A second test expands the patterns of this file and
asserts that the ID set equals the code's. The report goldens are blessed
separately, with `KWPIR_BLESS=1`.

## 1. Conventions

- **Row selection (design 09 section 8).** Only rows of the `answer` and `setup`
  benches with `contract = 1`, `path = typed` and `insecure = 0` reach a table; a
  blank or unparseable flag excludes the row, with its own reason in `summary.md`
  (a hand-edited CSV never gets in by leaving a flag out). A row that claims
  `contract = 1` but does not meet the numbers of the measurement contract is a
  violation, not a table row: for an answer row 100 samples, 3 s warm-up, 5 s
  measurement, rustc 1.85.0, `RUSTFLAGS` none, target features `sse2`, `neon` or
  `none`, and the paper's LWE dimension (`n = 1275` for `simple`, `1566` for
  `frodo`: any other `n` has no security claim); for a setup row the toolchain and
  `n`. Per `(recipe, variant, machine, table)` the latest `run_id` is kept and its
  repeats are averaged; the checks of a cell run on the cell that is kept: repeats
  must agree exactly on `query_bytes`, `answer_bytes`, `hint_bytes` and
  `expansion`, and one cell never mixes the `reference` and `fast` profiles. A
  variant with rows from two machines takes the latest run (the first machine in
  name order on an equal id) and warns. Setup needs trials 1, 2, 3 of `trials = 3`,
  `setup_mode = reference` and equal digests.
- **Which run feeds which table.** Tables II to IV read the `answer.csv` of
  `--table2-from` (and, in the earlier two-machine layout, of `--table3-from`, whose
  rows join them); Table V reads `setup.csv` from every `--setup-from` (without it
  `--table3-from`, else the results directory); `S-*` constants read the analytic
  `params` rows and fall back to the answer rows; the other groups read the run of
  their own step (`expand`, `appb`). All rows of one report should come from one git
  tag (`CommitMismatch` warns). A table without a source directory is not
  requested, and `--verify` does not ask for its rows. `--verify` expects the 26
  variants of the paper run (`Expected`): 13 rows at 256 B and 1024 B, `,d3` for
  the BFF constructions.
- **Variant ids (D65).** `<base>@<value_bytes>[,d<arity>]`. In a CSV field the
  comma is written `;` (`kpir-kvs-f@1024;d3`, D81 (1)); the report maps it
  back. `@256` is the default value size.
- **Units.** Decimal SI: kB = 10^3 B, MB = 10^6 B. Sizes are `payload_len`
  (D51), 4 B per element of `Z_q`, asserted equal to the bytes of the messages
  built.
- **What a table cell is.** `query` and `answer` are `query_bytes` and
  `answer_bytes` in kB, `hint` is `hint_bytes` in MB, `time` is `answer_mean_ns` in
  ms, `e` is `expansion`, `kappa`, `w`, `N` are `kappa`, `w`, `cells_total`. The
  matrix of one index PIR query has `rho = query_bytes / (4 q)` rows and
  `omega = answer_bytes / (4 a)` columns, with `q = num_queries` and
  `a = num_answers`; `work` is `answer_runs * rho * omega` elements of `Z_p`, in
  millions (the multiplications of the server's `Answer` runs for one keyword
  query); `d or L` is `L = lanes` when the row has lanes and `d = num_queries`
  otherwise; `log2 delta_PIR` is `log2_delta_pi`. Table V is the mean and the
  sample standard deviation (n - 1) of `total_s` over the three trials, the hint
  share is the mean `hint_s` over the mean `total_s`, and the phases of LanePIR
  are the means of `fit_s` (the search for rho), `place_s`, `solve_s`, `hint_s`,
  with `other` the rest of `total_s`.
- **Print rules (`report/print.rs`, `fmt.rs`, D40).** Golden-tested on every
  example the paper prints; the tier of a size is taken on the rounded value.

  | Quantity | Rule | Example |
  |---|---|---|
  | size, work (kB, MB, M elements) | under 10 two decimals; 10 to under 1000 one decimal; 1000 and over an integer, with a thin space `\,` in LaTeX | `3.39`, `196.6`, `13\,566` |
  | time (ms), setup (s) | one decimal at every magnitude | `134.2`, `462.8` |
  | expansion | three decimals (two in prose that prints two) | `1.130` |
  | ratio | two decimals | `2.98`, `3.00` |
  | multiplier | under 10 one decimal, else integer | `4.5`, `22` |
  | percent | one decimal in prose that prints one, else an integer | `14.2`, `85` |
  | `log2` bound | one decimal | `-278.1` |

  Bold marks, per shape block and numeric column, every row whose exact value
  equals the exact minimum (the paper: "on exact bytes": `121.2` of KPIR^index is
  bold, the `121.2` of KPIR^hash is not). In `summary.md`, `est-map.md` and the
  audit the values are plain digits (`13566`); `est-map.md` adds a LaTeX column
  with the thin spaces.
- **Status.** `measured` (read from a column), `derived` (a ratio, range or
  comparison of measured values), `analytic` (from `plan` or a formula, no
  timing), `literature` (quoted, no pipeline value: `S-Q`, `S-BYTES`,
  `BFF-E-RANGE`, `KPIR-HASH-E`).
- **Steps.** `params`, `table2`, `table3`, `expansion`, `appb`, `setup` are
  `scripts/reproduce-paper.sh` steps; `baselines`, `report` and `drift` consume
  them. The AWS run (D115) used `scripts/cloud/run-set.sh` instead and ran neither
  `params`, `expansion`, `appb`, `baselines` nor `drift`, so their IDs are NOT RUN
  on it (the figure of the expansion is "from an earlier run of the placement
  alone", as the paper says).
- **Correctness target (D69, D119).** The recipes of the AWS run set
  `delta_target = -40`, so the bench refuses any row above it; every row reports
  `log2_delta_pi` and names the `delta_form` (`paper`, the Bernstein tail for a
  ternary error, D117). The text never calls the form "App. C". `kappa` is per
  variant (D118): 10 for `risepir-f` and `lanepir-f`, 11 at 256 B and 10 at
  1024 B for `kpir-hash-f`, 9 elsewhere.
- **Pins (D74, D81 (4)).** The `S-RHO-*` and `S-L-*` values, and every other
  value a recipe pins in `[expect."<variant>"]` (`rho`, `omega`, `lanes`, `w`,
  `cells_total` or `n_cells`, `expansion`), are compared with the rows:
  `report --verify` fails on a difference. The pins come from `--recipes-dir`
  (default `recipes`); when that is not a directory the pins of the recipes
  embedded in the binary are compared, so a run from another working directory
  checks them too. The `pins` step writes missing pins on the author's first run
  and exits 3 on drift afterwards.
- **Incomplete rows.** A selected row that lacks a column its cell needs (blank
  or not a number in some repeat) is not printed as a dash: the table says
  `incomplete` and `--verify` fails with `IncompleteRow`, naming the column.
- **Server cost wording (D31).** State the server's work by runs: "the server
  runs `Answer` k times, each on a database of N cells". Never say that `Answer`
  runs over the whole database, since `Setup` may preprocess it (the banned
  word is listed in `docs/decisions.md`).

### Baselines and the drift table

The final paper compares its own implementations only ("We thus compare
constructions, not code bases"), so the tables always print native rows. The
authors' code is kept as a validation step: `--baselines native|external|both`
(default `both`) only decides whether the drift table is computed when a
`baselines/` directory exists (`native` skips it). The earlier "Table III rule"
(a pair that failed the check printed the authors' number with a dagger) is
retired with the pre-AWS paper.

The real pairs are `KPI-S` (`kpir-index-s`), `RISE-S` and `RISE-F` (`risepir-*`,
compared with IKPIR at the native configuration, arity 2 and bucket 4, D110) and
`CHAL-F` (`chalamet-f`; the layout row has no external twin). Native and external
runs of a pair share a VM session (`--session` compares the session of the two
`run_id`s, the part before the first `+`: a resumed run appends `+r<UTC>`; a pair
whose baseline has no recorded run id fails the check). A pair is compared at a
size only when both rows exist and describe one configuration; otherwise its rows
are SKIP with the reason (`no native row for ...`, `no ikpir row at ... B`,
`configuration differs (D111)`: the KPIR-index selector keeps p = 2^8 at 1 kB,
the native recipe 2^9).

| Quantity | Tolerance | On violation |
|---|---|---|
| analytic query, answer, hint bytes (payload) | 0.1 percent; explained: Chalamet's bincode adds 8 B per `Vec` (up to 16 prefixes), and IKPIR's query and answer carry a 12 B header (8 B epoch + 4 B length), EXPLAINED when the payload agrees to 0.1 percent without it | FAIL (modelling bug) |
| expansion e | 0.5 percent | FAIL |
| answer time, both sizes (D70) | within 5 percent | WARN above 5, FAIL above 10 |
| kernel parity at equal width | 3 percent | manual author step (`REPRODUCIBILITY.md`) |

The IKPIR and Chalamet CSVs carry no hint (SKIP); IKPIR and Chalamet report a
`load_factor`, whose inverse is the expansion. The `drift` subcommand exits 5 on
a FAIL, on a file it could not read (including an answer directory without
`answer.csv`) and when nothing was compared.

### Exit codes of `report --verify`

0 clean; 4 a contract violation, a missing or incomplete row, pin drift, a CSV
that could not be read ("error reading <file>" in `summary.md`), a profile mix,
repeats that disagree, setup that is not trials 1, 2, 3 of three reference runs
with equal digests, or a session mismatch; 6 only the expansion gate (D70)
failed.

## 2. Column schemas

The CSVs are append-only; the header is fixed on the first write and checked on
every append; a field never contains `,` or a newline (D81 (1)). The columns are
defined once, in `keyword_pir_recipe::result::columns` (checked against
`schema/*.v1.toml`); the report reads them by name.

| CSV | Columns |
|---|---|
| `answer.csv` (77) | provenance (16): `bench, recipe, variant, config, schema, table, run_id, git_commit, machine, rustc, rustflags, target_features, setup_mode, profile, path, insecure`; configuration (22); measurement (14); `agg_*` (5, hom only); cost (18); digests (2) |
| `setup.csv` | provenance, configuration, then `trial, trials, fit_s, place_s, solve_s, peel_s, hint_s, encode_s, total_s, db_digest, hint_digest, attempts, selfcheck` (the report reads `fit_s` as the search for rho) |
| `params.csv` | provenance, configuration, cost, then `p, sigma, log2_fp_present, log2_fp_absent, log2_delta_col, pin_rho, pin_lanes, pin_status` |
| `expansion.csv` | provenance, then `policy, m, beta, eta, lanes_requested, lanes_used, seed, rho, expansion, search_evals, search_repairs, search_stable, steps_per_key, last_lane_fill, max_lane_load, min_lane_load, wall_s, jobs` |
| `appb.csv` (bench-local) | provenance, then `m, arity, seed, array_len, w, lanes, same_lane, expected_same_lane, same_row, lane_or_row, wall_s, jobs` (the report reads `same_lane`, `lanes`, `m`) |

Columns the report reads from `answer.csv`: `table`, `recipe`, `variant`,
`run_id`, `machine`, `git_commit`, `profile`, `path`, `insecure`, `contract`,
`non_contract`, `sample_size`, `warmup_s`, `measurement_s`, `rustc`, `rustflags`,
`target_features`, `pir`, `n`, `answer_runs`, `num_queries`, `num_answers`,
`cells_total`, `query_bytes`, `answer_bytes`, `hint_bytes`, `map_bytes`,
`public_bytes`, `expansion`, `answer_mean_ns`, `answer_median_ns`,
`answer_stddev_ns`, `answer_meas_mean_ns`, `agg_mean_ns`, `lanes`, `w`, `kappa`,
`log2_delta_pi`, `beta`, `eta`, `f`, `value_bytes`, `m`, `selfcheck_absent`
(`rho`, `omega`, `cells_touched` and `work_factor` are pinned or checked but not
read for a cell: see the derivations of section 1). Expansion rows have no `contract`
column; they are filtered on `path` and `insecure` only. The `min_lane_load`
column is not used for `ANYLANE-FULL`: the fill of the closed lanes is
`(m / rho - last_lane_fill) / (lanes_used - 1)`, averaged over the any-lane rows
with four or more lanes.

The authors' code feeds the drift table only. It is read from `<results>/baselines/` (`scripts/baselines.sh`):

| File | Columns the report reads |
|---|---|
| `ikpir/ikpir-server/ikpir_headtohead_server_answer.csv` | `backend, arity, bucket_size, value_bits, mean_qps, query_bytes, response_bytes, load_factor` (the native configuration, arity 2 and bucket 4 for RisePIR, D110; time = 1000 / `mean_qps` ms) |
| `kpir/kpir-index/kpir_headtohead.csv` | `value_bytes, plaintext_bits, mean_ans_ms, query_bytes, response_bytes, hint_bytes, map_bytes, expansion` |
| `chalamet/chalamet_server_answer.csv` | `value_bits, mean_qps, query_bytes, response_bytes, load_factor` |
| `baselines_provenance.csv` | `baseline, run_id` (the session check) |

## 3. The contract

`Current` is the string the final paper prints (`paper/final/main.tex`, see the
top). The variants are base recipe ids with their value size (`@256`, `@1024`)
and arity (`,d3`). Row infixes of the table IDs: `KVS-S`, `HASH-S`, `INDEX-S`,
`PART-S`, `RISE-S`, `LANE-S` on SimplePIR and `KVS-F`, `HASH-F`, `PART-F`,
`HOM-F`, `CHL-F`, `RISE-F`, `LANE-F` on FrodoPIR, for the recipes `kpir-kvs`,
`kpir-hash`, `kpir-index`, `ibff`, `risepir`, `lanepir`, `ibff-hom-f` and
`chalamet-layout-f`.

### Group S: constants (Sec. VIII-A)

<!-- BEGIN ids:S -->
| ID | Current | Paper location | Variants | Bench and column or derivation | Status |
|---|---|---|---|---|---|
| `S-M` | 10^6 | Sec. VIII-A | all paper recipes | `answer`: `m` | analytic |
| `S-VAL` | 256, 1024 | Sec. VIII-A | all | `answer`: `value_bytes` | analytic |
| `S-N-SQ` | 1275 | Sec. VIII-A | `lanepir-s@256` | `answer`: `n` | analytic |
| `S-N-TALL` | 1566 | Sec. VIII-A | `lanepir-f@256` | `answer`: `n` | analytic |
| `S-Q` | 2^32 | Sec. VIII-A | all | quoted: `q = 2^32` is a constant of `LwePir` | literature |
| `S-KAPPA` | 9, 10, 11 | Sec. VIII-A | all | the distinct `kappa` of the selected rows | measured |
| `S-SIGMA` | 6.4 | App. E | `lanepir-s@256` | `params`: `sigma` (blank on Frodo rows) | analytic |
| `S-BETA` | 128 | Sec. VIII-A | `lanepir-s@256` | `answer`, `params`: `beta` | analytic |
| `S-ETA` | 4 | Sec. VIII-A | `lanepir-s@256` | `answer`, `params`: `eta` | analytic |
| `S-F` | 64 | Sec. VIII-A | `lanepir-s@256` | `answer`: `f` | analytic |
| `S-W-256` | 235 | Sec. VIII-A | `lanepir-s@256` | `answer`: `w` | analytic |
| `S-W-1K` | 918 | Sec. VIII-A | `lanepir-s@1024` | `answer`: `w` | analytic |
| `S-L-S256` | 66 | Sec. VIII-A | `lanepir-s@256` | `answer`: `lanes` (pinned) | measured |
| `S-L-S1K` | 33 | Sec. VIII-A | `lanepir-s@1024` | `answer`: `lanes` | measured |
| `S-L-F` | 4 | Sec. VIII-A | `lanepir-f@256` | `answer`: `lanes` | measured |
| `S-DLIN` | below 2^-40 | App. E | `lanepir-*` | `params`, else `answer`: `log2_delta_pi` | analytic |
| `S-FPTERM` | -58.0 | App. E | `lanepir-*` | `params`: `log2_fp_present`, `log2_fp_absent` (the worst) | analytic |
| `S-E-BFF` | 1.130 | Sec. VIII-A | `kpir-kvs-s@256,d3` | `answer`: `expansion` | measured |
| `S-RHO-S256` | 15274 | Table IV | `lanepir-s@256` | `answer`: `query_bytes` / 4 q (pinned) | measured |
| `S-RHO-S1K` | 30537 | Table IV | `lanepir-s@1024` | `answer`: `query_bytes` / 4 q (pinned) | measured |
| `S-RHO-F` | 252526 | Sec. VIII-D, Table IV | `lanepir-f@256` | `answer`: `query_bytes` / 4 q (pinned) | measured |
| `S-PPR` | two seeds and six integers | Sec. VII | `lanepir-s@256` | `answer`: `public_bytes` plus the formula | analytic |
| `S-NRUNS` | 100 | Sec. VIII-A | all | `answer`: `sample_size` | measured |
| `S-CHECK` | 16 | App. E | all | `answer`: `selfcheck_absent`, `selfcheck_present` | measured |
| `S-BYTES` | 4 | Sec. VIII-A | all | quoted: 4 B per element of Z_q | literature |
| `S-MEDIAN` | 0.5 | Sec. VIII-A | all | worst `abs(answer_mean_ns - answer_median_ns) / answer_median_ns`, percent | derived |
| `S-RSD` | 2.5 | App. E | all | worst `answer_stddev_ns / answer_mean_ns`, percent | derived |
<!-- END ids:S -->

### Group T2: Table II (`tab:steps` = `tab:sota`)

The merged cost table: `q, a`, `e`, `work`, `query`, `answer`, `hint` at 256 B
and the time at 256 B and 1024 B. The IDs are `T2-<row>-{Q,A,E,WORK,QRY,ANS,HINT,T256,T1K}`.

<!-- BEGIN ids:T2 -->
| ID | Current | Paper location | Variants | Bench and column or derivation | Status |
|---|---|---|---|---|---|
| `T2-KVS-S-{Q,A,E,WORK,QRY,ANS,HINT,T256,T1K}` | 3 / 3 / 1.130 / 797.0 / 196.6 / 194.6 / 82.7 / 134.2 / 515.1 | tab:steps | `kpir-kvs-s@256,d3`, `@1024,d3` | `answer`, `table2` (the merged Table II) | measured |
| `T2-HASH-S-{Q,A,E,WORK,QRY,ANS,HINT,T256,T1K}` | 1 / 1 / 1.569 / 368.8 / 61.5 / 95.9 / 122.2 / 60.7 / 263.9 | tab:steps | `kpir-hash-s@256`, `@1024` | `answer`, `table2` (the merged Table II) | measured |
| `T2-PART-S-{Q,A,E,WORK,QRY,ANS,HINT,T256,T1K}` | 3 / 3 / 1.130 / 265.7 / 113.1 / 112.8 / 143.8 / 45.0 / 169.4 | tab:steps | `ibff-s@256,d3`, `@1024,d3` | `answer`, `table2` (the merged Table II) | measured |
| `T2-RISE-S-{Q,A,E,WORK,QRY,ANS,HINT,T256,T1K}` | 2 / 2 / 1.049 / 246.4 / 87.4 / 90.2 / 115.1 / 45.1 / 158.8 | tab:steps | `risepir-s@256`, `@1024` | `answer`, `table2` (the merged Table II) | measured |
| `T2-INDEX-S-{Q,A,E,WORK,QRY,ANS,HINT,T256,T1K}` | 1 / 1 / 1.180 / 277.4 / 61.3 / 72.4 / 92.3 / 47.3 / 204.2 | tab:steps | `kpir-index-s@256`, `@1024` | `answer`, `table2` (the merged Table II) | measured |
| `T2-LANE-S-{Q,A,E,WORK,QRY,ANS,HINT,T256,T1K}` | 1 / 1 / 1.008 / 236.9 / 61.1 / 62.0 / 79.1 / 40.6 / 148.9 | tab:steps | `lanepir-s@256`, `@1024` | `answer`, `table2` (the merged Table II) | measured |
| `T2-KVS-F-{Q,A,E,WORK,QRY,ANS,HINT,T256,T1K}` | 3 / 3 / 1.130 / 797.0 / 13566 / 2.82 / 1.47 / 139.7 / 466.1 | tab:steps | `kpir-kvs-f@256,d3`, `@1024,d3` | `answer`, `table2` (the merged Table II) | measured |
| `T2-HASH-F-{Q,A,E,WORK,QRY,ANS,HINT,T256,T1K}` | 1 / 1 / 1.492 / 286.5 / 61.5 / 74.5 / 116.7 / 49.6 / 225.7 | tab:steps | `kpir-hash-f@256`, `@1024` | `answer`, `table2` (the merged Table II) | measured |
| `T2-PART-F-{Q,A,E,WORK,QRY,ANS,HINT,T256,T1K}` | 3 / 3 / 1.130 / 265.7 / 4522 / 2.82 / 4.42 / 41.1 / 155.5 | tab:steps | `ibff-f@256,d3`, `@1024,d3` | `answer`, `table2` (the merged Table II) | measured |
| `T2-RISE-F-{Q,A,E,WORK,QRY,ANS,HINT,T256,T1K}` | 2 / 2 / 1.049 / 222.3 / 1049 / 6.78 / 10.6 / 33.0 / 138.0 | tab:steps | `risepir-f@256`, `@1024` | `answer`, `table2` (the merged Table II) | measured |
| `T2-HOM-F-{Q,A,E,WORK,QRY,ANS,HINT,T256,T1K}` | 3 / 1 / 1.130 / 265.7 / 4522 / 0.94 / 4.42 / 46.2 / 154.4 | tab:steps | `ibff-hom-f@256,d3`, `@1024,d3` | `answer`, `table2` (the merged Table II) | measured |
| `T2-CHL-F-{Q,A,E,WORK,QRY,ANS,HINT,T256,T1K}` | 1 / 1 / 1.130 / 265.7 / 4522 / 0.94 / 1.47 / 46.1 / 155.8 | tab:steps | `chalamet-layout-f@256`, `@1024` | `answer`, `table2` (the merged Table II) | measured |
| `T2-LANE-F-{Q,A,E,WORK,QRY,ANS,HINT,T256,T1K}` | 1 / 1 / 1.010 / 214.1 / 1010 / 3.39 / 5.31 / 31.8 / 131.7 | tab:steps | `lanepir-f@256`, `@1024` | `answer`, `table2` (the merged Table II) | measured |
<!-- END ids:T2 -->

### Group T3: Table III (`tab:eval-full`)

The costs at 1024 B: `T3-<row>-{QRY,ANS,HINT,E,WORK,TIME}`.

<!-- BEGIN ids:T3 -->
| ID | Current | Paper location | Variants | Bench and column or derivation | Status |
|---|---|---|---|---|---|
| `T3-KVS-S-{QRY,ANS,HINT,E,WORK,TIME}` | 387.6 / 385.6 / 163.9 / 1.130 / 3113 / 515.1 | tab:eval-full | `kpir-kvs-s@256,d3`, `@1024,d3` | `answer`, `table2`, 1024 B | measured |
| `T3-HASH-S-{QRY,ANS,HINT,E,WORK,TIME}` | 121.2 / 216.6 / 276.2 / 1.788 / 1641 / 263.9 | tab:eval-full | `kpir-hash-s@256`, `@1024` | `answer`, `table2`, 1024 B | measured |
| `T3-INDEX-S-{QRY,ANS,HINT,E,WORK,TIME}` | 121.2 / 165.2 / 210.7 / 1.363 / 1252 / 204.2 | tab:eval-full | `kpir-index-s@256`, `@1024` | `answer`, `table2`, 1024 B | measured |
| `T3-PART-S-{QRY,ANS,HINT,E,WORK,TIME}` | 226.1 / 220.3 / 280.9 / 1.130 / 1038 / 169.4 | tab:eval-full | `ibff-s@256,d3`, `@1024,d3` | `answer`, `table2`, 1024 B | measured |
| `T3-RISE-S-{QRY,ANS,HINT,E,WORK,TIME}` | 174.8 / 176.3 / 224.7 / 1.049 / 962.6 / 158.8 | tab:eval-full | `risepir-s@256`, `@1024` | `answer`, `table2`, 1024 B | measured |
| `T3-LANE-S-{QRY,ANS,HINT,E,WORK,TIME}` | 122.1 / 121.2 / 154.5 / 1.008 / 925.1 / 148.9 | tab:eval-full | `lanepir-s@256`, `@1024` | `answer`, `table2`, 1024 B | measured |
| `T3-KVS-F-{QRY,ANS,HINT,E,WORK,TIME}` | 13566 / 11.0 / 5.75 / 1.130 / 3113 / 466.1 | tab:eval-full | `kpir-kvs-f@256,d3`, `@1024,d3` | `answer`, `table2`, 1024 B | measured |
| `T3-HASH-F-{QRY,ANS,HINT,E,WORK,TIME}` | 121.2 / 191.6 / 300.1 / 1.758 / 1452 / 225.7 | tab:eval-full | `kpir-hash-f@256`, `@1024` | `answer`, `table2`, 1024 B | measured |
| `T3-PART-F-{QRY,ANS,HINT,E,WORK,TIME}` | 4522 / 11.0 / 17.3 / 1.130 / 1038 / 155.5 | tab:eval-full | `ibff-f@256,d3`, `@1024,d3` | `answer`, `table2`, 1024 B | measured |
| `T3-HOM-F-{QRY,ANS,HINT,E,WORK,TIME}` | 4522 / 3.67 / 17.3 / 1.130 / 1038 / 154.4 | tab:eval-full | `ibff-hom-f@256,d3`, `@1024,d3` | `answer`, `table2`, 1024 B | measured |
| `T3-CHL-F-{QRY,ANS,HINT,E,WORK,TIME}` | 4522 / 3.67 / 5.75 / 1.130 / 1038 / 155.8 | tab:eval-full | `chalamet-layout-f@256`, `@1024` | `answer`, `table2`, 1024 B | measured |
| `T3-RISE-F-{QRY,ANS,HINT,E,WORK,TIME}` | 1049 / 26.4 / 41.4 / 1.049 / 866.1 / 138.0 | tab:eval-full | `risepir-f@256`, `@1024` | `answer`, `table2`, 1024 B | measured |
| `T3-LANE-F-{QRY,ANS,HINT,E,WORK,TIME}` | 1010 / 13.2 / 20.7 / 1.010 / 834.3 / 131.7 | tab:eval-full | `lanepir-f@256`, `@1024` | `answer`, `table2`, 1024 B | measured |
<!-- END ids:T3 -->

### Group T4: Table IV (`tab:eval-params`)

The parameters at both sizes: `T4-<row>-{256,1K}-{KAPPA,W,N,E,DL,RHO,OMEGA,DELTA}`
(`DL` is `d=3` or `L=77`).

<!-- BEGIN ids:T4 -->
| ID | Current | Paper location | Variants | Bench and column or derivation | Status |
|---|---|---|---|---|---|
| `T4-KVS-S-{256,1K}-{KAPPA,W,N,E,DL,RHO,OMEGA,DELTA}` | 9 / 235 / 1130496 / 1.130 / d=3 / 16384 / 16215 / -278.1 / 9 / 918 / 1130496 / 1.130 / d=3 / 32300 / 32130 / -133.9 | tab:eval-params | `kpir-kvs-s@256,d3`, `@1024,d3` | `answer`, `table2` | measured |
| `T4-HASH-S-{256,1K}-{KAPPA,W,N,E,DL,RHO,OMEGA,DELTA}` | 9 / 235 / 15385 / 1.569 / d=1 / 15385 / 23970 / -291.7 / 9 / 918 / 30304 / 1.788 / d=1 / 30304 / 54162 / -139.3 | tab:eval-params | `kpir-hash-s@256`, `@1024` | `answer`, `table2` | measured |
| `T4-INDEX-S-{256,1K}-{KAPPA,W,N,E,DL,RHO,OMEGA,DELTA}` | 9 / 235 / 1180410 / 1.180 / L=77 / 15330 / 18095 / -293.2 / 9 / 918 / 1363455 / 1.363 / L=45 / 30299 / 41310 / -139.7 | tab:eval-params | `kpir-index-s@256`, `@1024` | `answer`, `table2` | measured |
| `T4-PART-S-{256,1K}-{KAPPA,W,N,E,DL,RHO,OMEGA,DELTA}` | 9 / 235 / 1130496 / 1.130 / d=3 / 9421 / 9400 / -491.3 / 9 / 918 / 1130496 / 1.130 / d=3 / 18842 / 18360 / -238.5 | tab:eval-params | `ibff-s@256,d3`, `@1024,d3` | `answer`, `table2` | measured |
| `T4-RISE-S-{256,1K}-{KAPPA,W,N,E,DL,RHO,OMEGA,DELTA}` | 9 / 235 / 262144 / 1.049 / d=2 / 10923 / 11280 / -420.9 / 9 / 918 / 262144 / 1.049 / d=2 / 21846 / 22032 / -202.6 | tab:eval-params | `risepir-s@256`, `@1024` | `answer`, `table2` | measured |
| `T4-LANE-S-{256,1K}-{KAPPA,W,N,E,DL,RHO,OMEGA,DELTA}` | 9 / 235 / 1008084 / 1.008 / L=66 / 15274 / 15510 / -294.6 / 9 / 918 / 1007721 / 1.008 / L=33 / 30537 / 30294 / -138.9 | tab:eval-params | `lanepir-s@256`, `@1024` | `answer`, `table2` | measured |
| `T4-KVS-F-{256,1K}-{KAPPA,W,N,E,DL,RHO,OMEGA,DELTA}` | 9 / 235 / 1130496 / 1.130 / d=3 / 1130496 / 235 / -244.6 / 9 / 918 / 1130496 / 1.130 / d=3 / 1130496 / 918 / -242.6 | tab:eval-params | `kpir-kvs-f@256,d3`, `@1024,d3` | `answer`, `table2` | measured |
| `T4-HASH-F-{256,1K}-{KAPPA,W,N,E,DL,RHO,OMEGA,DELTA}` | 11 / 192 / 15385 / 1.492 / d=1 / 15385 / 18624 / -56.2 / 10 / 826 / 30304 / 1.758 / d=1 / 30304 / 47908 / -544.6 | tab:eval-params | `kpir-hash-f@256`, `@1024` | `answer`, `table2` | measured |
| `T4-PART-F-{256,1K}-{KAPPA,W,N,E,DL,RHO,OMEGA,DELTA}` | 9 / 235 / 1130496 / 1.130 / d=3 / 376832 / 235 / -743.9 / 9 / 918 / 1130496 / 1.130 / d=3 / 376832 / 918 / -741.9 | tab:eval-params | `ibff-f@256,d3`, `@1024,d3` | `answer`, `table2` | measured |
| `T4-HOM-F-{256,1K}-{KAPPA,W,N,E,DL,RHO,OMEGA,DELTA}` | 9 / 235 / 1130496 / 1.130 / d=3 / 376832 / 235 / -246.2 / 9 / 918 / 1130496 / 1.130 / d=3 / 376832 / 918 / -244.2 | tab:eval-params | `ibff-hom-f@256,d3`, `@1024,d3` | `answer`, `table2` | measured |
| `T4-CHL-F-{256,1K}-{KAPPA,W,N,E,DL,RHO,OMEGA,DELTA}` | 9 / 235 / 1130496 / 1.130 / L=1 / 1130496 / 235 / -246.2 / 9 / 918 / 1130496 / 1.130 / L=1 / 1130496 / 918 / -244.2 | tab:eval-params | `chalamet-layout-f@256`, `@1024` | `answer`, `table2` | measured |
| `T4-RISE-F-{256,1K}-{KAPPA,W,N,E,DL,RHO,OMEGA,DELTA}` | 10 / 212 / 262144 / 1.049 / d=2 / 131072 / 848 / -124.6 / 10 / 826 / 262144 / 1.049 / d=2 / 131072 / 3304 / -122.7 | tab:eval-params | `risepir-f@256`, `@1024` | `answer`, `table2` | measured |
| `T4-LANE-F-{256,1K}-{KAPPA,W,N,E,DL,RHO,OMEGA,DELTA}` | 10 / 212 / 1010104 / 1.010 / L=4 / 252526 / 848 / -60.6 / 10 / 826 / 1010104 / 1.010 / L=4 / 252526 / 3304 / -58.6 | tab:eval-params | `lanepir-f@256`, `@1024` | `answer`, `table2` | measured |
<!-- END ids:T4 -->

### Group T5: Table V (`tab:eval-setup`) and the phases of LanePIR

Setup at both sizes, from the setup directories: `T5-<row>-{256,1K}-{TOTAL,SD,HINT}`
(seconds; the hint share in percent) and `PH-<S|F>-<256|1K>-{SEARCH,PLACE,SOLVE,HINT,OTHER}`.

<!-- BEGIN ids:T5 -->
| ID | Current | Paper location | Variants | Bench and column or derivation | Status |
|---|---|---|---|---|---|
| `T5-KVS-S-{256,1K}-{TOTAL,SD,HINT}` | 114.1 / 0.1 / 97.1 / 466.0 / 4.4 / 98.1 | tab:eval-setup | `kpir-kvs-s@256,d3`, `@1024,d3` | `setup`: `total_s`, `hint_s` | measured |
| `T5-HASH-S-{256,1K}-{TOTAL,SD,HINT}` | 155.9 / 0.4 / 98.1 / 712.7 / 1.5 / 98.9 | tab:eval-setup | `kpir-hash-s@256`, `@1024` | `setup`: `total_s`, `hint_s` | measured |
| `T5-INDEX-S-{256,1K}-{TOTAL,SD,HINT}` | 120.4 / 0.1 / 97.5 / 551.3 / 1.9 / 98.5 | tab:eval-setup | `kpir-index-s@256`, `@1024` | `setup`: `total_s`, `hint_s` | measured |
| `T5-PART-S-{256,1K}-{TOTAL,SD,HINT}` | 103.9 / 0.2 / 96.4 / 456.1 / 3.4 / 97.7 | tab:eval-setup | `ibff-s@256,d3`, `@1024,d3` | `setup`: `total_s`, `hint_s` | measured |
| `T5-RISE-S-{256,1K}-{TOTAL,SD,HINT}` | 101.5 / 0.1 / 96.6 / 413.5 / 0.7 / 97.9 | tab:eval-setup | `risepir-s@256`, `@1024` | `setup`: `total_s`, `hint_s` | measured |
| `T5-LANE-S-{256,1K}-{TOTAL,SD,HINT}` | 124.0 / 0.5 / 79.1 / 462.8 / 2.1 / 85.5 | tab:eval-setup | `lanepir-s@256`, `@1024` | `setup`: `total_s`, `hint_s` | measured |
| `T5-KVS-F-{256,1K}-{TOTAL,SD,HINT}` | 75.8 / 0.1 / 95.6 / 258.8 / 0.4 / 96.5 | tab:eval-setup | `kpir-kvs-f@256,d3`, `@1024,d3` | `setup`: `total_s`, `hint_s` | measured |
| `T5-HASH-F-{256,1K}-{TOTAL,SD,HINT}` | 144.6 / 1.1 / 98.1 / 759.6 / 0.8 / 99.0 | tab:eval-setup | `kpir-hash-f@256`, `@1024` | `setup`: `total_s`, `hint_s` | measured |
| `T5-PART-F-{256,1K}-{TOTAL,SD,HINT}` | 76.0 / 0.0 / 95.1 / 260.9 / 0.1 / 96.0 | tab:eval-setup | `ibff-f@256,d3`, `@1024,d3` | `setup`: `total_s`, `hint_s` | measured |
| `T5-HOM-F-{256,1K}-{TOTAL,SD,HINT}` | 76.2 / 0.0 / 95.1 / 260.5 / 0.0 / 96.0 | tab:eval-setup | `ibff-hom-f@256,d3`, `@1024,d3` | `setup`: `total_s`, `hint_s` | measured |
| `T5-CHL-F-{256,1K}-{TOTAL,SD,HINT}` | 75.6 / 0.0 / 95.6 / 259.4 / 0.1 / 96.5 | tab:eval-setup | `chalamet-layout-f@256`, `@1024` | `setup`: `total_s`, `hint_s` | measured |
| `T5-RISE-F-{256,1K}-{TOTAL,SD,HINT}` | 54.5 / 0.0 / 93.9 / 209.4 / 1.3 / 96.0 | tab:eval-setup | `risepir-f@256`, `@1024` | `setup`: `total_s`, `hint_s` | measured |
| `T5-LANE-F-{256,1K}-{TOTAL,SD,HINT}` | 145.0 / 0.3 / 34.0 / 329.9 / 1.1 / 58.6 | tab:eval-setup | `lanepir-f@256`, `@1024` | `setup`: `total_s`, `hint_s` | measured |
| `PH-S-256-{SEARCH,PLACE,SOLVE,HINT,OTHER}` | 6.31 / 0.15 / 16.07 / 98.03 / 3.42 | tab:eval-setup | `lanepir-s@256` | `setup`: `fit_s`, `place_s`, `solve_s`, `hint_s`, `total_s` | measured |
| `PH-F-256-{SEARCH,PLACE,SOLVE,HINT,OTHER}` | 37.40 / 36.90 / 18.04 / 49.38 / 3.32 | tab:eval-setup | `lanepir-f@256` | `setup`: `fit_s`, `place_s`, `solve_s`, `hint_s`, `total_s` | measured |
| `PH-S-1K-{SEARCH,PLACE,SOLVE,HINT,OTHER}` | 7.73 / 0.17 / 50.89 / 395.51 / 8.48 | tab:eval-setup | `lanepir-s@1024` | `setup`: `fit_s`, `place_s`, `solve_s`, `hint_s`, `total_s` | measured |
| `PH-F-1K-{SEARCH,PLACE,SOLVE,HINT,OTHER}` | 37.40 / 36.85 / 54.09 / 193.47 / 8.13 | tab:eval-setup | `lanepir-f@1024` | `setup`: `fit_s`, `place_s`, `solve_s`, `hint_s`, `total_s` | measured |
<!-- END ids:T5 -->

### Group P-STEPS: prose of Sec. VIII-B

Derived from the rows of Table II and III. `GEN-OVER-PART-<shape><size>` is the
time of `kpir-kvs` over `ibff` (`S256`, `S1K`, `F256`, `F1K`).

<!-- BEGIN ids:P-STEPS -->
| ID | Current | Paper location | Variants | Bench and column or derivation | Status |
|---|---|---|---|---|---|
| `GEN-OVER-PART-{S256,S1K,F256,F1K}` | 2.98 / 3.04 / 3.40 / 3.00 | Sec. VIII-B | `kpir-kvs-*@*,d3` over `ibff-*@*,d3` | time ratio at each shape and size | derived |
| `WITHIN-D` | 1.4 | Sec. VIII-B | same | worst percent distance of the ratio from d = 3, except FrodoPIR at 256 B | derived |
| `F256-ABOVE-D` | 13 | Sec. VIII-B | `kpir-kvs-f@256,d3`, `ibff-f@256,d3` | percent above d = 3, FrodoPIR at 256 B | derived |
| `QSHRINK-S` | 1.74 | Sec. VIII-B | `kpir-kvs-s@256,d3`, `ibff-s@256,d3` | `query_bytes` ratio | derived |
| `QSHRINK-F` | 3.00 | Sec. VIII-B | `kpir-kvs-f@256,d3`, `ibff-f@256,d3` | `query_bytes` ratio | derived |
| `HINT-GROW` | 1.74, 3.00 | Sec. VIII-B | `ibff-*@256,d3` over `kpir-kvs-*@256,d3` | `hint_bytes` ratio, SimplePIR then FrodoPIR | derived |
| `HOM-ANS` | 0.94 against 2.82 | Sec. VIII-B | `ibff-hom-f@256,d3`, `ibff-f@256,d3` | `answer_bytes` / 1e3 | measured |
| `HOM-SLOWER` | 12.5 | Sec. VIII-B | `ibff-hom-f@256,d3`, `ibff-f@256,d3` | time of hom over time of part, percent above 1 | derived |
| `HOM-AGG` | 0.80 | Sec. VIII-B | `ibff-hom-f@256,d3` | `answer`: `agg_mean_ns` / 1e3, microseconds | measured |
| `LANE-S-WORK` | 3.36 | Sec. VIII-B | `kpir-kvs-s@256,d3` over `lanepir-s@256` | work ratio | derived |
| `LANE-S-COMM` | 3.18 | Sec. VIII-B | same | `(query + answer)` bytes ratio | derived |
| `LANE-S-TIME` | 69.7, 71.1 | Sec. VIII-B | same, `@256` and `@1024` | `1 - t_lane / t_kvs`, percent | derived |
| `LANE-F-QRY` | 4.48 | Sec. VIII-B | `chalamet-layout-f@256` over `lanepir-f@256` | `query_bytes` ratio | derived |
| `LANE-F-QRY-SPLIT` | 4, 1.12 | Sec. VIII-B | same | `lanes`, expansion ratio | derived |
| `LANE-F-ANS-HINT` | 3.6, 3.6 | Sec. VIII-B | `lanepir-f@256` over `chalamet-layout-f@256` | `answer_bytes` and `hint_bytes` ratios | derived |
| `BFF-NO-SIMPLE` | almost none of its keys | App. B | see `APPB-COUNT` | share of keys with three probes in one lane | derived |
<!-- END ids:P-STEPS -->

### Group P-SOTA: prose of Sec. VIII-C and App. E

<!-- BEGIN ids:P-SOTA -->
| ID | Current | Paper location | Variants | Bench and column or derivation | Status |
|---|---|---|---|---|---|
| `KPI-E` | 1.180, 1.363 against 1.008 | Sec. VIII-C | `kpir-index-s`, `lanepir-s`, both sizes | `expansion` | measured |
| `KPI-WORK` | 1.17, 1.35 | Sec. VIII-C | `kpir-index-s` over `lanepir-s`, `@256` and `@1024` | work ratio | derived |
| `KPI-TIME` | 14.2, 27.1 | Sec. VIII-C | same | `1 - t_lane / t_kpi`, percent | derived |
| `KPI-HINT` | 14.3, 26.7 | Sec. VIII-C | same | `1 - hint_lane / hint_kpi`, percent | derived |
| `HASH-WORK` | 1.56, 1.77 | Sec. VIII-C | `kpir-hash-s` over `lanepir-s` | work ratio | derived |
| `HASH-TIME` | 33.1, 43.6 | Sec. VIII-C | same | `1 - t_lane / t_hash`, percent | derived |
| `RISE-COMM` | 1.44 | Sec. VIII-C | `risepir-s@256` over `lanepir-s@256` | `(query + answer)` ratio | derived |
| `RISE-HINT` | 1.45 | Sec. VIII-C | same | `hint_bytes` ratio | derived |
| `RISE-WORK` | 1.04 | Sec. VIII-C | same | work ratio | derived |
| `RISE-TIME` | 10.0, 6.2 | Sec. VIII-C | same, `@256` and `@1024` | `1 - t_lane / t_rise`, percent | derived |
| `CHL-WORK` | 0.81, 0.80 | Sec. VIII-C | `lanepir-f` over `chalamet-layout-f` | work ratio | derived |
| `CHL-TIME` | 30.9, 15.5 | Sec. VIII-C | same | `1 - t_lane / t_chl`, percent | derived |
| `PART-TIME` | 22.5, 15.3 | Sec. VIII-C | `lanepir-f` over `ibff-f@*,d3` | `1 - t_lane / t_part`, percent | derived |
| `RISEF-QRY` | 1.04 | Sec. VIII-C | `risepir-f@256` over `lanepir-f@256` | `query_bytes` ratio | derived |
| `RISEF-WORK` | 1.04 | Sec. VIII-C | same | work ratio | derived |
| `RISEF-TIME` | 3.4, 4.5 | Sec. VIII-C | same, `@256` and `@1024` | `1 - t_lane / t_rise`, percent | derived |
| `HASHF-HINT` | 22 | Sec. VIII-C | `kpir-hash-f@256` over `lanepir-f@256` | `hint_bytes` ratio | derived |
| `HASHF-WORK` | 1.34, 1.74 | Sec. VIII-C | `kpir-hash-f` over `lanepir-f` | work ratio | derived |
| `HASHF-TIME` | 35.9, 41.6 | Sec. VIII-C | same | `1 - t_lane / t_hash`, percent | derived |
| `MAP-KPI` | 311.3 | Table II caption, App. E | `kpir-index-s@256` | `answer`: `map_bytes` / 1e3 | measured |
| `ROWS-S1K` | 30537, 30299 | App. E | `lanepir-s@1024`, `kpir-index-s@1024` | `rho` | measured |
| `QRY-LONGER` | 0.8 | App. E | same | percent by which the query of `lanepir-s@1024` is longer | derived |
<!-- END ids:P-SOTA -->

### Group EXP: expansion (Fig. expansion, App. B)

Step `expansion` (`expansion.csv`), summarised to `figures/data/e2_expansion.csv`
(`vid, variant, lanes, seeds, e_min, e_mean, e_max, err_plus, err_minus`; six
decimals; `vid` 1 any-lane, 2 hash-lane, 0 single). The `EXP-*` currents are the
values of the figure file of the paper. **Gate (D70):** a new `e_mean` per
`(variant, L)` passes if it lies in `[old e_min - 0.005, old e_max + 0.005]` of
that file (the hash tag changed, so values are fresh but distributed alike;
five-seed means differ by up to about 0.01 between streams). A failure fails
`report --verify` (exit 6) and is examined before the paper changes. The
`single` variant runs only at L = 1. `BFF-E-RANGE` is quoted from Hao et al.: the
recipes pin the expansion of the BFF with d = 3 (1.130496), and no pipeline
value spans that range.

<!-- BEGIN ids:EXP -->
| ID | Current | Paper location | Variants | Bench and column or derivation | Status |
|---|---|---|---|---|---|
| `EXP-ANY-L1-{MEAN,MIN,MAX}` | 1.036543 / 1.025612 / 1.046405 | Fig. expansion | `any-lane`, L = 1 | `expand`: `expansion` over 5 seeds | measured |
| `EXP-ANY-L2-{MEAN,MIN,MAX}` | 1.017116 / 1.014976 / 1.021508 | Fig. expansion | `any-lane`, L = 2 | same | measured |
| `EXP-ANY-L4-{MEAN,MIN,MAX}` | 1.012792 / 1.007820 / 1.018416 | Fig. expansion, Sec. VIII-D | `any-lane`, L = 4 | same | measured |
| `EXP-ANY-L8-{MEAN,MIN,MAX}` | 1.010474 / 1.008928 / 1.012792 | Fig. expansion | `any-lane`, L = 8 | same | measured |
| `EXP-ANY-L16-{MEAN,MIN,MAX}` | 1.009475 / 1.006592 / 1.012288 | Fig. expansion | `any-lane`, L = 16 | same | measured |
| `EXP-ANY-L33-{MEAN,MIN,MAX}` | 1.009087 / 1.008018 / 1.010394 | Fig. expansion | `any-lane`, L = 33 | same | measured |
| `EXP-ANY-L66-{MEAN,MIN,MAX}` | 1.008876 / 1.008216 / 1.009404 | Fig. expansion | `any-lane`, L = 66 | same | measured |
| `EXP-ANY-L128-{MEAN,MIN,MAX}` | 1.009357 / 1.008512 / 1.009792 | Fig. expansion | `any-lane`, L = 128 | same | measured |
| `EXP-HASH-L1-{MEAN,MIN,MAX}` | 1.036543 / 1.025612 / 1.046405 | Fig. expansion | `hash-lane`, L = 1 | same | measured |
| `EXP-HASH-L2-{MEAN,MIN,MAX}` | 1.029776 / 1.023226 / 1.036468 | Fig. expansion | `hash-lane`, L = 2 | same | measured |
| `EXP-HASH-L4-{MEAN,MIN,MAX}` | 1.036686 / 1.025488 / 1.056056 | Fig. expansion | `hash-lane`, L = 4 | same | measured |
| `EXP-HASH-L8-{MEAN,MIN,MAX}` | 1.032446 / 1.028544 / 1.037432 | Fig. expansion | `hash-lane`, L = 8 | same | measured |
| `EXP-HASH-L16-{MEAN,MIN,MAX}` | 1.035322 / 1.028704 / 1.041520 | Fig. expansion | `hash-lane`, L = 16 | same | measured |
| `EXP-HASH-L33-{MEAN,MIN,MAX}` | 1.038543 / 1.034418 / 1.051281 | Fig. expansion | `hash-lane`, L = 33 | same | measured |
| `EXP-HASH-L66-{MEAN,MIN,MAX}` | 1.042589 / 1.032240 / 1.053030 | Fig. expansion | `hash-lane`, L = 66 | same | measured |
| `EXP-HASH-L128-{MEAN,MIN,MAX}` | 1.050445 / 1.043840 / 1.058688 | Fig. expansion | `hash-lane`, L = 128 | same | measured |
| `EXP-SINGLE-L1-{MEAN,MIN,MAX}` | 1.036543 / 1.025612 / 1.046405 | Fig. expansion | `single`, L = 1 only (D70) | same | measured |
| `ONE-RIBBON` | 1.037 | Sec. VIII-C, Fig. expansion | `any-lane`, L = 1 | `e_mean` at L = 1 | derived |
| `ANY-RANGE` | 1.009–1.013 | Sec. VIII-D | `any-lane` | range of `e_mean` for L >= 4 | derived |
| `HASH-RANGE` | 1.03–1.05 | Sec. VIII-D | `hash-lane` | range of `e_mean`, two decimals | derived |
| `HASH-ANALYTIC` | 1.02–1.04 | Sec. VIII-D, App. E | formula, L = 66 to 128 | `1 + sqrt(2 L ln L / m)`, with the `m` of the study | analytic |
| `BFF-E-RANGE` | 1.125–1.156 | Sec. VI, related work | literature (Hao et al.) | quoted; the recipes pin 1.130496 (d = 3), not a range | literature |
| `BFF-E-LINE` | 1.13 | Fig. expansion | `kpir-kvs-*@256,d3` | `expansion`, two decimals | measured |
| `KPIR-HASH-E` | 1.142 to 1.873 | related work | literature (Hao et al.) | quoted; no pipeline value | literature |
<!-- END ids:EXP -->

### Group APPB: Appendix B count

Step `appb` (`appb.csv`): the keys whose three BFF probes share a lane when the
array is laid out row-major (lane of cell `i` is `i mod L`) at L = 69,
`appb --m 1000000 --lanes 69 --seeds 1..3`; expected `m / L^(d-1)`, about 210.

<!-- BEGIN ids:APPB -->
| ID | Current | Paper location | Variants | Bench and column or derivation | Status |
|---|---|---|---|---|---|
| `APPB-COUNT` | 178–219 | App. B | BFF, m = 10^6, L = 69, seeds 1 to 3 | `appb`: `count` over the seeds | measured |
| `APPB-LANES` | 69 | App. B | BFF, m = 10^6 | `appb`: `lanes` | measured |
| `APPB-EXPECT` | 210 | App. B | BFF, m = 10^6, L = 69 | `appb`: `expected_same_lane` (= m / L^(d-1)) | analytic |
<!-- END ids:APPB -->

### Group SETUP: setup times and the client in prose

Step `setup`: three single-threaded reference trials (`setup_mode = reference`),
averaged. `SETUP-DET` checks that `db_digest` and `hint_digest` are equal across
the trials: `db_digest` is the digest of the relaxed database of one untimed
encode and is the same on every row of a run by construction, `hint_digest` is
computed per trial from that trial's own public parameters, so it is the
determinism check of the timed trials. A failed check writes no setup row. The
timed Setup of the bench runs on a materialised store (the synthetic values are
built once, untimed, before the trials; the bytes are those of the generating
store), and `LanePlacement::encode` reuses the placement of the fit (D122), so
the setup times of a run made on the current code (after PRs #326 and #333) are
lower than the archived ones, by the generation time of the store and by the
replayed placement; the archived numbers stay the paper's. A setup run with other than trials 1, 2, 3 of three reference runs
fails `--verify`. `CLIENT-RATIO` is the one claim that does not hold on the
archived run (see the top).

<!-- BEGIN ids:SETUP -->
| ID | Current | Paper location | Variants | Bench and column or derivation | Status |
|---|---|---|---|---|---|
| `SETUP-RANGE` | 124.0–462.8 | Sec. VIII-D | `lanepir-{s,f}@{256,1024}` | min and max over the four variants of the mean `total_s` | derived |
| `SETUP-VS-KPI` | 0.84–1.03 | Sec. VIII-D | `lanepir-s`, `kpir-index-s` | setup time ratio, range over both sizes | derived |
| `SETUP-VS-CHL` | 1.3–1.9 | Sec. VIII-D | `lanepir-f`, `chalamet-layout-f` | setup time ratio, range over both sizes | derived |
| `SETUP-HINT-SHARE` | 34–85 | Sec. VIII-D | `lanepir-*` | `hint_s / total_s`, percent, range | derived |
| `SETUP-SOLVE-OVER-HINT` | 0.13–0.37 | Sec. VIII-D | `lanepir-*` | `solve_s / hint_s`, range | derived |
| `SETUP-OTHER-ENC` | 8.4 | App. E | all but `lanepir-*` | largest mean `encode_s` | derived |
| `SETUP-OTHER-HINT-MIN` | 93.9 | App. E | all but `lanepir-*` | smallest `hint_s / total_s`, percent | derived |
| `SETUP-PLACE-F` | 37 | App. E | `lanepir-f@256`, `@1024` | `place_s`, equal at both sizes | derived |
| `SETUP-HINT-LANE-S` | 98.0, 117.3 | App. E | `lanepir-s@256`, `kpir-index-s@256` | mean `hint_s` | measured |
| `SETUP-HINT-LANE-F` | 49.4, 72.3 | App. E | `lanepir-f@256`, `chalamet-layout-f@256` | mean `hint_s` | measured |
| `SETUP-DET` | none (new) | none (new) | same | `db_digest` and `hint_digest` equal across the trials; a failed check writes no setup row | measured |
| `CLIENT-RATIO` | 4.4 | Sec. VIII-D (Limits) | `chalamet-layout-f@256`, `lanepir-f@256` | `(rho + omega)` ratio: the client multiplies `n (rho + omega)` per query | derived |
<!-- END ids:SETUP -->

### Group D: drift against the authors' code (not in the paper)

`drift` (`drift.md`, `drift.csv`): `D-<pair>-<size>-<quantity>` with pairs
`KPI-S, RISE-S, RISE-F, CHAL-F`, sizes `256` and `1K`, quantities `TIME` (native
over external), `QRY, ANS, HINT, E` (relative difference). The paper prints none
of them. `HINT` has no value for the IKPIR and Chalamet pairs (their CSVs carry
none).

<!-- BEGIN ids:D -->
| ID | Current | Paper location | Variants | Bench and column or derivation | Status |
|---|---|---|---|---|---|
| `D-{KPI-S,RISE-S,RISE-F,CHAL-F}-{256,1K}-{TIME,QRY,ANS,HINT,E}` | none (new) | none (new) | native rows against `baselines/` | `drift`: ratio of times, relative difference of the rest | derived |
<!-- END ids:D -->

## 4. Numbers in the paper that no ID covers

Checked against `paper/final/main.tex` (sha256 above), Section VIII and Appendix
E. Numbers without an ID are parameters, bounds and literature values that the
pipeline does not produce: the arity `d = 3` of the BFF and `(2, 4)` of RisePIR,
the 128-bit core-SVP target and the 31 GiB machine, the original `n = 1024` and
`1774`, the false-positive formula `L 2^-f` and its `log2 L ~ 6` extra bits, the
weakest scheme `2^-55.7` (needs the adapter term, which the answer rows do not
carry), the bin occupancies of KPIR^hash (102 payloads against a mean of 65), the
`1.190` and `324 kB` of Hao et al., the `e = 1.08` of the BFF with d = 4 and
`e = 1.037` of one Ribbon, the `1.01` and `1.02` to `1.04` work of LanePIR on
cells without fingerprints. To audit any of them, add an ID to `SPECS`.

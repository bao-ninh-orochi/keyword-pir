# Paper numbers

The contract between the paper (`paper/main/main.tex`) and the pipeline: every
number or sentence-level claim the paper prints has a stable **ID**, and this
document says where its value comes from. The report generator
(`keyword-pir-bench report`, library `keyword_pir_bench::report`) recomputes every
ID from the bench CSVs, writes `est-map.md` (ID, value, paper location) and
audits each recomputed value against what the paper prints today. Where this
document and the code disagree on meaning, the document wins.

**This document never carries a measured value.** The *Current* column is the
string the paper prints today (the 2438-line `main.tex` read of 2026-10-11, sha256
`d0af804de90cd4c6509c740d014b45e895946da609d86a5c76c6bf0fde64246f`); the
prose audit reports PASS if the recomputed string equals it and DIFFERS
otherwise. A *Current* that is a phrase ("half") is compared by eye (`PROSE`);
`none (new)` marks an ID the paper does not print yet. The line numbers go stale
when the paper moves.

The ID tables in section 3 are generated from `PAPER_IDS` in
`crates/bench/bench/src/report/ids.rs` (the `SPECS` table, exposed as
`paper_ids()`); a test fails when they drift apart and `KWPIR_BLESS=1 cargo test
-p keyword-pir-bench --test report_ids` rewrites them. A second test expands the
patterns of this file and asserts that the ID set equals the code's.

## 1. Conventions

- **Row selection (design 09 section 8).** Only rows with `contract = 1`,
  `path = typed` and `insecure = 0` reach a table; a row that claims
  `contract = 1` but does not meet the numbers of the measurement contract
  (100 samples, 3 s warm-up, 5 s measurement, rustc 1.85.0, `RUSTFLAGS` none,
  target features `sse2`, `neon` or `none`) is a violation, not a table row. Per
  `(recipe, variant, machine, table)` the latest `run_id` is kept and its
  repeats are averaged; repeats must agree exactly on `query_bytes`,
  `answer_bytes`, `hint_bytes` and `expansion`. One cell never mixes the
  `reference` and `fast` profiles.
- **Which run feeds which table.** Table II IDs read the run given by
  `--table2-from`, Table III IDs the run given by `--table3-from` (D70); `S-*`
  constants read the analytic `params` rows and fall back to the answer rows;
  the other groups read the run of their own step (`setup`, `expand`, `appb`).
  Both runs come from one git tag (`paper-run-1`); `lanepir-*` runs on both
  VMs, so its Table II and Table III times differ (the paper's "sessions
  differ" sentence). A table without a source directory is not requested, and
  `--verify` does not ask for its rows.
- **Variant ids (D65).** `<base>@<value_bytes>[,d<arity>]`. In a CSV field the
  comma is written `;` (`kpir-kvs-f@1024;d4`, D81 (1)); the report maps it
  back. `@256` is the default value size.
- **Units.** Decimal SI: kB = 10^3 B, MB = 10^6 B. Sizes are `payload_len`
  (D51), 4 B per element of `Z_q`, asserted equal to the bytes of the messages
  built.
- **Print rules (`report/print.rs`, D40).** Golden-tested on every example the
  paper prints.

  | Quantity | Rule | Example |
  |---|---|---|
  | size (kB, MB) | under 10 two decimals; 10 to under 1000 one decimal; 1000 and over an integer, with a thin space `\,` in LaTeX | `3.76`, `196.6`, `13\,566` |
  | time (ms) | one decimal at every magnitude | `148.8`, `253.9`, `583.4` |
  | map (kB) | integer; `0` is printed bold | `311`, `0` |
  | cells | millions, two decimals | `3.39` |
  | expansion | three decimals (two in prose that prints two) | `1.180` |
  | multiplier | under 10 one decimal, else integer | `4.5`, `39` |
  | percent | integer | `14` |
  | setup | `about N s` below 120 s, else integer minutes; a range in minutes has one decimal | `about 119 s`, `7 min` |
  | delta bound | `2^{ceil(log2)}` | `2^{-40}` |

  Bold marks, per shape block and numeric column, every row whose *printed*
  string equals the printed minimum (ties are all bold: `0.94` twice, `0` three
  times); rows from the authors' code take part. In `summary.md`, `est-map.md`
  and the audit the values are plain digits (`13566`); `est-map.md` adds a LaTeX
  column with the thin spaces.
- **Status.** `measured` (read from a column), `derived` (a ratio, range or
  comparison of measured values), `analytic` (from `plan` or a formula, no
  timing), `literature` (quoted, no pipeline value).
- **Steps.** `params`, `table2`, `table3`, `expansion`, `appb`, `setup` are
  `scripts/reproduce-paper.sh` steps; `baselines`, `report` and `drift` consume
  them.
- **Correctness target (D69, D119).** The 13 recipes of the AWS run set
  `delta_target = -40`, so the bench refuses any row above it; every row reports
  `log2_delta_pi` and names the `delta_form` (`paper`, the Bernstein tail for a
  ternary error, D117). The text never calls the form "App. C". `kappa` is per
  variant (D118): 10 for `risepir-f` and `lanepir-f`, 11 at 256 B and 10 at
  1024 B for `kpir-hash-f`, 9 elsewhere.
- **Pins (D74, D81 (4)).** The `S-RHO-*` and `S-L-*` values, and every other
  value a recipe pins in `[expect."<variant>"]` (`rho`, `omega`, `lanes`, `w`,
  `cells_total` or `n_cells`, `expansion`), are compared with the rows:
  `report --verify` fails on a difference. The `pins` step writes missing pins
  on the author's first run and exits 3 on drift afterwards.
- **Σ_hom time (N10, D70).** Measured directly (`answer_partial` × d plus
  `aggregate`) and printed with a dagger that points to a footnote giving the
  Σ_part time beside it; `agg_*` is the aggregation alone (`T2-F-HOM-AGG`).
- **Server cost wording (D31).** State the server's work by runs: "the server
  runs `Answer` k times, each on a database of N cells". Never say that `Answer`
  runs over the whole database, since `Setup` may preprocess it (the banned
  word is listed in `docs/decisions.md`).

### Baselines and the Table III rule

`--baselines native|external|both` (default `both`). The real pairs are `KPI-S`
(`kpir-index-s`), `RISE-S` and `RISE-F` (`risepir-*`) and `CHAL-F`
(`chalamet-f`; the Table II layout row has no external twin). Native and
external runs of a pair share a VM session (`--session` compares the session of
the two `run_id`s, the part before the first `+`: a resumed run appends
`+r<UTC>`), so the "sessions differ" allowance does not apply.

| Quantity | Tolerance | On violation |
|---|---|---|
| analytic query, answer, hint bytes (payload) | 0.1 percent; explained: Chalamet's bincode adds 8 B per `Vec` (up to 16 prefixes), and IKPIR's query and answer carry a 12 B header (8 B epoch + 4 B length), EXPLAINED when the payload agrees to 0.1 percent without it | FAIL (modelling bug) |
| expansion e | 0.5 percent | FAIL |
| answer time, both sizes (D70) | within 5 percent | WARN above 5, FAIL above 10 |
| kernel parity at equal width | 3 percent | manual author step (`REPRODUCIBILITY.md`) |

**Table III rule** (recommended; **the author confirms**): if every pair is
within 5 percent, native rows print and the external run is cited as validation;
in the WARN band (5 to 10 percent) the native row prints with a footnote naming
the deviation (`$^{\ddagger}$`); if a pair FAILs, that row prints the authors'
code number with a dagger (`$^{\dagger}$`) and the native row stays in the
artifact (`summary.md`). A native row that was cut falls back to the authors'
code with a dagger, as a warning. A native row 18 percent off would reverse the
paper's "18 percent less time than Chalamet" claim, which is why the band is 5
percent, not 20. The IKPIR and Chalamet CSVs carry no hint, so a dagger row keeps
the native hint; IKPIR and Chalamet report a `load_factor`, whose inverse is the
expansion.

### Exit codes of `report --verify`

0 clean; 4 a contract violation, a missing row, pin drift, a CSV that could not be
read ("error reading <file>" in `summary.md`), a profile mix, repeats that
disagree, setup that is not three reference trials with equal digests, or a
session mismatch; 6 only the expansion gate (D70) failed. `drift` exits 5 on a
FAIL.

## 2. Column schemas

The CSVs are append-only; the header is fixed on the first write and checked on
every append; a field never contains `,` or a newline (D81 (1)). The columns are
defined once, in `keyword_pir_recipe::result::columns` (checked against
`schema/*.v1.toml`); the report reads them by name.

| CSV | Columns |
|---|---|
| `answer.csv` (77) | provenance (16): `bench, recipe, variant, config, schema, table, run_id, git_commit, machine, rustc, rustflags, target_features, setup_mode, profile, path, insecure`; configuration (22); measurement (14); `agg_*` (5, hom only); cost (18); digests (2) |
| `setup.csv` | provenance, configuration, then `trial, trials, fit_s, place_s, solve_s, peel_s, hint_s, encode_s, total_s, db_digest, hint_digest, attempts, selfcheck` |
| `params.csv` | provenance, configuration, cost, then `p, sigma, log2_fp_present, log2_fp_absent, log2_delta_col, pin_rho, pin_lanes, pin_status` |
| `expansion.csv` | provenance, then `policy, m, beta, eta, lanes_requested, lanes_used, seed, rho, expansion, search_evals, search_repairs, search_stable, steps_per_key, last_lane_fill, max_lane_load, min_lane_load, wall_s, jobs` |
| `appb.csv` (bench-local) | provenance, then `m, arity, seed, array_len, w, lanes, same_lane, expected_same_lane, same_row, lane_or_row, wall_s, jobs` (the report reads `same_lane`, `lanes`, `m`) |

Columns the report reads from `answer.csv`: `table`, `recipe`, `variant`,
`run_id`, `machine`, `git_commit`, `profile`, `path`, `insecure`, `contract`,
`non_contract`, `sample_size`, `warmup_s`, `measurement_s`, `rustc`, `rustflags`,
`target_features`, `work_factor`, `num_queries`, `num_answers`, `cells_total`,
`cells_touched`, `query_bytes`, `answer_bytes`, `hint_bytes`, `map_bytes`,
`public_bytes`, `expansion`, `answer_mean_ns`, `answer_meas_mean_ns`,
`agg_mean_ns`, `rho`, `lanes`, `w`, `n`, `kappa`, `beta`, `eta`, `f`, `l0`,
`value_bytes`, `m`, `selfcheck_absent`. Expansion rows have no `contract`
column; they are filtered on `path` and `insecure` only. The `min_lane_load`
column is not used for `ANYLANE-FULL`: the fill of the closed lanes is
`(m / rho - last_lane_fill) / (lanes_used - 1)`, averaged over the any-lane rows
with four or more lanes.

The authors' code is read from `<results>/baselines/` (`scripts/baselines.sh`):

| File | Columns the report reads |
|---|---|
| `ikpir/ikpir-server/ikpir_headtohead_server_answer.csv` | `backend, arity, bucket_size, value_bits, mean_qps, query_bytes, response_bytes, load_factor` (arity 4, bucket 1; time = 1000 / `mean_qps` ms) |
| `kpir/kpir-index/kpir_headtohead.csv` | `value_bytes, mean_ans_ms, query_bytes, response_bytes, hint_bytes, map_bytes, expansion` |
| `chalamet/chalamet_server_answer.csv` | `value_bits, mean_qps, query_bytes, response_bytes, load_factor` |
| `baselines_provenance.csv` | `baseline, run_id` (the session check) |

## 3. The contract

`Current` is the string `paper/main/main.tex` prints today at the given lines.
The variants are base recipe ids with their value size (`@256`, `@1024`) and
arity (`,d3`).

### Group S: constants (Sec. VII-A)

<!-- BEGIN ids:S -->
| ID | Current | main.tex | Variants | Bench and column or derivation | Status |
|---|---|---|---|---|---|
| `S-M` | 10^6 | 291, 1755, 1988, 2304, 2344 | all paper recipes | `params`: `m` | analytic |
| `S-VAL` | 256, 1024 | 1755 | all | `params`: `value_bytes` | analytic |
| `S-N-SQ` | 1275 | 1765, 1814, 1912 | `lanepir-s@256` | `params`: `n` | analytic |
| `S-N-TALL` | 1566 | 1765-1766, 1821, 1918 | `lanepir-f@256` | `params`: `n` | analytic |
| `S-Q` | 2^32 | 1757, 2273 | all | `params`: fixed constant of `LwePir` | analytic |
| `S-P` | 2^9 | 1757 | `lanepir-s@256` | `params`: `p` (= 2^kappa) | analytic |
| `S-P-KPI-1K` | 2^8 | 1757-1758, 1934 | `kpir-index-s@1024` | `params`: `p` (kappa = 9 since D111; the paper text still says 2^8) | analytic |
| `S-KAPPA` | 9 (8 for KPIR-index at 1 kB) | 1757-1758 | `lanepir-s@256`, `kpir-index-s@1024` | `params`: `kappa` | analytic |
| `S-SIGMA` | 6.4 | 1760 | `lanepir-s@256` | `params`: `sigma` (blank on Frodo rows) | analytic |
| `S-BETA` | 128 | 1771, 1989 | `lanepir-s@256` | `params`: `beta` | analytic |
| `S-ETA` | 4 | 1771, 1989 | `lanepir-s@256` | `params`: `eta` | analytic |
| `S-F` | 64 (32 Chalamet) | 1771, 1766, 1839, 1841, 1948 | `lanepir-s@256`, `chalamet-f@256` | `params`: `f` | analytic |
| `S-L0` | 0 (S), 4 (F) | 1775-1778 | `lanepir-s@256`, `lanepir-f@256` | `params`: `l0` | analytic |
| `S-W-256` | 235 | 1772 | `lanepir-s@256` | `params`: `w` | analytic |
| `S-W-1K` | 918 | 1772, 1933 | `lanepir-s@1024` | `params`: `w` | analytic |
| `S-L-S256` | 66 | 1773, 2008, 2376 | `lanepir-s@256` | `answer`: `lanes` (pinned) | measured |
| `S-L-S1K` | 33 | 1773 | `lanepir-s@1024` | `answer`: `lanes` | measured |
| `S-L-F` | 4 | 1702, 1774, 1874, 1947, 2008 | `lanepir-f@256` | `answer`: `lanes` | measured |
| `S-DLIN` | below 2^-40 | 1779 | `lanepir-*` | `params`: `log2_delta_col` | analytic |
| `S-FPTERM` | below 2^-57 | 1780 | `lanepir-*` | `params`: `log2_fp_present`, `log2_fp_absent` | analytic |
| `S-E-BFF` | 1.13, N = 1130496 | 259, 1713, 1768-1769, 2001, 2303 | `kpir-kvs-s@256,d3` | `answer`: `expansion`, `cells_total` | measured |
| `S-RHO-S256` | about 15 000 rows | 2376 | `lanepir-s@256` | `answer`: `rho` (pin) | measured |
| `S-RHO-S1K` | none (new) | none (new) | `lanepir-s@1024` | `answer`: `rho` (pin) | measured |
| `S-RHO-F` | none (new) | none (new) | `lanepir-f@256` | `answer`: `rho` (pin) | measured |
| `S-PPR` | two seeds and six integers | 1587, 1938-1939 | `lanepir-s@256` | `answer`: `public_bytes` plus the formula | analytic |
| `S-NRUNS` | 100 | 1784 | all | `answer`: `sample_size` | measured |
| `S-CHECK` | 16 | 1782-1783 | all | `answer`: `selfcheck_absent`, `selfcheck_present` | measured |
| `S-BYTES` | 4 | 1785 | all | fixed: 4 B per element of Z_q | analytic |
<!-- END ids:S -->

### Group T2: Table II (`tab:steps`)

Variants `kpir-kvs-{s,f}@256,d3`, `ibff-{s,f}@256,d3`, `ibff-hom-f@256,d3`,
`chalamet-layout-f@256`, `lanepir-{s,f}@256`; bench `answer`, step `table2`. The
recipes `ibff-hom-f` and `chalamet-layout-f` also have an `@1024` variant since D113 (the AWS run measures them); no ID
reads those rows yet. The cell IDs are `T2-<S|F>-<GEN|PART|HOM|CHL|LANE>-<field>`:

| Field | Meaning | Column | Print |
|---|---|---|---|
| `WORK` | server work, multiples of N cells | `round(work_factor)` | integer |
| `Q` | index queries | `num_queries` | integer |
| `A` | answers | `num_answers` | integer |
| `CELLS` | cells `Answer` runs on per keyword query (M) | `cells_touched / 1e6` | two decimals |
| `QRY` | query (kB) | `query_bytes / 1e3` | size rule |
| `ANS` | answer (kB) | `answer_bytes / 1e3` | size rule |
| `HINT` | hint (MB) | `hint_bytes / 1e6` | size rule |
| `TIME` | time (ms) | `answer_mean_ns / 1e6` | one decimal |

Rows: `GEN` is Σ_gen (`kpir-kvs`), `PART` Σ_part (`ibff`), `HOM` Σ_hom
(`ibff-hom-f`), `CHL` the Chalamet layout, `LANE` Σ_lane (`lanepir`). Text that
repeats these cells (audited under the same IDs): lines 1703 (148.8, 50.4),
1703-1704 (223.4, 71.1), 1710 (143.8 MB, 4.42 MB), 1714 (0.94, 2.82 kB), 1717
(74.1 ms), 1719 (1.47 MB), 1731-1732 (1.01 against 1.13 M cells).

<!-- BEGIN ids:T2 -->
| ID | Current | main.tex | Variants | Bench and column or derivation | Status |
|---|---|---|---|---|---|
| `T2-S-GEN-{WORK,Q,A,CELLS,QRY,ANS,HINT,TIME}` | 3 / 3 / 3 / 3.39 / 196.6 / 194.6 / 82.7 / 148.8 | 1815 | `kpir-kvs-s@256,d3` | `answer`, step `table2` | measured |
| `T2-S-PART-{WORK,Q,A,CELLS,QRY,ANS,HINT,TIME}` | 1 / 3 / 3 / 1.13 / 113.1 / 112.8 / 143.8 / 50.4 | 1816-1817 | `ibff-s@256,d3` | `answer`, step `table2` | measured |
| `T2-S-LANE-{WORK,Q,A,CELLS,QRY,ANS,HINT,TIME}` | 1 / 1 / 1 / 1.01 / 61.1 / 62.0 / 79.1 / 44.4 | 1818-1819 | `lanepir-s@256` | `answer`, step `table2` | measured |
| `T2-F-GEN-{WORK,Q,A,CELLS,QRY,ANS,HINT,TIME}` | 3 / 3 / 3 / 3.39 / 13566 / 2.82 / 1.47 / 223.4 | 1822-1823 | `kpir-kvs-f@256,d3` | `answer`, step `table2` | measured |
| `T2-F-PART-{WORK,Q,A,CELLS,QRY,ANS,HINT,TIME}` | 1 / 3 / 3 / 1.13 / 4522 / 2.82 / 4.42 / 71.1 | 1824-1825 | `ibff-f@256,d3` | `answer`, step `table2` | measured |
| `T2-F-HOM-{WORK,Q,A,CELLS,QRY,ANS,HINT,TIME}` | 1 / 3 / 1 / 1.13 / 4522 / 0.94 / 4.42 / 71.1 | 1826-1827 | `ibff-hom-f@256,d3` | `answer`, step `table2` (time = answer_partial x d + aggregate, N10) | measured |
| `T2-F-CHL-{WORK,Q,A,CELLS,QRY,ANS,HINT,TIME}` | 1 / 1 / 1 / 1.13 / 4522 / 0.94 / 1.47 / 74.1 | 1828-1829 | `chalamet-layout-f@256` | `answer`, step `table2` | measured |
| `T2-F-LANE-{WORK,Q,A,CELLS,QRY,ANS,HINT,TIME}` | 1 / 1 / 1 / 1.01 / 1010 / 3.76 / 5.89 / 65.3 | 1830-1831 | `lanepir-f@256` | `answer`, step `table2` | measured |
| `T2-F-HOM-AGG` | none (new) | 1836-1837, 1860 | `ibff-hom-f@256,d3` | `answer`: `agg_mean_ns` (the 2w additions alone) | measured |
| `T2-F-HOM-VS-PART` | equal to the Sigma_part time (dagger) | 1827, 1836-1837 | `ibff-hom-f@256,d3`, `ibff-f@256,d3` | `answer_mean_ns(hom) / answer_mean_ns(part)` | derived |
<!-- END ids:T2 -->

### Group T3: Table III (`tab:sota`)

Step `table3`. The cell IDs are `T3-<KPI|RISE|LANE|CHAL>-<S|F>-<field>`; sizes,
map and `e` are at 256 B, `T256` and `T1K` are the times of the `@256` and
`@1024` variants:

| Field | Column | Print |
|---|---|---|
| `QRY`, `ANS`, `HINT` | `query_bytes / 1e3`, `answer_bytes / 1e3`, `hint_bytes / 1e6` | size rule |
| `MAP` | `map_bytes / 1e3` | integer, `0` bold |
| `E` | `expansion` | three decimals |
| `T256`, `T1K` | `answer_mean_ns / 1e6` of `@256`, `@1024` | one decimal |

The `KPI`, `RISE` and `CHAL` rows can come from the authors' code (section 1).
The session sentence at lines 1649-1651 and 1804-1805 ("a few percent on the
square shape, up to 20 percent on the tall one") is a statement about the two
sessions, not a pipeline value; `T3-SESSION-VAR` records the worst difference of
a variant measured in both tables.

<!-- BEGIN ids:T3 -->
| ID | Current | main.tex | Variants | Bench and column or derivation | Status |
|---|---|---|---|---|---|
| `T3-KPI-S-{QRY,ANS,HINT,MAP,E,T256,T1K}` | 61.3 / 72.4 / 92.3 / 311 / 1.180 / 49.9 / 253.9 | 1913 | `kpir-index-s@256`, `@1024` | `answer`, step `table3` | measured |
| `T3-RISE-S-{QRY,ANS,HINT,MAP,E,T256,T1K}` | 127.1 / 124.1 / 158.2 / 0 / 1.049 / 46.0 / 175.7 | 1914 | `risepir-s@256`, `@1024` | `answer`, step `table3` | measured |
| `T3-LANE-S-{QRY,ANS,HINT,MAP,E,T256,T1K}` | 61.1 / 62.0 / 79.1 / 0 / 1.009 / 42.9 / 165.0 | 1915-1916 | `lanepir-s@256`, `@1024` | `answer`, step `table3` | measured |
| `T3-CHAL-F-{QRY,ANS,HINT,MAP,E,T256,T1K}` | 4522 / 0.92 / 1.44 / 0 / 1.130 / 70.1 / 282.5 | 1919-1920 | `chalamet-f@256`, `@1024` (native, f = 32) | `answer`, step `table3`; external twin under `baselines/chalamet` | measured |
| `T3-RISE-F-{QRY,ANS,HINT,MAP,E,T256,T1K}` | 4194 / 3.77 / 5.91 / 0 / 1.049 / 62.3 / 247.5 | 1921 | `risepir-f@256`, `@1024` | `answer`, step `table3` | measured |
| `T3-LANE-F-{QRY,ANS,HINT,MAP,E,T256,T1K}` | 1010 / 3.76 / 5.89 / 0 / 1.010 / 57.8 / 230.7 | 1922-1923 | `lanepir-f@256`, `@1024` | `answer`, step `table3` | measured |
| `T3-SESSION-VAR` | none (new) | 1794-1796, 1949-1950 | all T2 and T3 pairs | worst relative difference of a recipe in both tables | derived |
<!-- END ids:T3 -->

### Group P-STEPS: prose of Sec. VII-B

Derived from the Table II variants and the `@1024` variants of the same recipes.
`GEN-OVER-PART` and `WITHIN5` run over the `kpir-kvs-{s,f}@{256,1024},d{3,4}`
settings that were measured (the cut table of the plan may drop some).

<!-- BEGIN ids:P-STEPS -->
| ID | Current | main.tex | Variants | Bench and column or derivation | Status |
|---|---|---|---|---|---|
| `GEN-OVER-PART` | 2.94–4.11 | 293, 1851 | `kpir-kvs-{s,f}@{256,1024},d{3,4}` over `ibff-*` | min and max of the time ratio over the settings measured | derived |
| `WITHIN5` | yes | 293, 1852 | same | ratio / d within 5 percent in every setting measured | derived |
| `QSHRINK-S` | 1.74 | 1853 | `kpir-kvs-s@256,d3`, `ibff-s@256,d3` | `query_bytes` ratio | derived |
| `QSHRINK-F` | 3 | 1853 | `kpir-kvs-f@256,d3`, `ibff-f@256,d3` | `query_bytes` ratio | derived |
| `HINT-S` | 143.8 | 1855 | `ibff-s@256,d3` | `hint_bytes` / 1e6 | measured |
| `HINT-F` | 4.42 | 1855 | `ibff-f@256,d3` | `hint_bytes` / 1e6 | measured |
| `HOM-ANS` | 0.94 against 2.82 | 1859 | `ibff-hom-f@256,d3`, `ibff-f@256,d3` | `answer_bytes` / 1e3 | measured |
| `CHL-VS-PART` | 74.1, within 5 percent | 1861-1862 | `chalamet-layout-f@256`, `ibff-f@256,d3` | time, and its ratio to the Sigma_part time | derived |
| `CHL-HINT` | 1.47 | 1841, 1864 | `chalamet-layout-f@256` | `hint_bytes` / 1e6 | measured |
| `LANE-S-TIME` | 70 | 1871 | `lanepir-s@256`, `kpir-kvs-s@256,d3` | `1 - t_lane / t_gen`, percent | derived |
| `LANE-S-COMM` | a third | 1871 | same | `query_bytes` and `answer_bytes` ratios | derived |
| `LANE-F-QRY` | 4.5 | 296, 1872 | `lanepir-f@256`, `ibff-f@256,d3` | `query_bytes` ratio | derived |
| `LANE-F-QRY-SPLIT` | 4, 1.12 | 1873-1874 | same | `lanes`, expansion ratio | derived |
| `LANE-F-ANS-HINT` | four times | 297, 1875 | `lanepir-f@256`, `chalamet-layout-f@256` | `answer_bytes` and `hint_bytes` ratios | derived |
| `LANE-F-FASTER` | 1.01, 1.13 | 1876-1877 | `lanepir-f@256`, `ibff-f@256,d3` | `cells_touched` / 1e6 | measured |
| `1K-LANE-S-TIME` | 172.1 | 1879 | `lanepir-s@1024` | `answer_mean_ns` / 1e6 | measured |
| `1K-KVS-S-TIME` | 583.4 | 1880 | `kpir-kvs-s@1024,d3` | `answer_mean_ns` / 1e6 | measured |
| `1K-PART-S-TIME` | 194.1 | 1880 | `ibff-s@1024,d3` | `answer_mean_ns` / 1e6 | measured |
| `1K-COMM` | 3.2 | 1880-1881 | `lanepir-s@1024`, `kpir-kvs-s@1024,d3` | `(query + answer)` bytes ratio | derived |
| `BFF-NO-SIMPLE` | almost none of its keys | 1882-1884, 2306 | see `APPB-COUNT` | share of keys with three probes in one lane | derived |
<!-- END ids:P-STEPS -->

### Group P-SOTA: prose of Sec. VII-C

Derived from the rows of Table III as printed (so a dagger row feeds the claim
that mentions it), and from the `@1024` answer rows for the hint and `e` claims.

<!-- BEGIN ids:P-SOTA -->
| ID | Current | main.tex | Variants | Bench and column or derivation | Status |
|---|---|---|---|---|---|
| `S-TIME-256` | 14 | 294, 1275, 1929 | `lanepir-s@256`, `kpir-index-s@256` | `1 - t_lane / t_kpi`, percent | derived |
| `S-TIME-1K` | 35 | 294, 1275, 1929 | `@1024` | same | derived |
| `S-HINT-256` | 14 | 1930 | `@256` | `1 - hint_lane / hint_kpi`, percent | derived |
| `S-HINT-1K` | 32 | 1930 | `@1024` | same | derived |
| `E-KPI` | 1.180 / 1.381 against 1.009 / 1.008 | 1913, 1916, 1931-1932, 2330 | `kpir-index-s`, `lanepir-s`, both sizes | `expansion` | measured |
| `W-KPI` | 918 against 1032 | 1933 | `lanepir-s@1024`, `kpir-index-s@1024` | `w` | measured |
| `MAP-KPI` | 311 | 1913, 1935, 2328 | `kpir-index-s@256` | `map_bytes` / 1e3 | measured |
| `RISE-COMM` | half | 1940 | `lanepir-s@256`, `risepir-s@256` | `(query + answer)` ratio | derived |
| `RISE-HINT` | half | 1940 | same | `hint_bytes` ratio | derived |
| `RISE-TIME` | 6–7 | 1942 | same, `@256` and `@1024` | `1 - t_lane / t_rise`, percent, range | derived |
| `F-CHAL-TIME` | 18 | 1275, 1945 | `lanepir-f`, `chalamet-f` (or authors' code) | `1 - t_lane / t_chal`, percent, both sizes | derived |
| `F-CHAL-QRY` | 4.5 | 296, 1946 | same | `query_bytes` ratio | derived |
| `F-LANE-ANSHINT` | about four times | 297, 1947 | same | answer and hint ratios, `lanes` | derived |
| `F-RISE-QRY` | 4.2 | 1952-1953 | `risepir-f@256`, `lanepir-f@256` | `query_bytes` ratio | derived |
| `F-RISE-ANSHINT` | about the same | 1952 | same | answer and hint ratios | derived |
<!-- END ids:P-SOTA -->

### Group EXP: expansion (Fig. expansion, Table I, App. B and C)

Step `expansion` (`expansion.csv`), summarised to `figures/data/e2_expansion.csv`
(`vid, variant, lanes, seeds, e_min, e_mean, e_max, err_plus, err_minus`; six
decimals; `vid` 1 any-lane, 2 hash-lane, 0 single). The `EXP-*` currents are the
values of the existing figure file. **Gate (D70):** a new `e_mean` per
`(variant, L)` passes if it lies in `[old e_min - 0.005, old e_max + 0.005]` of
that file (the hash tag changed, so values are fresh but distributed alike;
five-seed means differ by up to about 0.01 between streams). A failure fails
`report --verify` (exit 6) and is examined before the paper changes. The
`single` variant runs only at L = 1.

<!-- BEGIN ids:EXP -->
| ID | Current | main.tex | Variants | Bench and column or derivation | Status |
|---|---|---|---|---|---|
| `EXP-ANY-L1-{MEAN,MIN,MAX}` | 1.036543 / 1.025612 / 1.046405 | 1970, 1975, 1988-1993 | `any-lane`, L = 1 | `expand`: `expansion` over 5 seeds | measured |
| `EXP-ANY-L2-{MEAN,MIN,MAX}` | 1.017116 / 1.014976 / 1.021508 | 1970, 1975 | `any-lane`, L = 2 | same | measured |
| `EXP-ANY-L4-{MEAN,MIN,MAX}` | 1.012792 / 1.007820 / 1.018416 | 1970, 1975 | `any-lane`, L = 4 | same | measured |
| `EXP-ANY-L8-{MEAN,MIN,MAX}` | 1.010474 / 1.008928 / 1.012792 | 1970, 1975 | `any-lane`, L = 8 | same | measured |
| `EXP-ANY-L16-{MEAN,MIN,MAX}` | 1.009475 / 1.006592 / 1.012288 | 1970, 1975 | `any-lane`, L = 16 | same | measured |
| `EXP-ANY-L33-{MEAN,MIN,MAX}` | 1.009087 / 1.008018 / 1.010394 | 1970, 1975 | `any-lane`, L = 33 | same | measured |
| `EXP-ANY-L66-{MEAN,MIN,MAX}` | 1.008876 / 1.008216 / 1.009404 | 1970, 1975 | `any-lane`, L = 66 | same | measured |
| `EXP-ANY-L128-{MEAN,MIN,MAX}` | 1.009357 / 1.008512 / 1.009792 | 1970, 1975 | `any-lane`, L = 128 | same | measured |
| `EXP-HASH-L1-{MEAN,MIN,MAX}` | 1.036543 / 1.025612 / 1.046405 | 1970, 1975 | `hash-lane`, L = 1 | same | measured |
| `EXP-HASH-L2-{MEAN,MIN,MAX}` | 1.029776 / 1.023226 / 1.036468 | 1970, 1975 | `hash-lane`, L = 2 | same | measured |
| `EXP-HASH-L4-{MEAN,MIN,MAX}` | 1.036686 / 1.025488 / 1.056056 | 1970, 1975 | `hash-lane`, L = 4 | same | measured |
| `EXP-HASH-L8-{MEAN,MIN,MAX}` | 1.032446 / 1.028544 / 1.037432 | 1970, 1975 | `hash-lane`, L = 8 | same | measured |
| `EXP-HASH-L16-{MEAN,MIN,MAX}` | 1.035322 / 1.028704 / 1.041520 | 1970, 1975 | `hash-lane`, L = 16 | same | measured |
| `EXP-HASH-L33-{MEAN,MIN,MAX}` | 1.038543 / 1.034418 / 1.051281 | 1970, 1975 | `hash-lane`, L = 33 | same | measured |
| `EXP-HASH-L66-{MEAN,MIN,MAX}` | 1.042589 / 1.032240 / 1.053030 | 1970, 1975 | `hash-lane`, L = 66 | same | measured |
| `EXP-HASH-L128-{MEAN,MIN,MAX}` | 1.050445 / 1.043840 / 1.058688 | 1970, 1975 | `hash-lane`, L = 128 | same | measured |
| `EXP-SINGLE-L1-{MEAN,MIN,MAX}` | 1.036543 / 1.025612 / 1.046405 | 1970, 1975 | `single`, L = 1 only (D70) | same | measured |
| `ONE-RIBBON` | 1.037 | 1591, 1985, 2000 | `any-lane`, L = 1 | `e_mean` at L = 1 | derived |
| `ANY-RANGE` | 1.009–1.013 | 288, 729, 745, 1586, 1592, 1698, 1714, 1744, 1991, 2002-2003, 2345 | `any-lane` | range of `e_mean` for L >= 4 | derived |
| `HASH-RANGE` | 1.03–1.05 | 1592, 1992, 2004, 2345 | `hash-lane` | range of `e_mean`, two decimals | derived |
| `HASH-128` | 1.05 | 2004 | `hash-lane`, L = 128 | `e_mean`, two decimals | derived |
| `HASH-ANALYTIC` | 1.02–1.04 | 2344 | formula, L = 66 to 128 | `1 + sqrt(2 L ln L / m)` | analytic |
| `BFF-E-RANGE` | 1.125–1.156 | 192, 714, 739, 743, 1006 | `kpir-kvs-*`, `ibff-*` | range of `expansion` over the settings measured (Table I) | derived |
| `BFF-E-LINE` | 1.13 | 259, 1713, 1769, 1977-1979, 2001 | `kpir-kvs-*@256,d3` | `expansion`, two decimals | measured |
| `ANYLANE-FULL` | over 99 percent | 2361 | `any-lane` | mean fill of the closed lanes, `(m / rho - last_lane_fill) / (lanes_used - 1)` | derived |
| `PLA-E-RANGE` | 1.18–1.38 | 744, 2330 | `kpir-index-s` | range of `expansion`, two decimals | derived |
| `BFF-3E` | 3.4 | 718 | `kpir-kvs-s@256,d3` | `3 x expansion`, one decimal | derived |
| `RISE-E-APPROX` | 1.05 | 742 | `risepir-s@256`, `risepir-f@256` | `expansion`, two decimals | derived |
| `KPIR-HASH-E` | 1.142 to 1.873 | 709, 738 | literature (Hao et al.) | quoted; no pipeline value | literature |
| `MPHF-BITS` | 1.44 bits; 1.56 to 1.8; 0.2 MB | 722-724, 740 | literature (N5) | quoted; no pipeline value | literature |
| `BFF-SEGMENT` | 4.8 m^0.58 cells | 893 | literature (binary fuse filter) | quoted; no pipeline value | literature |
<!-- END ids:EXP -->

### Group APPB: Appendix B count

Step `appb` (`appb.csv`): the keys whose three BFF probes share a lane when the
array is laid out row-major (lane of cell `i` is `i mod L`) at L = 69,
`appb --m 1000000 --lanes 69 --seeds 1..3`; expected `m / L^(d-1)`, about 210.

<!-- BEGIN ids:APPB -->
| ID | Current | main.tex | Variants | Bench and column or derivation | Status |
|---|---|---|---|---|---|
| `APPB-COUNT` | 178–219 | 2303-2305, 1882-1884 | BFF, m = 10^6, L = 69, seeds 1 to 3 | `appb`: `count` over the seeds | measured |
| `APPB-LANES` | 69 | 2303 | BFF, m = 10^6 | `appb`: `lanes` | measured |
| `APPB-EXPECT` | 210 | 2304 | BFF, m = 10^6, L = 69 | `appb`: `expected_same_lane` (= m / L^(d-1)) | analytic |
<!-- END ids:APPB -->

### Group SETUP: setup times (Sec. VII-D)

Step `setup`, variants `lanepir-{s,f}@{256,1024}`, three single-threaded
reference trials (`setup_mode = reference`), averaged. `SETUP-<S|F>-<256|1K>-*`
read `fit_s, place_s, solve_s, hint_s, total_s`; `encode_s` = fit + place +
solve + peel. `PLACE-SHARE` is `(fit_s + place_s) / total_s` (D70).
`SETUP-DET` checks that `db_digest` and `hint_digest` are equal across the
trials. A setup run with other than three reference trials fails `--verify`.

<!-- BEGIN ids:SETUP -->
| ID | Current | main.tex | Variants | Bench and column or derivation | Status |
|---|---|---|---|---|---|
| `SETUP-RANGE` | 119–449 | 2012-2013 | `lanepir-{s,f}@{256,1024}` | min and max over the four variants of the mean `total_s` | derived |
| `SETUP-{S,F}-{256,1K}-{FIT,PLACE,SOLVE,HINT,TOTAL}` | none (new) | none (new) | `lanepir-{s,f}@{256,1024}` | `setup`: `fit_s`, `place_s`, `solve_s`, `hint_s`, `total_s` (mean of 3 trials) | measured |
| `SETUP-HINT-SHARE` | half of it or more | 2014-2015 | same | `hint_s / total_s`, range | derived |
| `SETUP-SOLVE-OVER-HINT` | 0.16–0.36 | 2016 | same | `solve_s / hint_s`, range | derived |
| `SETUP-PLACE-SHARE` | up to a third (LanePIR-F at 256 B) | 2017-2018 | same | `(fit_s + place_s) / total_s`, range (D70) | derived |
| `SETUP-DET` | none (new) | none (new) | same | `db_digest` and `hint_digest` equal across the trials | measured |
<!-- END ids:SETUP -->

### Group D: drift against the authors' code (appendix)

`drift` (`drift.md`, `drift.csv`): `D-<pair>-<size>-<quantity>` with pairs
`KPI-S, RISE-S, RISE-F, CHAL-F`, sizes `256` and `1K`, quantities `TIME` (native
over external), `QRY, ANS, HINT, E` (relative difference). The paper prints none
of them today. `HINT` has no value for the IKPIR and Chalamet pairs (their CSVs
carry none).

<!-- BEGIN ids:D -->
| ID | Current | main.tex | Variants | Bench and column or derivation | Status |
|---|---|---|---|---|---|
| `D-{KPI-S,RISE-S,RISE-F,CHAL-F}-{256,1K}-{TIME,QRY,ANS,HINT,E}` | none (new) | none (new) | native `t3` rows against `baselines/` | `drift`: ratio of times, relative difference of the rest | derived |
<!-- END ids:D -->

## 4. Numbers in the paper that no ID covers

Checked against the 2438-line read of `main.tex` of 2026-10-11 (sha256
`d0af804de90cd4c6509c740d014b45e895946da609d86a5c76c6bf0fde64246f`): the
introduction (151-299), the cost analyses and instantiations (684-1020, 1180-1262,
1585-1594, 1690-1731), Evaluation (1734-2018) and Appendices B to D (2276-2378).
Numbers still without an ID are parameters or bounds that the pipeline does not
produce: the arity `d = 3` of the BFF and `d = 4` of RisePIR (lines 1768, 1895),
the 128-bit core-SVP target and the 31 GiB machine (1754, 1763), and the
analytic forms `1/L^2` and `1/L^(d-1)` (249, 2302). To audit any of them, add an
ID to `SPECS`.

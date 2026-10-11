# Reproducibility

How to reproduce the measured numbers of the paper from this repository, what
the numbers do and do not claim, and which steps are the author's by hand.

## 1. What is claimed and what is not

- **Claimed.** Every timing in a paper table is a *contract row*: Criterion
  `=0.5.1` for the native rows, `iter_custom`, 100 samples, 3 s warm-up, 5 s measurement, a pool of
  64 keyword queries, a self-check of 16 present and 16 absent keys before any
  timer starts, one thread, Rust 1.85.0, empty `RUSTFLAGS`, no explicit SIMD
  (ChaCha20 and Keccak dispatch SIMD at runtime off the timed path). Warm-up
  samples are included in `answer_mean_ns`, as in the baselines' own benches;
  the measurement-only mean is recorded beside it. The authors' code runs with
  its own pinned Criterion, recorded per run in the `criterion_version` column
  of `baselines_provenance.csv`: 0.5.1 for IKPIR (`fcfb2b5`) and KPIR-index
  (`a448323`), 0.3.6 for ChalametPIR (`scripts/baselines/chalamet-7a709e6.Cargo.lock`).
- **Claimed.** Sizes are analytic payload lengths (`payload_len`, decimal kB and
  MB), asserted equal to the bytes of the messages the bench built.
- **Not claimed.** No client-side timing is reported. The tall rows with
  `rho = N` report 2^-242.6 to 2^-246.2 as the failure bound (Bernstein tail,
  D117), since FrodoPIR stores centered cells (D116; canonical cells gave about
  2^-32 to 2^-34 under LanePIR's Hoeffding tail, note N2, which centering and the
  Bernstein tail resolve); `delta_target = -40` gates them (D119). Rows
  produced by the CLI, by `--dev`, by a debug build, by the `fast` profile, by
  MockPir (`insecure = 1`), or with any override (`--seed`, `--samples`,
  `--warmup-secs`, `--measurement-secs`, `--selfcheck-keys`, `--allow-debug`,
  `--allow-unpinned`) are not contract rows and never reach a table.
- **Not claimed.** Two sessions are two sessions: Table II and Table III come from
  two VMs of the same type, so the same configuration can differ between them by
  a few percent on the square shape and by up to 20 percent on the tall one.

## 2. The machine

Project `risepir-poc`, zone `us-central1-c`, two `n2d-standard-8` VMs (AMD EPYC
7B12, 8 vCPU, 31 GiB), Ubuntu 24.04, 200 GB pd-ssd, deleted after use. Rust
1.85.0 (pinned by `rust-toolchain.toml`), `RUSTFLAGS` empty (`scripts/lib.sh`
refuses anything else), no `target-cpu`. The host must be idle (`check_idle`
warns when it is not) and the timed paths are single-threaded; untimed
preambles use the parallel twins (`setup_mode = parallel` on `answer` rows).

`docs/bench-machine.md` records the machine block that
`scripts/machine-info.sh --markdown` prints for each VM. **Never touch the
project VM `risepir-c3d`**: no script here names it, and `fetch-results.sh`
refuses it.

Why sessions differ: a VM is a shared host, so the same binary on two VMs of one
type differs by a few percent on the square shape (cache-resident) and by up to
20 percent on the tall one (memory-bound). Table II and III therefore never mix
rows of different VMs inside one comparison: the native row and its authors'-code
twin (section 7) always run in the same session.

## 3. One-command reproduction

```console
$ scripts/reproduce-paper.sh [--dev] [--results-dir DIR] [--resume-from STEP]
                             [--only STEP,..] [--tables 2,3,exp,setup]
                             [--with-baselines] [--skip-setup] [--verify-pins]
                             [--max-mem-gb N] [--dry-run]
```

Preflights (`check_toolchain`, `check_rustflags`, `check_idle`), then every step
below through `scripts/lib.sh`'s `run_step`, which prints the step's expected
wall clock first and, afterwards, logs wall clock, peak RSS, major page faults,
swap before and after and (macOS) the memory compressor's decompression delta to
`<results-dir>/reproduce.log`, warning past the thresholds. Paper runs build
with default features only (no `mock`, no `fast-kernel`).

| Step | What it runs | Dev | Paper (estimate, 09 section 11) |
|---|---|---|---|
| `machine` | `machine-info.sh --markdown` to `machine.md`, plain to `machine.txt` | seconds | seconds |
| `toolchain` | version record in `toolchain.txt`, `cargo build --release --locked`, `cargo bench --no-run --locked` | minutes (cold build) | minutes |
| `pins` | the `pins` subcommand (dev: `--dev --tables 2,3,setup`): write missing pins, verify the rest (exit 3 on drift); with `--verify-pins` it passes `--verify-only` and writes nothing | seconds | about 1 h on the author's first run, minutes after |
| `params` | the `params` subcommand: analytic sizes and constants | seconds | seconds |
| `table2` | `cargo bench --bench answer -- --recipe V` for the 23 Table II variants (`KWPIR_TABLE=t2`) | the dev variants | 6-9 min each, 2.1-3.2 h; peak RSS 20-25 GiB (`kpir-kvs-f@1024,d4`) |
| `table3` | the same for the 12 Table III variants (`t3`) | skipped | about 1.5 h; up to 14 GiB native |
| `expansion` | the `expand` subcommand with `--m 1000000 --beta 128 --eta 4 --lanes 1,2,4,8,16,33,66,128 --seeds 1..5 --variants any-lane,hash-lane --jobs 8` | `expand --dev` | 30-45 min |
| `appb` | the `appb` subcommand with `--m 1000000 --lanes 69 --seeds 1..3` | `appb --dev` | minutes |
| `setup` | `cargo bench --bench setup -- --recipe V --trials 3` for the four `lanepir` variants; runs alone | one trial | 60-90 min |
| `baselines` | `scripts/baselines.sh` (only with `--with-baselines` or when named in `--only`); runs alone | `--dev` | 60-120 min; 11-13 GB for Chalamet at 1 kB |
| `report` | the `report` subcommand with `--verify`, from the VM's own tables (`--table2-from` or `--table3-from` the results directory; the expansion step adds `--figure-baseline docs/data/e2_expansion.paper.csv`) | seconds | seconds |
| `drift` | the `drift` subcommand | seconds | seconds |

Every subcommand is `cargo run --release --locked -p keyword-pir-bench -- <subcommand>`:
the binary is on no `PATH`, and the scripts call it that way.

The two paper VMs run from one git tag (`paper-run-1`):

| VM | `--only` | Variants | Wall clock | Peak RSS |
|---|---|---|---|---|
| A | `--verify-pins --only machine,toolchain,pins,params,table2,expansion,appb,report` | 23 Table II variants: 8 `kpir-kvs`, 8 `ibff`, `ibff-hom-f@{256,1024},d3`, `chalamet-layout-f@{256,1024}`, `lanepir-{s,f}@256`, `lanepir-s@1024`; then `expand`, `appb` | 3.5-5 h | 20-25 GiB |
| B | `--verify-pins --only machine,toolchain,pins,params,table3,setup,baselines,report,drift --with-baselines` | 12 Table III variants: `kpir-index-s` x2, `risepir-s` x2, `risepir-f` x2, `lanepir-{s,f}` x {256,1024}, `chalamet-f` x2; then `setup` (4 variants x 3 trials); then the authors' code | 4-5.5 h | up to 14 GiB native, 11-13 GB Chalamet |

`--dev` runs everything at dev scale (the `dev-s`, `dev-f` and `tiny-*` recipes,
small grids for `expand` and `appb`, one setup trial) and is never a source of
paper numbers; rows carry `table = dev`. The rehearsal takes 3-6 minutes without
baselines and 10-15 minutes with `baselines --dev` (which clones and builds the
three external repositories). Results land in `results/run-<run_id>/` by
default; `results/latest` points at the last successful run.

A failing step stops the run. It shows the last 30 lines of the failed command's
stderr and prints the exact command that resumes it, for example
`scripts/reproduce-paper.sh --results-dir results/run-A --resume-from table2`;
the failure line and that command are also appended to `<results-dir>/reproduce.log`,
so a closed tmux window does not lose them. Every CSV is append-only: restarting
from the top duplicates rows, so a non-empty results directory is refused unless
`--resume-from` is given.

A fresh run writes its `run_id` to `<results-dir>/run_id`. A resumed run (unless
`KWPIR_RUN_ID` is set explicitly) draws `<that id>+r<UTC>`. The report takes the
latest `run_id` per cell (text order, so `base+r...` sorts after `base`), which
keeps "a re-run supersedes"; and `--session` compares the *session* of two run
ids, the part before the first `+`, so the native rows and the baselines of one
VM stay one session across a resume.

When the `baselines` step will run, `reproduce-paper.sh` first runs
`scripts/baselines.sh --fetch-only` once, before the first step (a preflight, not
a step): it clones the three repositories at their pinned commits while the SSH
session that forwards the agent for the private ChalametPIR repository is open.
It never prompts, and on failure stops with the fix (`ssh -A`, or `gh auth login`
with an https `KWPIR_CHALAMET_REPO_URL`; on a new VM accept GitHub's host key
first with `ssh -T git@github.com`). The baselines step later reuses the
checkouts and needs no credential. Keep the `ssh -A` session open until the log
says the baselines were fetched.

## 4. Provenance columns and how to read a CSV

Every row of every CSV starts with sixteen provenance columns: `bench, recipe,
variant, config, schema, table, run_id, git_commit, machine, rustc, rustflags,
target_features, setup_mode, profile, path, insecure`. `recipe` is the base id and
`variant` the variant id (`kpir-kvs-f@1024;d4`: a CSV field never contains `,`, so
the comma reads `;`); `config` is the first 12 hex digits of the recipe hash;
`table` is `t2`, `t3`, `setup`, `exp` or `dev`; `git_commit` is 12 hex digits,
suffixed `-dirty` for an unclean tree.

- `path = typed` rows ran the monomorphic instance through the zoo; `dyn` rows
  ran the erased layer and are never in a paper table.
- `profile = reference` is the paper profile (verbatim IKPIR kernel, one thread);
  `fast` is threads-only and is never mixed with `reference` in one cell.
- `contract = 1` means the row met the measurement contract; `non_contract`
  lists the reasons otherwise. `insecure = 1` marks MockPir.
- `answer_mean_ns` includes the warm-up samples; `answer_meas_mean_ns` is the
  measurement-only mean (the report warns when they differ by more than 2
  percent).
- Cost columns (`query_bytes`, `answer_bytes`, `hint_bytes`, `map_bytes`,
  `cells_touched`, `work_factor`, `expansion`) are analytic and asserted; the
  server's work is "`Answer` runs `answer_runs` times, each on a database of
  `cells_per_run` cells".

The column definitions are `schema/*.v1.toml`; `docs/paper-numbers.md` section 2
lists what the report reads.

## 5. The ID-to-CSV map and the prose-claims audit

`docs/paper-numbers.md` is the contract: every number the paper prints has an ID,
with its paper location, recipe variants, bench, column and print rule. The
report recomputes each from the CSVs and writes `est-map.md` (ID, value, paper
location) and, in `summary.md`, an audit: the recomputed string beside what the
paper prints today, PASS if equal, DIFFERS if the paper text needs the new
value. `cargo run --release --locked -p keyword-pir-bench -- report --table2-from
results/kwpir-a/run-A --table3-from results/kwpir-b/run-B --verify` also checks
the contract (section 9). Each input is read from the directory of the table that
owns it: `answer.csv`, `params.csv`, `expansion.csv` and `appb.csv` from
`--table2-from` (`answer.csv`, `setup.csv` and `baselines/` from `--table3-from`);
the results directory serves only when a table directory is not given.
`summary.md` lists the directory of each input.

## 6. Determinism: pins, seeds, digests

- **Pins.** A recipe's `[expect."<variant>"]` table pins what the placement fit
  produced (`rho`, `lanes`, `cells_total`, ...). The `pins` step writes missing
  pins into `recipes/*.toml` on the author's first run (the author reviews and
  commits them, then cuts the tag) and verifies present ones on every later run:
  exit 3 on drift. A paper recipe without a pin refuses to run unless
  `--allow-unpinned`, which clears `contract`. At `--dev` scale pins go to
  `pins.dev.toml` in the results directory, written on the first run and
  verified on the second, so a pipeline test never dirties the tree.
- **Seeds.** Every recipe has a master seed (`label:keyword-pir/<id>`); all
  randomness derives from it. `--seed` overrides it and clears `contract`.
- **Digests.** `db_digest` and `hint_digest` (SHA-256) are equal across the
  three setup trials (`SETUP-DET`); the report fails verification otherwise.
- **`--resume-from`.** See section 3.

## 7. Cross-checks

- **Baselines and the drift table.** `scripts/baselines.sh` re-measures IKPIR
  (`fcfb2b540c1cfa92c2de5ec818db3aa9fc817395`; RisePIR-S and RisePIR-F, arity 4,
  bucket 1), KPIR-index (`a448323c29a024061c070f339391bae45f759915`) and ChalametPIR
  (`7a709e68c835208f396cdc5f9715808e0b7791f8`, private: needs the forwarded SSH
  agent) at their pinned commits, in `${KWPIR_BASELINES_DIR:-$XDG_CACHE_HOME/
  keyword-pir/baselines}` (outside any directory tree with a `Cargo.toml`), never
  editing a baseline's source, with `cargo +1.85.0 ... --locked`. Chalamet ships no
  lockfile: `scripts/baselines/chalamet-7a709e6.Cargo.lock` is copied in byte for
  byte (it is the lockfile of the LanePIR run; if it is ever missing, build
  Chalamet once at the pinned commit with Rust 1.85.0, copy the resulting
  `Cargo.lock` here and record its sha256 in the commit message). A 24 GB RAM
  guard skips Chalamet at 1 kB on a smaller machine (`--force` overrides; peak
  11-13 GB). The `drift` subcommand compares the native Table III rows with
  these runs (tolerances in `docs/paper-numbers.md` section 1) and the Table III
  rule decides which number prints; **the author confirms the rule**.
- **Plan B (optional insurance).** Run the old repositories' `reproduce-all.sh
  --with-baselines` on a spare VM early. Its numbers are used only as the last
  resort of the cut table, need a sentence in the paper and the artifact README,
  and never replace the framework as the artifact.
- **`scripts/check-ported.sh`** checks that every ported file keeps its header and
  that verbatim files (the LWE kernel) are byte-identical to the pinned source;
  typed monomorphic dispatch through the zoo replaces the kernel-overhead gate
  structurally. The two checks below need the real machine and are the author's.

### Author step: the M1 parity A/B (D70, D81 (7))

Same machine, same session, against LanePIR at `13b6a5a` (the commit of the
paper numbers): the new `lanepir-s@256` and `lanepir-f@256` must match LanePIR's
`lanepir-s-256` and `lanepir-f-256` within **5 percent on the square shape and 10
percent on the tall shape**. In a checkout of the LanePIR repository at that commit
(do not run it inside this repository):

```console
$ LANEPIR_RESULTS_DIR=$PWD/parity-lanepir \
    cargo bench -p lanepir-bench --bench lanepir_answer -- --config lanepir-s-256
$ LANEPIR_RESULTS_DIR=$PWD/parity-lanepir \
    cargo bench -p lanepir-bench --bench lanepir_answer -- --config lanepir-f-256
```

then, in this repository, immediately after (same session, nothing else running):

```console
$ KWPIR_RESULTS_DIR=$PWD/results/parity KWPIR_TABLE=dev \
    cargo bench -p keyword-pir-bench --bench answer -- --recipe lanepir-s@256
$ KWPIR_RESULTS_DIR=$PWD/results/parity KWPIR_TABLE=dev \
    cargo bench -p keyword-pir-bench --bench answer -- --recipe lanepir-f@256
```

Compare `answer_mean_ns` (the column has the same name in both CSVs):

```console
$ col() { awk -F, -v c="$2" 'NR==1{for(i=1;i<=NF;i++)if($i==c)k=i;next}{print $k}' "$1"; }
$ a=$(col parity-lanepir/lanepir_answer.csv answer_mean_ns | tail -1)
$ b=$(col results/parity/answer.csv answer_mean_ns | tail -1)
$ awk -v a="$a" -v b="$b" 'BEGIN{printf "difference %.2f percent\n", 100*(b-a)/a}'
```

(use the last row of each file for the shape just run; repeat per shape). Record
the two differences in the PR body of the release. A larger difference means the
port changed the kernel path or the build profile: run `scripts/check-ported.sh`
and compare `rustc -vV` of the two builds before anything else.

### Author step: the kernel-overhead check

```console
$ cargo bench -p keyword-pir-bench --bench kernel_parity -- --recipe lanepir-f@256
```

The typed `Sigma_lane` `answer` must be within **3 percent** of the PIR's own
`IndexPir::answer` on the same matrix, database and query, both under the
Criterion contract (the raw `matvec_accumulate` loop is a crate-private item of
`keyword-pir-lwe`; see `docs/bench.md`). `kernel_parity` compiles in CI and runs
only here; it is never part of `--dev` or the paper steps.

## 8. Known deviations from the paper

Filled by the run. Known before it:

- **Sigma_hom time (note N10).** Measured directly (`answer_partial` times `d` plus
  `aggregate`) instead of quoting the Sigma_part time; the dagger now points to a
  footnote that states both times, and `agg_mean_ns` records the aggregation
  alone. The footnote text is the author's to reword.
- **Payload bytes (D79).** Native rows report payload bytes, so RisePIR-F prints
  3.76 kB of answer and 5.89 MB of hint where RisePIR's own code adds a 12-byte
  header (8 B epoch + 4 B length) to its query and answer. `drift` reports this
  as EXPLAINED, not FAIL, when the payload agrees to 0.1 percent without the
  header; any other gap is a modelling bug.
- **Closed-lane fill (D80).** LanePIR measures 98.7-99.3 percent at beta = 128
  (about 99.2 percent at paper scale); the paper's "over 99 percent" is the
  author's to reword.
- **Failure bound (D69, N2, D119).** The 13 recipes of the AWS run carry a target
  (2^-40); rows report `log2_delta_pi` with the form named (`paper`, the Bernstein
  tail for a ternary error, D117, or `subgaussian`), never "App. C". N2 is
  resolved by centering (D116) and the Bernstein tail (D117): with FrodoPIR's
  centered cells the tall rows print 2^-242.6 to 2^-246.2 under the paper form at
  `kappa = 9`.
- **Lane bump (note N12).** With `rho=target_load(..)` (`lanepir-f`), when no rho in the
  search range fits the target lanes, the server reseeds and finally fails; it never opens one
  more lane (design `TargetLoadNoBump`, as LanePIR). The paper point does not reach this (the
  first candidate fits, L = 4); the paper's "opens one more lane if no rho in the search range
  fits" is the author's to reword.
- **Table III rule.** See section 7.

## 9. Troubleshooting

| Symptom | Meaning and fix |
|---|---|
| `pins` exits 3 | A fresh fit disagrees with a recipe's `[expect]`. The code or the compiler changed what the placement does. Find out why before re-pinning (section 10). |
| `report --verify` exits 4 | A contract violation, a missing row, pin drift, a CSV that could not be read ("error reading <file>" in `summary.md`), a profile mix, disagreeing repeats, a setup run that is not three reference trials with equal digests, or a session mismatch. `summary.md` lists them under *Issues*. |
| `report --verify` exits 6 | Only the D70 expansion gate failed: a new `e_mean` is outside the old `[e_min, e_max]` plus 0.005. Examine before the paper changes. |
| `drift` exits 5 | A pair of native and authors'-code numbers is out of tolerance; see `drift.md`. |
| `check_rustflags` refuses | `RUSTFLAGS`, `CARGO_BUILD_RUSTFLAGS`, `CARGO_ENCODED_RUSTFLAGS` or a `rustflags` line in `.cargo/config.toml` is set; unset it (CI sets `RUSTFLAGS=""` for the smoke step). |
| Memory preflight refuses | The analytic estimate exceeds 90 percent of RAM (28 GB on the VM); `--max-mem-gb N` changes the limit (it does not clear `contract`). |
| CSV header mismatch | A CSV of an older schema is in the results directory; use a fresh `--results-dir` (the files are append-only). |
| Major page faults above 1000 | The step did not fit in memory; its timed columns cannot be trusted. Re-run it alone on an idle machine. |
| `git clone` of Chalamet fails (the preflight stops the run) | The repository is private: connect with `ssh -A`, or run `gh auth login` on the VM and set `KWPIR_CHALAMET_REPO_URL` to the https URL. On a new VM accept GitHub's host key first: `ssh -T git@github.com`. |
| `report --session` fails after a resume | The native rows and the baselines have run ids of different sessions (the part before the first `+`): the results directory has no `run_id` file, or `KWPIR_RUN_ID` was set by hand. |

## 10. Regenerating pins

`cargo run --release --locked -p keyword-pir-bench -- pins --write --recipe <id>` rewrites a recipe's pins; only the
text of the `[expect."<variant>"]` blocks changes. Do it only when a change to the
placement or the parameters is deliberate (D74), in its own commit with the
reason in the message, and re-run the dependent tables afterwards. Never re-pin to
make a drift go away.

## 11. AWS run (CSF 2027, 2026-10)

The paper benchmark of CSF 2027 runs on AWS with a fixed set of schemes, instead of the two GCP VMs of sections 2 and 3.
The author's decisions are D110 to D119 (`docs/decisions.md`, Part 7).

- **Machines.** Two `r7a.xlarge` instances (AMD EPYC 9R14, Zen 4, 4 vCPU, 32 GiB) in `us-east-1`, Ubuntu 24.04, the machine
  of the CANS paper. Created by hand; `scripts/cloud/provision.sh` accepts this CPU without a warning. Rust 1.85.0,
  `RUSTFLAGS` empty, one thread, as in section 2. The memory preflight stops a variant above 90 percent of RAM (about
  29 GB); such a variant lands in `run-set.failed` and the rest of the set goes on.
- **Only the framework's own code runs.** No authors' baselines (IKPIR, KPIR-index, ChalametPIR) and no drift step, so
  `reproduce-paper.sh` is not used; `scripts/cloud/run-set.sh` runs the bench targets directly (D115).
- **Sets.** `--set answer` runs `answer` on 26 variants (both sizes of `ibff-{s,f}`, `ibff-hom-f`, `kpir-kvs-{s,f}`,
  `kpir-hash-{s,f}`, `risepir-{s,f}`, `chalamet-layout-f`, `kpir-index-s` and `lanepir-{s,f}`); `--set setup-256` and
  `--set setup-1024` run `setup --trials 3` on the 13 variants of each size. VM A runs `answer`, then `setup-256`; VM B runs
  `setup-1024`; each inside tmux. Setup runs alone on its machine.
- **d = 3 only.** The BFF variants run at `d = 3` (no recipe change; the driver selects the `d3` variants).
- **Configurations decided for this run.** RisePIR uses `(arity, bucket) = (2, 4)` (D110); KPIR-index uses `kappa = 9` at
  both sizes (D111); KPIR^hash uses Hao et al.'s `sqrt(m w)` bins, `mean_load` 65 at 256 B and 33 at 1024 B (D112);
  `chalamet-layout-f` and `ibff-hom-f` also run at 1024 B (D113).
- **`kappa` per variant (D118).** The largest `kappa` with `delta_PIR <= 2^-41` (the adapter term is the other half of
  `delta <= 2^-40`): 10 for `risepir-f` and `lanepir-f` at both sizes; 11 at 256 B and 10 at 1024 B for `kpir-hash-f`
  (an override of `pir.kappa`); 9 for every other recipe (all SimplePIR recipes, `ibff-f`, `ibff-hom-f`,
  `chalamet-layout-f`, `kpir-kvs-f`). Since `w = ceil((64 + 8 l) / kappa)`, `w` is 212 (256 B) and 826 (1024 B) at
  `kappa = 10` and 192 (256 B) at `kappa = 11`.
- **Failure-bound gate (D119).** All 13 recipes set `delta_target = -40`, so the bench refuses any measured row whose total
  bound is above it. With the `kappa` above every variant of the run totals at most -51 (`params` shows the PIR term;
  the weakest total is `kpir-hash-f@256`, -55.6). For the tall FrodoPIR rows with `rho = N` (`chalamet-layout-f`,
  `ibff-hom-f`, `kpir-kvs-f`) the paper form is the Bernstein tail (D114, D117), `log2 delta` between -242.6 and -246.2 at
  `kappa = 9` (`crates/pir/lwe/tests/app_pq.rs`); the CSV column `delta_form` is `paper`.
- **Bookkeeping.** `run-set.sh` writes `machine.md`, `toolchain.txt`, `run_id`, `run-set.log`, `run-set.done` and
  `run-set.failed` into the results directory. A failed variant does not stop the set; re-run it with `--resume`. Answer rows
  carry `table = t2` and setup rows `table = setup`, because the report selects by exactly those tags (a row tagged
  otherwise would be dropped). The numbers of the older paper text (RisePIR, KPIR-index at 1 kB) are not those of this run.

```console
# on each VM (clone, then the run tag the author cut after merging the pins)
$ scripts/cloud/provision.sh --ref <tag>        # packages, rustup 1.85.0, release build
$ source ~/.cargo/env && scripts/cloud/provision.sh --verify

# VM A
$ tmux new -s kw 'scripts/cloud/run-set.sh --set answer --results-dir results/aws-a; \
    scripts/cloud/run-set.sh --set setup-256 --results-dir results/aws-a; exec bash'
# VM B
$ tmux new -s kw 'scripts/cloud/run-set.sh --set setup-1024 --results-dir results/aws-b; exec bash'

# a dry run lists the commands and builds nothing but the bench binary
$ scripts/cloud/run-set.sh --set answer --results-dir /tmp/aws-dry --dry-run
```

---

## The author's commands

Nothing here is run by a script; no script creates, stops or deletes a VM. The
binary is on no `PATH`: every `keyword-pir-bench` command is
`cargo run --release --locked -p keyword-pir-bench --`.

```console
# 0. laptop: pins first on a branch, review them, merge them through a PR (CI green,
#    squash-merge), then tag the merge commit on main
$ git switch -c chore/paper-pins origin/main
$ scripts/reproduce-paper.sh --only pins
$ git add recipes && git commit -S -m "chore(recipes): pin the paper-scale fits"
$ git push -u origin chore/paper-pins && gh pr create --fill
$ gh pr merge --squash --delete-branch     # once CI is green
$ git switch main && git pull --ff-only
$ git tag -s paper-run-1 && git push origin paper-run-1

# 1. laptop: two VMs (project risepir-poc; never touch risepir-c3d)
$ gcloud compute instances create kwpir-a --project risepir-poc --zone us-central1-c \
    --machine-type n2d-standard-8 --image-family ubuntu-2404-lts-amd64 \
    --image-project ubuntu-os-cloud --boot-disk-size 200GB --boot-disk-type pd-ssd
$ gcloud compute instances create kwpir-b --project risepir-poc --zone us-central1-c \
    --machine-type n2d-standard-8 --image-family ubuntu-2404-lts-amd64 \
    --image-project ubuntu-os-cloud --boot-disk-size 200GB --boot-disk-type pd-ssd
$ gcloud compute ssh kwpir-a --project risepir-poc --zone us-central1-c -- -A

# 2. on the VM (repeat for kwpir-b); the first git clone also accepts GitHub's host key
$ git clone git@github.com:bao-ninh-orochi/keyword-pir.git && cd keyword-pir
$ scripts/cloud/provision.sh --ref paper-run-1   # packages, rustup 1.85.0, release build
$ source ~/.cargo/env                            # cargo is not on this session's PATH yet
$ scripts/cloud/provision.sh --verify            # warns if HEAD is not at a tag
# dev rehearsal, 10-15 min; on VM B add --with-baselines, which also proves that the
# Chalamet clone works (it needs the forwarded agent: stay in the ssh -A session)
$ scripts/reproduce-paper.sh --dev --results-dir results/dev-rehearsal
$ scripts/reproduce-paper.sh --dev --results-dir results/dev-rehearsal-b --with-baselines   # VM B

# 3. VM A (exec bash keeps the tmux window, and with it the resume hint, after an exit)
$ tmux new -s kw 'scripts/reproduce-paper.sh --results-dir results/run-A --verify-pins --only machine,toolchain,pins,params,table2,expansion,appb,report; exec bash'
# 3'. VM B: keep the ssh -A session open until the log says the baselines were fetched
$ tmux new -s kw 'scripts/reproduce-paper.sh --results-dir results/run-B --verify-pins --only machine,toolchain,pins,params,table3,setup,baselines,report,drift --with-baselines; exec bash'

# 4. laptop: fetch (each lands in results/<instance>/run-X), then the final two-run report
$ scripts/cloud/fetch-results.sh kwpir-a us-central1-c
$ scripts/cloud/fetch-results.sh kwpir-b us-central1-c
$ cargo run --release --locked -p keyword-pir-bench -- report \
    --table2-from results/kwpir-a/run-A --table3-from results/kwpir-b/run-B --session \
    --figure-baseline docs/data/e2_expansion.paper.csv --out-dir results/report --verify

# 5. laptop: delete the VMs when the results are safe
$ gcloud compute instances delete kwpir-a kwpir-b --project risepir-poc --zone us-central1-c
```

`fetch-results.sh` copies the VM's `results/` tree into `results/<instance>/`
(and refuses a non-empty target), so the two runs are `results/kwpir-a/run-A` and
`results/kwpir-b/run-B`. The final report reads each input from the directory of
its table: `params.csv`, `expansion.csv` and `appb.csv` from run-A; `setup.csv`
and `baselines/` from run-B, so the SETUP, EXP, APPB and `D-*` IDs are computed.
`--session` needs the native Table III rows and the baselines to share a session,
which they do on VM B, also across a resume. The pins step on the VM only verifies
(`--verify-pins`; the tag already carries the pins); an exit of 3 there means the
VM disagrees with the laptop and the runs must not start.

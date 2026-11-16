# Reproducibility

How to reproduce the measured numbers of the paper from this repository, what the numbers do and do
not claim, and which steps are the author's by hand. The paper's numbers were measured once, on the
AWS run of 2026-10-11 (decisions D110 to D119, tag `aws-run-1`); its CSVs are archived in this
repository as `results/aws-20261011` (D128), and `keyword-pir-bench report` turns them into the
paper's Tables II to V. Sections 2 and 3 describe that run. The two-VM pipeline of
`scripts/reproduce-paper.sh`, the authors'-code baselines and the drift table are an optional
cross-check that the paper run did not use (sections 7 and 11).

## 1. What is claimed and what is not

- **Claimed.** Every timing in a paper table is a *contract row*: Criterion `=0.5.1`, `iter_custom`, 100
  samples, 3 s warm-up, 5 s measurement, a pool of 64 keyword queries, a self-check of 16 present and 16
  absent keys before any timer starts, one thread, Rust 1.85.0, empty `RUSTFLAGS`, no explicit SIMD
  (ChaCha20 and Keccak dispatch SIMD at runtime off the timed path). Warm-up samples are included in
  `answer_mean_ns`, as in the baselines' own benches; the measurement-only mean is recorded beside it.
- **Claimed.** All times of `Answer` come from one session on one instance, and every scheme is this
  framework's own implementation of the published construction, on one matrix kernel, with the same LWE
  parameters and `f = 64` (the paper compares constructions, not code bases). The setup times at 256 B come
  from a later session of the same instance and those at 1024 B from a second instance of the same type.
- **Claimed.** Sizes are analytic payload lengths (`payload_len`, decimal kB and MB), asserted equal to the
  bytes of the messages the bench built.
- **Not claimed.** No client-side timing is reported. The tall rows with `rho = N` report 2^-242.6 to 2^-246.2 as
  the failure bound (Bernstein tail, D117), since FrodoPIR stores centered cells (D116); `delta_target = -40`
  gates every recipe of the run (D119). Rows produced by the CLI, by `--dev`, by a debug build, by the `fast`
  profile (refused, D123), by MockPir (`insecure = 1`), by a binary built with codegen `RUSTFLAGS` or `CARGO_PROFILE_*`
  variables (`build`), with an LWE dimension that has no security claim (`no-security-claim`), with a thread running
  inside a timed region (`threads`, Linux), or with any override (`--seed`, `--samples`, `--warmup-secs`,
  `--measurement-secs`, `--selfcheck-keys`, `--allow-debug`, `--allow-unpinned`) are not contract rows and never reach
  a table.
- **Not claimed.** The measured numbers of a new run are not the archived ones: a run on another instance
  differs by a few percent on the square shapes and by more on the memory-bound tall ones, and LanePIR's setup
  measured on the current code is shorter than in the archive, because `LanePlacement::encode` no longer places
  every key a second time (D122; the archived numbers stay the paper's). The setup bench also times Setup on a
  materialised store (the synthetic values are built once, untimed), so the setup times of any run made after PRs
  #326 and #333 are lower than the archived run's: by the replayed placement for LanePIR and by the generation of
  the values for every scheme.
- **Not claimed.** The expansion figure and the Appendix B count are not from the AWS run (section 8).

## 2. The machine

Two AWS EC2 `r7a.xlarge` instances (AMD EPYC 9R14, 4 vCPU, 31 GiB usable of a nominal 32 GiB; `us-east-1`),
Ubuntu 24.04.5 LTS, rustc 1.85.0 (pinned by `rust-toolchain.toml`), `RUSTFLAGS` empty (`scripts/lib.sh` refuses
anything else), `target_features = sse2`. The host must be idle (`check_idle` warns when it is not) and the timed
paths are single-threaded; untimed preambles use the parallel twins (`setup_mode = parallel` on `answer` rows).
`docs/bench-machine.md` holds the machine blocks the run captured. The instances were created by hand; no
script here creates, stops or deletes one.

Why sessions differ: an instance is a shared host, so the same binary on two instances of one type differs by a
few percent on the cache-resident shapes and by more on the memory-bound tall ones. This is why the paper takes
every `Answer` time from one session, and why a comparison never mixes rows of two sessions.

## 3. The paper run

The run is one tag, three sets and two instances. The sets are driven by `scripts/cloud/run-set.sh` (D115), which
runs the bench targets directly and writes `machine.md`, `toolchain.txt`, `run_id`, `run-set.log`,
`run-set.done`, `run-set.failed` and `run.json` into its results directory.
The variants of the sets are not listed in the script: they are the variants of the recipes tagged `aws-run`
(`keyword-pir zoo --tag aws-run --variants --arity 3`), and a test ties that list to the archived run.

| Set | Instance | What it runs | Logged wall clock | Peak RSS |
|---|---|---|---|---|
| `answer` | A | `cargo bench --bench answer -- --recipe V` for 26 variants (both sizes of `ibff-{s,f}` at d = 3, `ibff-hom-f`, `kpir-kvs-{s,f}` at d = 3, `kpir-hash-{s,f}`, `risepir-{s,f}`, `chalamet-layout-f`, `kpir-index-s`, `lanepir-{s,f}`), table tag `t2` | 1.1 h | 11.3 GiB |
| `setup-256` | A, after `answer` | `cargo bench --bench setup -- --recipe V --trials 3` for the 13 variants at 256 B, table tag `setup` | 1.2 h | 7.7 GiB |
| `setup-1024` | B | the same at 1024 B | 4.6 h | 10.6 GiB |

The wall clocks and peak RSS are read from the three `run-set.log` files of the archive (the sum of the logged step
wall clocks, the release build and the machine record included; the largest peak RSS of a step). The cost of the
instances is not recorded in the archive. Setup runs alone on its instance. A variant above 90 percent of RAM
(about 29 GB) stops at the memory preflight and lands in `run-set.failed`; the rest of the set goes on and
`--resume` retries it.

Configurations decided for this run:

- RisePIR uses `(arity, bucket) = (2, 4)` (D110); KPIR-index uses `kappa = 9` at both sizes (D111); KPIR^hash uses
  Hao et al.'s `sqrt(m w)` bins, `mean_load` 65 at 256 B and 33 at 1024 B (D112); `chalamet-layout-f` and
  `ibff-hom-f` also run at 1024 B (D113). The BFF variants run at `d = 3` only.
- `kappa` per variant (D118): the largest `kappa` with `delta_PIR <= 2^-41`: 10 for `risepir-f` and `lanepir-f` at
  both sizes; 11 at 256 B and 10 at 1024 B for `kpir-hash-f` (an override of `pir.kappa`); 9 for every other
  recipe. Since `w = ceil((64 + 8 l) / kappa)` with `l` the value length in bytes, `w` is 212 (256 B) and 826
  (1024 B) at `kappa = 10` and 192 (256 B) at `kappa = 11`.
- Failure-bound gate (D119): all 13 recipes set `delta_target = -40`, so the bench refuses any measured row whose
  total bound is above it. Every variant of the run totals at most -51; the weakest total is `kpir-hash-f@256` at
  -55.7 (CSV value -55.673). For the tall FrodoPIR rows with `rho = N` the paper form is the Bernstein tail (D114,
  D117), `log2 delta` between -242.6 and -246.2 at `kappa = 9` (`crates/pir/lwe/tests/app_pq.rs`); the CSV column
  `delta_form` is `paper`.
- Answer rows carry `table = t2` and setup rows `table = setup`, the tags the report selects by.

Step by step (the author's commands; nothing here is run by a script except what the commands name):

```console
# 0. laptop: the repository as a git bundle, so that no credential reaches an instance
#    (an `ssh -A` session would let anything running as root on the instance act as you
#    for as long as it lasts, and the bundle needs none)
$ git bundle create kwpir.bundle --all
$ scp kwpir.bundle <instance>:

# 1. on each instance: packages, rustup 1.85.0, clone from the bundle, release build
$ scripts/cloud/provision.sh --repo ~/kwpir.bundle --ref aws-run-1
$ source ~/.cargo/env && scripts/cloud/provision.sh --verify

# 2. rehearsals (minutes): the driver's dry run, and the dev-scale pipeline of section 11;
#    nothing they write is a paper number
$ scripts/cloud/run-set.sh --set answer --results-dir /tmp/aws-dry --dry-run
$ scripts/reproduce-paper.sh --dev --results-dir results/dev-rehearsal

# 3. instance A, then instance B (each inside tmux; exec bash keeps the window after an exit)
$ tmux new -s kw 'scripts/cloud/run-set.sh --set answer --results-dir results/aws-answer; \
    scripts/cloud/run-set.sh --set setup-256 --results-dir results/aws-setup-256; exec bash'
$ tmux new -s kw 'scripts/cloud/run-set.sh --set setup-1024 --results-dir results/aws-setup-1024; exec bash'

# 4. laptop: fetch every directory with checksums (the VM writes a SHA256SUMS, the laptop verifies
#    every file; a mismatch, a missing or an unlisted file renames the copy *.UNVERIFIED)
$ scripts/cloud/fetch-results-ssh.sh <instance-a> --remote-dir ~/keyword-pir/results/aws-answer \
    --local-dir results/aws-a/aws-answer --ssh-opts "-i <key>.pem"
#    (likewise aws-setup-256 from A, and aws-setup-1024 from B into results/aws-b/)

# 5. laptop: the paper's tables from the three directories; --paper is the paper's main.tex,
#    which is not part of this repository
$ cargo run --release --locked -p keyword-pir-bench -- report \
    --results-dir results/aws-a --table2-from results/aws-a/aws-answer \
    --setup-from results/aws-a/aws-setup-256 --setup-from results/aws-b/aws-setup-1024 \
    --paper <path>/main.tex --out-dir results/report --verify

# 6. laptop, once the results are safe: terminate both instances and delete their volumes
#    (the cloud console or CLI; no script of this repository does it)
```

The archived run is `results/aws-20261011`, with the layout the run produced (`kwpir-a/aws-answer`,
`kwpir-a/aws-setup-256`, `kwpir-b/aws-setup-1024`); its README gives the run ids. The same command on it is

```console
$ A=results/aws-20261011
$ cargo run --release --locked -p keyword-pir-bench -- report --results-dir $A \
    --table2-from $A/kwpir-a/aws-answer --setup-from $A/kwpir-a/aws-setup-256 \
    --setup-from $A/kwpir-b/aws-setup-1024 --paper <path>/main.tex --out-dir /tmp/report --verify
$ scripts/archive-run.sh --check $A     # every file, the list of files and summary.md
```

`report --verify` reproduces every cell of the paper's Tables II to V from the archive, with 574 IDs passing when the contract was re-baselined (D125), one
`DIFFERS` (`CLIENT-RATIO`: the paper's "4.4 times fewer" client multiplications is 4.46, which prints 4.5), and
the IDs of the expansion study, Appendix B and the plan columns reported as NOT RUN, since the run produced no
such CSV. `docs/paper-numbers.md` lists every ID with its source. An archived directory is never edited: its
`SHA256SUMS` covers every file, and `scripts/archive-run.sh` rewrites `summary.md` and `SHA256SUMS` for a new one.

The remote machine block: `scripts/cloud/provision.sh --verify` prints `scripts/machine-info.sh --markdown`.
The archived `run.json` files record `cpu: unknown` (fixed in the code since, not in the archive) and have no `runs`
list: a new run's `run.json` also holds one record per run, with its own run id and commit, the thread verdict, the
CPU affinity and governor, the build, the Answer kernel's dispatch arm and the unnamed setup phases (`docs/bench.md`).

## 4. Provenance columns and how to read a CSV

Every row of every CSV starts with sixteen provenance columns: `bench, recipe, variant, config, schema, table,
run_id, git_commit, machine, rustc, rustflags, target_features, setup_mode, profile, path, insecure`. `recipe` is
the base id and `variant` the variant id (`kpir-kvs-f@1024;d4`: a CSV field never contains `,`, so the comma reads
`;`); `config` is the first 12 hex digits of the recipe hash; `table` is `t2`, `t3`, `setup`, `exp` or `dev`;
`git_commit` is 12 hex digits, suffixed `-dirty` for an unclean tree (untracked sources count).

- `path = typed` rows ran the monomorphic instance through the zoo; `dyn` rows ran the erased layer and are never
  in a paper table.
- `profile = reference` is the paper profile (verbatim IKPIR kernel, one thread); `fast` is threads-only, refused
  by the recipes (D123) and never mixed with `reference` in one cell.
- `contract = 1` means the row met the measurement contract; `non_contract` lists the reasons otherwise.
  `insecure = 1` marks MockPir.
- `answer_mean_ns` includes the warm-up samples; `answer_meas_mean_ns` is the measurement-only mean (the report
  warns when they differ by more than 2 percent).
- Cost columns (`query_bytes`, `answer_bytes`, `hint_bytes`, `map_bytes`, `cells_touched`, `work_factor`,
  `expansion`) are analytic and asserted; the server's work is "`Answer` runs `answer_runs` times, each on a
  database of `cells_per_run` cells".

The column definitions are `schema/*.v1.toml`; `docs/paper-numbers.md` section 2 lists what the report reads.

## 5. The ID-to-CSV map and the prose-claims audit

`docs/paper-numbers.md` is the contract: every number the paper prints has an ID, with its paper location, recipe
variants, bench, column and print rule, read from the final paper. The report recomputes each from the CSVs and
writes `est-map.md` (ID, value, paper location) and, in `summary.md`, an audit: the recomputed string beside what
the paper prints today, PASS if equal, DIFFERS if the paper text needs the new value. `--verify` also checks the
contract (the exit codes are in section 9). The answer rows come from `--table2-from` (whatever their `table` tag;
rows are selected by recipe), the setup rows from every `--setup-from`, and `params.csv`, `expansion.csv` and
`appb.csv` from `--table2-from` when they exist. `summary.md` lists the directory of each input.

## 6. Determinism: pins, seeds, digests

- **Pins.** A recipe's `[expect."<variant>"]` table pins what the placement fit produced (`rho`, `lanes`,
  `cells_total`, ...). The `pins` step writes missing pins into `recipes/*.toml` on the author's first run (the
  author reviews and commits them, then cuts the tag) and verifies present ones on every later run: exit 3 on drift.
  A paper recipe without a pin refuses to run unless `--allow-unpinned`, which clears `contract`. At `--dev` scale
  pins go to `pins.dev.toml` in the results directory, so a pipeline test never dirties the tree. The hash of every
  shipped recipe is frozen by a test (D124).
- **Seeds.** Every recipe has a master seed (`label:keyword-pir/<id>`); all randomness derives from it, so the
  matrix `A`, the lane free rows and the solver seed are fixed and publicly derivable (`SECURITY.md`). `--seed`
  overrides it and clears `contract`; a seeded run has its own dev pins and never reads the recipe's. The bench's
  query RNG is derived from this public seed so that runs are reproducible: it is a measurement harness, not a client
  RNG (a client's query randomness must be fresh and secret).
- **Digests.** `db_digest` (SHA-256) is the digest of the relaxed database of one untimed encode and is the same on
  every row of a run by construction; `hint_digest` is computed per trial from that trial's own public parameters and
  is equal across the three setup trials (`SETUP-DET`), which is the determinism check of the timed trials. A failed
  SETUP-DET writes no setup row, and the report fails verification if the digests of a directory differ.

## 7. Cross-checks (optional; not part of the paper run)

The paper compares only this framework's own implementations. The following checks compare them with the authors'
code or with LanePIR and need the machine and the author.

- **Baselines and the drift table.** `scripts/baselines.sh` re-measures IKPIR
  (`fcfb2b540c1cfa92c2de5ec818db3aa9fc817395`), KPIR-index (`a448323c29a024061c070f339391bae45f759915`) and ChalametPIR
  (`7a709e68c835208f396cdc5f9715808e0b7791f8`, private: it needs a credential for the clone, see below) at their
  pinned commits, in `${KWPIR_BASELINES_DIR:-$XDG_CACHE_HOME/keyword-pir/baselines}` (outside any directory tree with
  a `Cargo.toml`), never editing a baseline's source, with `cargo +1.85.0 ... --locked`; a reused checkout must be
  clean. The authors' code runs with its own pinned Criterion, recorded in the `criterion_version` column of
  `baselines_provenance.csv`: 0.5.1 for IKPIR and KPIR-index, 0.3.6 for ChalametPIR
  (`scripts/baselines/chalamet-7a709e6.Cargo.lock`, copied in byte for byte; ChalametPIR ships no lockfile). The
  ChalametPIR cross-check builds with the native profile through `CARGO_PROFILE_BENCH_*` (`LTO=fat`,
  `CODEGEN_UNITS=1`); the `release_profile` column records the profile each baseline used. A 24 GB RAM guard skips
  ChalametPIR at 1 kB on a smaller machine (`--force` overrides). The licences of the baselines: IKPIR and
  KPIR-index are Apache-2.0 (KPIR-index also MIT), ChalametPIR is MPL-2.0; they are cloned and built, not copied.
  The `drift` subcommand pairs the native rows with these runs at the native configurations (RisePIR at (2, 4),
  KPIR-index at its own `kappa`, a pair whose configuration differs is a SKIP row); `scripts/baselines.sh` itself
  still runs IKPIR at arity 4, bucket 1, so a drift run needs it re-pointed to (2, 4) first (D125). Delivering the
  private ChalametPIR clone: `gh auth login` on the instance and an https `KWPIR_CHALAMET_REPO_URL`, or a forwarded
  agent for the duration of the fetch (`baselines.sh --fetch-only`), on an instance whose GitHub host key was
  installed by `scripts/cloud/provision.sh` (checked against GitHub's published fingerprints, not accepted on first
  use); the checkouts are reused afterwards, so no credential stays on the instance.
- **`scripts/check-ported.sh`** checks that every ported file keeps its header and that verbatim files (the LWE kernel)
  are byte-identical to the pinned source; typed monomorphic dispatch through the zoo replaces the kernel-overhead
  gate structurally.

### Author step: the M1 parity A/B (D70, D81 (7))

Same machine, same session, against LanePIR at `13b6a5a` (the commit of the earlier paper numbers): the new
`lanepir-s@256` and `lanepir-f@256` must match LanePIR's `lanepir-s-256` and `lanepir-f-256` within **5 percent on
the square shape and 10 percent on the tall shape** on `answer_mean_ns`. In a checkout of the LanePIR repository at
that commit (do not run it inside this repository):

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

(use the last row of each file for the shape just run; repeat per shape). A larger difference means the port changed
the kernel path or the build profile: run `scripts/check-ported.sh` and compare `rustc -vV` of the two builds before
anything else.

### Author step: the kernel-overhead check

```console
$ cargo bench -p keyword-pir-bench --bench kernel_parity -- --recipe lanepir-f@256
```

The typed `Sigma_lane` `answer` must be within **3 percent** of the PIR's own `IndexPir::answer` on the same matrix,
database and query, both under the Criterion contract (the raw `matvec_accumulate` loop is a crate-private item of
`keyword-pir-lwe`; see `docs/bench.md`). `kernel_parity` compiles in CI and runs only here; it is never part of
`--dev` or the paper steps.

## 8. Known deviations from the paper

Against the final paper (Section VIII, Appendices B and C). Resolved since the earlier draft: the Sigma_hom dagger
(Table II prints the measured time), the Table III substitution rule (the paper compares only this framework's
implementations), the closed-lane "over 99 percent" (Appendix C prints the whole-array fill, 99.0 to 99.2 percent,
the inverse of the expansion 1.008 to 1.010), the lane bump (Section VII says `Encode` reruns the placement for
other `rho` or hash seeds) and RisePIR-F's old (4, 1) sizes (the (2, 4) row is 6.78 kB of answer and 10.6 MB of hint).
What remains:

- **Encode failure after reseeds (D80, N12).** With `rho = target_load(..)` (`lanepir-f`), when no `rho` in the search
  range fits the target lanes the server reseeds and finally fails; it never opens one more lane
  (`TargetLoadNoBump`, `crates/core/core/src/lane/fit.rs`). The paper point does not reach this: the search stops at its
  first value, 252 526 rows, with `L = 4`.
- **Figure provenance.** The expansion figure (Fig. 7), `ONE-RIBBON` 1.037, `ANY-RANGE` and `HASH-RANGE`, and the
  Appendix B count (178 to 219 keys on three seeds) come from earlier runs of the placement and of the arrays alone,
  not from the AWS run, which had no `expand` or `appb` step. `docs/bench.md` records what is known of the figure file.
  `report` marks their IDs NOT RUN on the archive.
- **Contract mean includes warm-up samples.** `answer_mean_ns` includes the warm-up samples, as the baselines' own
  benches do (bug-compatible); `answer_meas_mean_ns` is the measurement-only mean, and the report warns above 2
  percent. The paper's "mean of at least 100 samples within 0.5 percent of the median" is checked on the kept row.
- **PLA window (D46).** KPIR-index repeats `2 gamma + 3 = 11` cells per row at `gamma = 4`, as the reference code does
  and as Appendix B says; a window needs only `2 gamma + 1`, so the `slack` lane is never read by `Decode`.
- **LanePIR setup on the current code.** The archived LanePIR setup includes the replayed placement; the code now
  reuses the fit's placement (D122), so a new run reports a smaller `Setup` for LanePIR (less than the paper's
  Table V). Nothing in the archive changes.
- **Client-cost ratio.** The paper's "4.4 times fewer" client multiplications for LanePIR-F is 4.46 by the paper's own
  formula, which prints 4.5 (`CLIENT-RATIO`, the one `DIFFERS` of the audit; the paper is the author's to change).
- **Payload bytes (D79).** Native rows report payload bytes; RisePIR's own code adds a 12-byte header (8 B epoch +
  4 B length) to its query and answer. `drift` reports this as EXPLAINED when the payload agrees to 0.1 percent
  without the header.
- **Failure bound (D69, D117, D119).** Rows report `log2_delta_pi` with the form named (`paper`, the Bernstein tail
  for a ternary error, or `subgaussian`), never "App. C" (that is the paper's appendix on the any-lane Ribbon).

## 9. Troubleshooting

| Symptom | Meaning and fix |
|---|---|
| `pins` exits 3 | A fresh fit disagrees with a recipe's `[expect]`. The code or the compiler changed what the placement does. Find out why before re-pinning (section 10). |
| `report --verify` exits 4 | A contract violation, a missing or incomplete row, pin drift, a CSV that could not be read ("error reading <file>" in `summary.md`), a profile mix, disagreeing repeats, a setup run that is not three reference trials with equal digests, an LWE row whose `n` has no security claim, or a session mismatch. `summary.md` lists them under *Issues*. |
| `report --verify` exits 6 | Only the D70 expansion gate failed: a new `e_mean` is outside the old `[e_min, e_max]` plus 0.005 (only when `--figure-baseline` is given). Examine before the paper changes. |
| `drift` exits 5 | A pair of native and authors'-code numbers is out of tolerance, a file could not be read, or nothing was compared; see `drift.md`. |
| `check_rustflags` refuses | `RUSTFLAGS`, `CARGO_BUILD_RUSTFLAGS`, `CARGO_ENCODED_RUSTFLAGS`, `CARGO_PROFILE_BENCH_*` or `CARGO_PROFILE_RELEASE_*`, `CARGO_TARGET_*_RUSTFLAGS`, `CARGO_BUILD_TARGET`, `RUSTC`, or a `rustflags` line in a `.cargo/config.toml` of any parent directory or of `$CARGO_HOME` is set; unset it (CI sets `RUSTFLAGS=""` for the smoke step). |
| Memory preflight refuses | The analytic estimate exceeds 90 percent of RAM (about 29 GB on the instance); `--max-mem-gb N` changes the limit (it does not clear `contract`). |
| CSV header mismatch | A CSV of an older schema is in the results directory; use a fresh `--results-dir` (the files are append-only). |
| `--resume-from` refused | The step is skipped by the current selection (`--only`, `--tables`, `--skip-setup`); name a step that runs. |
| Major page faults above 1000 | The step did not fit in memory; its timed columns cannot be trusted. Re-run it alone on an idle machine. |
| `fetch-results-ssh.sh` leaves `*.UNVERIFIED` | A checksum mismatch, a listed file that is missing or a file that is not listed: the copy cannot be a good run. Fetch it again. |
| `git clone` of ChalametPIR fails (the baselines preflight stops the run) | The repository is private: run `gh auth login` on the instance and set `KWPIR_CHALAMET_REPO_URL` to the https URL, or forward the agent for the fetch only. |
| `report --session` fails after a resume | The native rows and the baselines have run ids of different sessions (the part before the first `+`): the results directory has no `run_id` file, or `KWPIR_RUN_ID` was set by hand. |

## 10. Regenerating pins

`cargo run --release --locked -p keyword-pir-bench -- pins --write --recipe <id>` rewrites a recipe's pins; only the
text of the `[expect."<variant>"]` blocks changes. Do it only when a change to the placement or the parameters is
deliberate (D74), in its own commit with the reason in the message, and re-run the dependent tables afterwards.
Never re-pin to make a drift go away.

## 11. The optional two-session pipeline

`scripts/reproduce-paper.sh` is the pipeline of the earlier plan (D70, D74, D102, D104): two virtual machines, one
tag, the framework's own rows and the authors' code in one session each, and a drift table. The paper run did not use
it (D115), and it is not needed to reproduce the paper's tables. It stays as a cross-check and as the dev rehearsal
(`--dev`, 3 to 6 minutes without baselines). Every subcommand is
`cargo run --release --locked -p keyword-pir-bench -- <subcommand>`: the binary is on no `PATH`.

```console
$ scripts/reproduce-paper.sh [--dev] [--results-dir DIR] [--resume-from STEP]
                             [--only STEP,..] [--tables 2,3,exp,setup]
                             [--with-baselines] [--skip-setup] [--verify-pins]
                             [--max-mem-gb N] [--dry-run]
```

It preflights (`check_toolchain`, `check_rustflags`, `check_idle`), then runs each step through `scripts/lib.sh`'s
`run_step`, which prints the step's expected wall clock first and afterwards logs wall clock, peak RSS, major page
faults and swap to `<results-dir>/reproduce.log`. The steps are `machine`, `toolchain`, `pins`, `params`, `table2`
(Table II variants, `KWPIR_TABLE=t2`), `table3` (`t3`), `expansion` (the `expand` subcommand with `--m 1000000
--beta 128 --eta 4 --lanes 1,2,4,8,16,33,66,128 --seeds 1..5 --variants any-lane,hash-lane --jobs 8`), `appb` (`--m
1000000 --lanes 69 --seeds 1..3`), `setup`, `baselines` (only with `--with-baselines` or `--only`), `report` and
`drift`. Its wall-clock estimates are the earlier plan's and were not measured; the measured wall clocks of the
paper run are in section 3. Paper runs build with default features only (no `mock`, no `fast-kernel`).

A failing step stops the run, shows the last 30 lines of the failed command's stderr and prints the exact command that
resumes it, for example `scripts/reproduce-paper.sh --results-dir results/run-A --resume-from table2`; the line is also
appended to `<results-dir>/reproduce.log`. Every CSV is append-only: restarting from the top duplicates rows, so a
non-empty results directory is refused unless `--resume-from` is given. A fresh run writes its `run_id` to
`<results-dir>/run_id`; a resumed run draws `<that id>+r<UTC>`, which the report treats as a later run of the same
session (the part before the first `+`). `results/latest` is a relative link to the last successful run under
`results/`.

The expansion and Appendix B steps are the ones that produce the CSVs the AWS run lacks:

```console
$ cargo run --release --locked -p keyword-pir-bench -- expand --m 1000000 --beta 128 --eta 4 \
    --lanes 1,2,4,8,16,33,66,128 --seeds 1..5 --variants any-lane,hash-lane --jobs 8
$ cargo run --release --locked -p keyword-pir-bench -- appb --m 1000000 --lanes 69 --seeds 1..3
```

When the `baselines` step will run, `reproduce-paper.sh` first runs `scripts/baselines.sh --fetch-only` once (a
preflight): it clones the three repositories at their pinned commits while the credential for the private ChalametPIR
repository is available, and the baselines step later reuses the checkouts (section 7). Without the baselines step no
credential is needed: deliver the repository as a git bundle (section 3).

<!-- anonymize:begin -->
## 12. The anonymised snapshot for double-blind review

`scripts/anonymize.sh <out-dir>` exports the tracked files of `HEAD` (no history) into an empty
directory and rewrites every identifying string in the copy; the repository itself is never changed.
It refuses a dirty tree unless `--allow-dirty` is given (the uncommitted changes are then not in the
copy: only `HEAD` is exported). The rules: manifest `authors` and `repository`, the NOTICE
copyright holder, the "same author" wording of the crate NOTICE files (ports are credited to the
authors of the cited source), the default clone and baseline URLs (neutral placeholders; the
`KWPIR_*_REPO_URL` overrides and `--repo` still work), cloud project ids, the personal-workflow
tags, and the host names and home directory in `results/aws-20261011` (its `summary.md` and
`SHA256SUMS` are regenerated in the copy, and its README says so). Crate names, `Cargo.lock`, code,
recipes and every `ported.lock` hash are untouched, so the copy builds and tests as the repository does.

```console
$ scripts/anonymize.sh "$TMPDIR/kwpir-anon"          # export, rewrite, then the gate
$ scripts/anonymize.sh --check "$TMPDIR/kwpir-anon"  # only the gate, on any directory
```

The gate is a case-insensitive search of every file and file name for the identity patterns (listed
in the script, the single place they live); any hit prints `file:line` and fails. The copy contains
neither the script nor this section, because both hold the patterns. `scripts/check-attribution.sh`
needs git history and is skipped in the copy; the other `scripts/check-*.sh` run in it unchanged.
<!-- anonymize:end -->

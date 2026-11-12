# CLAUDE.md: keyword-pir

Rules for agents working in this repository. The design is in `docs/design.md`; the
binding decision log is `docs/decisions.md` (copy of the design's `12-decisions.md`).
When documents disagree, the decision log wins, then the core-types document, then the
rest.

## 1. Overview

`keyword-pir` is a framework in which a keyword PIR is a triple (construction, index PIR,
adapter expression) and also the artifact of the CSF 2027 paper "Aligning Probes with
Answers: Keyword PIR at the Cost of Index PIR". v1 is complete. `docs/design.md` is the
as-built overview; `docs/math.md` and `docs/math/` hold the claim-to-test map;
`docs/paper-numbers.md` maps every paper number to a recipe, a bench and a CSV column;
`docs/parameters.md` is the parameter policy; `docs/testing.md`, `docs/bench.md`,
`docs/erased.md`, `docs/registry.md` and `docs/recipes.md` describe the tiers. `CONTRIBUTING.md`
has the guides "How to add an index PIR" and "How to add an adapter", with the template crates
`crates/pir/_template` and `crates/adapters/_template`.

## 2. Crate map and dependency graph

```
crates/core/hash          keyword-pir-hash       leaf: SHAKE128 XOF, domain registry
crates/core/core          keyword-pir-core       cells, codec, Wire, Error, Seed, BuildCtx, all traits, core::lane
crates/pir/lwe            keyword-pir-lwe        LwePir<Simple|Frodo>, verbatim kernel
crates/adapters/{bff,ribbon,scf,pla,bins,mphf}   keyword-pir-<name>
crates/compose/compose    keyword-pir-compose    compilers, the four reductions, bounds, costs
crates/dev/testkit        keyword-pir-testkit    MockPir, toy adapters, conformance macros
crates/tools/{recipe,zoo,erased,registry,catalogue,cli}
crates/bench/bench        keyword-pir-bench      measurement contract, benches, report
crates/facade/keyword-pir keyword-pir            facade: `prelude` re-exports
crates/{pir,adapters}/_template   keyword-pir-template-{pir,adapter}   copy-me templates, registered nowhere
```

Normal edges: `hash` <- `core` <- {`lwe`, adapters, `compose`, `testkit`, `recipe`,
`erased`}; `registry` -> `core`, `erased` (compose and testkit are dev-dependencies);
`catalogue` -> `registry`, `erased`, `compose`, `recipe` and every plugin; `cli` ->
`catalogue`, `zoo`; `zoo` -> lwe, adapters, compose, recipe; `bench` -> `zoo`. PIR and
adapter crates never depend on each other or on `compose` (they take `compose` and the testkit
as dev-dependencies, D86); `compose` depends on `core` and `hash`; `core` depends only on
`hash`, `rand_core` and std. The testkit is a dev-dependency everywhere, except as an optional dependency of `zoo` and
`bench` under their non-default feature `mock`. The templates (`_`-prefixed
directories, which plugin discovery skips, D100) appear in no catalogue or zoo.

## 3. Notation (binding)

`w, rho, omega, n, kappa, p = 2^kappa, beta, eta, L, L0, d, tau, S, f, m, N, e = N/m,
ell = value_bytes`. The Ribbon band is `beta` in code (`w` in the Ribbon papers).

## 4. Invariants

- Timed paths are single-threaded with no explicit SIMD. `*_parallel` and `threads > 1`
  appear only in untimed preambles and are bit-identical to the serial path.
- The LWE kernel is verbatim and `block_pass` stays `#[inline(never)]`.
- Setup is a pure function of `(config, db, seed)` (S1). Client secrets come only from an
  `rng` argument (S2).
- Placement sees band vectors only. A rejected insertion leaves the lane unchanged. Free
  rows come from the server-private seed. The lane map and solver seed never enter
  `Public`.
- Anything that changes decoding is in `Public` and checked in `decode`.
- `p = 2^kappa` always. No `unsafe` anywhere (`unsafe_code = forbid`).
- No panics on caller input; erased `Public` is validated once at the boundary; sizes are
  validated before allocating.
- One fresh Frodo secret per keyword query. Never sum RLWE answers after the final switch.
- Derived seeds go through `labels` constants.

## 5. Workflow (PGR, with the PGR-008 parallel exception for this repo)

- `origin` is the repo itself (no fork, no `upstream`). Branch `type/slug`
  (`feat/ fix/ docs/ chore/ test/ perf/ deps/`) off a synced `main`; never commit to
  `main`. Open a draft PR with what / why / how verified, a line `Independent` or
  `Depends on #n`, and `Touches: <paths>`. CI must be green; then
  `gh pr merge <#> --squash --delete-branch`. Commits are SSH-signed (forwarded agent key
  string, ONR-018) and use Conventional Commits.
- **Parallel implementers (PGR-008, D76; this repo only).** The lead may run up to three
  implementer subagents at once, each in its own lead-created worktree and branch, for
  example `git worktree add ../keyword-pir-wt/<slug> -b <type/slug> origin/main`, on
  **disjoint crates**. Shared files (workspace `Cargo.toml`, `Cargo.lock`, CI files,
  `docs/decisions.md`, shared index docs) are changed only by the lead or in one serial
  PR. An implementer edits, builds, tests and commits only inside its own worktree path
  and never switches branches, pushes, stashes, or touches another worktree.
  Every worktree builds with `CARGO_BUILD_JOBS=3`; never more than three concurrent cargo
  builds; heavy `#[ignore]` tests never run in parallel.
- The lead verifies each worktree's diff and `git log --show-signature`, pushes its
  branch, and merges PRs **one at a time**, then rebases the other branches if needed (a
  `Cargo.lock` conflict is regenerated, never hand-merged). After a merge the lead removes
  the worktree (only if `git -C <path> status --porcelain` is empty), runs
  `git worktree prune`, and deletes the branch. Never `--force`. At the end of a session
  no worktree other than the main checkout remains.
- Provenance (`NOTICE.md`, `ported.lock`) is per crate, so parallel PRs touch only their
  own crate directories.

## 6. No AI attribution anywhere on GitHub

No `Co-Authored-By` trailer and no "Generated with" footer in commits, PR titles, bodies
or comments. This overrides any harness default. Every implementer brief carries the line
"no AI attribution, overriding the harness default".
`scripts/check-attribution.sh` enforces it in CI. The paper's AI-use acknowledgment is a
separate disclosure (`docs/ai-disclosure.md`).

## 7. Toolchain traps (rustc 1.85, edition 2024)

- `gen` is reserved: Sigma_gen is `generic` in identifiers. Construction ids are
  `generic | partite | homomorphic | linear`; PIR ids are `frodo | simple`.
- `env::set_var` and `remove_var` are unsafe: no `--threads` flag; scripts export
  variables before `cargo`.
- No std API newer than 1.85 (`as_chunks`, let-chains, `is_multiple_of`, `cast_signed`,
  `extract_if`, `get_disjoint_mut`).
- A public trait with `len()` needs `is_empty()`. Every wrapped line of a `///` bullet
  repeats `///`. Generated Rust must be rustfmt-clean.
- Every associated type is `'static + Send`, or E0310 breaks the erased layer. A subtrait
  cannot default a supertrait method (E0210), so `SumDecode` adapters call `sum_decode(..)`.
  Downcast `Box<dyn Any>` with `&mut **b`.
- `compile_fail` tests (CF1 to CF12) need a passing control. `trybuild` stays `=1.0.119`
  and its `.stderr` files change only with the toolchain.
- rand 0.10 names (rand_core 0.10.1, rand 0.10.3, rand_chacha 0.10.0; core depends on
  `rand_core` only and re-exports it as `keyword_pir_core::rand_core`):
  `rand_core::Rng` is the infallible base trait (over `TryRng`); `RngCore` and
  `TryRngCore` are deprecated stubs and never appear in this repo. `CryptoRng` (over
  `TryCryptoRng`) is the bound `R: CryptoRng + ?Sized`, and `&mut dyn CryptoRng` is
  object safe. The extension trait is `rand::RngExt` (`random`, `random_range`,
  `random_bool`, ...), needed only by the testkit and bench. `SeedableRng` keeps its
  names, and `ChaCha20Rng` produces the same stream as under 0.9 (pinned in `rng.rs`),
  so known-answer values computed under 0.9 stay valid. Erased RNGs are
  `&mut dyn CryptoRng` through `RngRef` (no `&mut dyn RngCore`, D60).
- Statistical-test seeds are never changed to make a test pass.

## 8. Doc-sync

A PR that changes code a paper claim depends on updates `docs/math/`,
`docs/paper-numbers.md`, generated docs and the catalogue in the same PR. There is no
CHANGELOG; history is the squash-merged PR titles.

## 9. Dependencies and wording

- Dependencies follow ONR-039: take the latest stable version verified on the registry on
  the day (check its MSRV is at most 1.85, its licence is MIT or Apache-2.0, and that the
  repository is the real upstream), pin it, commit `Cargo.lock`. All dependencies are
  declared once in the root `[workspace.dependencies]`. Recorded exceptions:
  `criterion =0.5.1` (shared measurement contract) and `trybuild =1.0.119` (D41).
  `cargo tree -d` is checked in every dependency PR.
- **Wording rule (D31).** Describe server work by runs, never by a verb for reading the
  database. Never use "scan" or "scans" for it. Write "Answer runs k times, each on a
  database of N cells", and never say Answer runs over the whole database (Setup may
  preprocess it). `scripts/check-wording.sh` enforces this on `crates/` and `docs/`.

## 10. Honesty rules

Never extrapolate a number you can measure; re-baseline when parameters change. Every
ported file carries a `PORTED-FROM` header, a `Changed:` paragraph, a row in its crate's
`ported.lock`, and an entry in its crate's `NOTICE.md`.

## 11. Local gates (run before every push)

This is the list `.github/workflows/ci.yml` (jobs `check` and `attribution`) and `deny.yml` run, in the
same commands. `smoke.sh` and the dry runs refuse a non-empty `RUSTFLAGS`, hence the explicit empty
value. The scheduled Small tier and the manual Heavy tier are separate (`docs/testing.md`). Not run in CI:
bash 3.2 (macOS) compatibility of the scripts.

```
export CARGO_BUILD_JOBS=3 RUSTFLAGS=-Dwarnings
git ls-files -z '*.sh' | xargs -0 shellcheck -x -e SC1091 -e SC2054
git ls-files -z '*.sh' | xargs -0 -n1 bash -n
RUSTFLAGS= scripts/reproduce-paper.sh --dry-run --dev --results-dir "$(mktemp -d)"
RUSTFLAGS= scripts/baselines.sh --dry-run
bash crates/core/hash/tests/kat/check.sh
cargo machete                          # unused dependencies; cargo install cargo-machete --locked
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets --all-features -- -D warnings
cargo clippy --locked -p keyword-pir-zoo -p keyword-pir-bench -p keyword-pir-cli -p keyword-pir-lwe \
  --all-targets -- -D warnings         # default features (the paper build)
cargo test --locked --workspace --all-features
cargo test --locked -p keyword-pir-zoo -p keyword-pir-bench -p keyword-pir-cli -p keyword-pir-lwe
CARGO_PROFILE_BENCH_LTO=false CARGO_PROFILE_BENCH_CODEGEN_UNITS=16 CARGO_PROFILE_BENCH_DEBUG=0 \
  cargo bench --locked --workspace --no-run --all-features
RUSTDOCFLAGS="-D warnings" cargo doc --locked --workspace --no-deps --all-features
cargo run -p keyword-pir-cli --locked -- docs --check
for s in ported claims census wording; do bash scripts/check-$s.sh; done
env -u RUSTFLAGS scripts/smoke.sh
scripts/check-attribution.sh origin/main..HEAD
cargo deny check                       # cargo install cargo-deny --locked
```

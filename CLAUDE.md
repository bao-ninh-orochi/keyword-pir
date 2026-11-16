# CLAUDE.md: keyword-pir

Rules for agents working in this repository. The design is in `docs/design.md`; the
binding decision log is `docs/decisions.md` (D1 to D76 originate in the design phase, D77 onwards were written in
this repository; its text is not rewritten, a superseded decision gets a dated note).
When documents disagree, the decision log wins, then `docs/design.md`, then the rest.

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

Normal edges (checked by hand against `cargo metadata`; the last full check is 2026-11-12): `hash` <- `core` <-
{`lwe`, adapters, `compose`, `testkit`, `recipe`, `erased`}. `lwe`, the adapters, `compose` and `testkit` also take
`hash` directly (`recipe` and `erased` take `core` only). `registry` -> `core`, `erased`; `catalogue` -> `registry`,
`erased`, `compose`, `recipe`, `core`, `lwe` and every adapter; `cli` -> `catalogue`, `registry`, `erased`, `recipe`,
`zoo`, `core`; `zoo` -> `core`, `hash`, `lwe`, adapters, `compose`, `recipe`; `bench` -> `zoo` (and it lists the crates
the zoo uses as direct dependencies); the facade `keyword-pir` -> `core`, `hash`, `lwe`, adapters, `compose`,
`recipe`. PIR and adapter crates never depend on each other, nor on `compose`, as normal dependencies: they take
`compose` and the testkit as dev-dependencies (D86), and `bff` and `ribbon` also take `lwe` as a dev-dependency for
their claim tests. `compose` depends on `core` and `hash`; `core` depends on `hash`, `rand_core` and std. The workspace
crates a plugin crate may depend on are `core` and `hash`; it may have external dependencies (`lwe`: `rand_core`,
`rand_chacha`, `zeroize`; `ribbon`, `scf`: `rand_chacha`; `mphf`: `ph`). The testkit is a dev-dependency everywhere,
except as an optional normal dependency of `zoo`, `bench` and `catalogue` under their non-default feature `mock`
(`cli` forwards `mock`) and of the facade under its feature `testkit`. The templates (`_`-prefixed directories, which
plugin discovery skips, D100) appear in no catalogue or zoo. The zoo also holds the synthetic workload and the pin
check that the bench and the CLI share (this supersedes the placement of the workload in D77).

## 3. Notation (binding)

`w, rho, omega, n, kappa, p = 2^kappa, beta, eta, L, L0, d, tau, S, f, m, N, e = N/m,
ell = value_bytes`. The Ribbon band is `beta` in code (`w` in the Ribbon papers).

Where the final paper's notation differs, this table maps it to the code and the docs. Mind the factor 8: the paper's
`ell` counts bits.

| Paper | Code and docs |
|---|---|
| `ell`, the value length in bits (`V = {0,1}^ell`, `w = ceil((f + ell) / kappa)`) | `8 * value_bytes`; in the code and the docs `ell` is the value length in bytes, so the paper's `w` reads `ceil((f + 8 ell) / kappa)` |
| `gamma`, the error of the PLA | `eps` |
| `Phi`, an adapter (`Phi.Locate`, `Phi.Decode`) | `A` or `R` (the adapter type or value) |
| `theta(k)`, the band coefficients of a Ribbon key, `theta_0 = 1` | `c_0, c_1, ..` in the docs; `SumDecode::coefficients` in the code |
| `B`, the `m' x rho` band matrix, and `M`, the solution of `B M = Y` (Lemma 1) | `B` and `M` on `docs/math/lem-lift.md`; older code comments write `M` and `D` |
| `delta_R`, `xi_R`, `delta_lin` | `delta_R`, `xi_R`, `delta_lin` |

## 4. Invariants

Each invariant names what checks it today. "Not mechanically checked" means no test, lint or script fails when it is
broken; do not rely on it.

- The timed paths of the reference kernel profile are single-threaded with no explicit SIMD. The one exception is
  `KernelProfile::Fast` (cargo feature `fast-kernel`; U4, D82 (6)): it runs Answer on threaded row blocks by design and
  is reported separately; no recipe, bench or CLI path selects it (a recipe with `profile.name = "fast"` is refused, D123).
  `*_parallel` and `threads > 1` appear in the reference profile only in untimed preambles and are bit-identical to the
  serial path. Checked:
  `keyword_pir_bench::guard::assert_single_threaded` before a contract run (Linux only); the twins by
  `engine_tests/parallel_equivalence.rs` and `parallel_threads.rs` in `keyword-pir-lwe`. No SIMD: not mechanically
  checked (ChaCha20 and Keccak dispatch SIMD off the timed path).
- The LWE kernel is verbatim and `block_pass` stays `#[inline(never)]`. Checked: `scripts/check-ported.sh` (the
  verbatim files are byte-identical to the pinned source).
- Setup is a pure function of `(config, db, seed)` (S1). Client secrets come only from an `rng` argument (S2).
  Checked: the testkit's `setup_is_pure` and `client_secrets_from_rng_only` (index PIRs), `setup_is_pure` at keyword
  level, and `deterministic` for adapters.
- Placement sees band vectors only. A rejected insertion leaves the lane unchanged. Checked: `reject_leaves_lane` (T1)
  and compose's `thm_lane.rs::placement_never_sees_the_fingerprint`. The lane map and the solver seed never enter
  `Public`: checked for probe adapters by `public_only`; **not mechanically checked for linear adapters**. Free rows and
  the solver seed derive from the recipe's master seed, so they are private only if that seed is secret and uniform
  (`SECURITY.md`); a recipe's `label:` seed is public.
- Anything that changes decoding is in `Public` and checked in `decode`. Checked: `config_mismatch` (A9, R1) for probe
  and linear adapters.
- `p = 2^kappa` always (`PlainSpace::pow2` is the only constructor) and no `unsafe` anywhere (`unsafe_code = forbid`;
  dependencies such as `ph` are outside it, `docs/adapters/mphf.md`).
- No panics on caller input; erased `Public` is validated once at the boundary; sizes are validated before allocating.
  Checked by samples only: `edge_errors`, `no_panic_lite`, `absent_never_panics`, the `smoke_wire_hardening` mutations
  and `Limits` tests. There is no clippy panic lint and no fuzz target (not mechanically checked beyond the samples).
- One fresh Frodo secret per keyword query. Never sum RLWE answers after the final switch. Checked:
  `client_secrets_from_rng_only`, `state_single_use`, `prop_frodo_hom.rs` and the compile-fail case CF10
  (`aggregate` accepts `Partial`s only).
- Derived seeds are `Seed::derive(label)` with a `<crate>/<role>` label (an open registry, D12, D77, D138). The labels
  the reductions share are the constants of `keyword_pir_core::seed::labels` (`ADAPTER`, `PIR`, `PART`) and of
  `compose::laneplace`; every other label is a constant of its crate (the LWE crate's `MATRIX_SEED_LABEL`
  `"lwe/matrix"`, the adapters' own, `keyword_pir_zoo::workload::VALUES_LABEL`, `keyword_pir_bench::instance::RNG_LABEL`),
  and a call site names the constant, never a literal. The labels in `keyword_pir_hash::RESERVED_DOMAINS` belong to the
  hash crate (debug-asserted in `Xof::new`, D126). Not mechanically checked that every call site uses a constant.

## 5. Workflow (branch, PR, self-merge; parallel implementers for this repository)

- `origin` is the repo itself (no fork, no `upstream`). Branch `type/slug`
  (`feat/ fix/ docs/ chore/ test/ perf/ deps/`) off a synced `main`; never commit to
  `main`. Open a draft PR with what / why / how verified, a line `Independent` or
  `Depends on #n`, and `Touches: <paths>`. CI must be green; then
  `gh pr merge <#> --squash --delete-branch`. Commits are SSH-signed (the signing key is the public-key string of the forwarded SSH agent, so no private key lands
  on the machine) and use Conventional Commits.
- **Parallel implementers (D76; this repository only).** The lead may run up to three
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
`scripts/check-attribution.sh` enforces it in CI; it rejects trailers and footers that name Claude or Anthropic, and
links to their sites, not a trailer that names a person. The paper's AI-use acknowledgment is a separate disclosure; it
is in the paper's acknowledgments, not in this repository.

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
  and its `.stderr` files change with the toolchain, and the CF11 snapshot also when a `Mergeable` implementor is added to a
  crate the registry tests link.
- rand 0.10 names (rand_core 0.10.1, rand 0.10.3, rand_chacha 0.10.0; core depends on
  `rand_core` only and re-exports it as `keyword_pir_core::rand_core`):
  `rand_core::Rng` is the infallible base trait (over `TryRng`); `RngCore` and
  `TryRngCore` are deprecated stubs and never appear in this repo. `CryptoRng` (over
  `TryCryptoRng`) is the bound `R: CryptoRng + ?Sized`, and `&mut dyn CryptoRng` is
  object safe. The extension trait is `rand::RngExt` (`random`, `random_range`,
  `random_bool`, ...); `rand` is a dev-dependency of `keyword-pir-lwe` and `keyword-pir-ribbon` only, no
  crate has it as a normal dependency. `SeedableRng` keeps its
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
  `criterion =0.5.1` (shared measurement contract), `trybuild =1.0.119` (D41) and
  `ph =0.11.0` (the client evaluates `ph` on server-supplied bytes and
  `crates/adapters/mphf/src/validate.rs` mirrors its serialized layout; bump it only with a review of
  `ph`'s diff and of `validate.rs`, and `crates/adapters/mphf/tests/ph_layout_kat.rs` fails on a layout change).
  `cargo tree -d` is checked in every dependency PR.
- **Wording rule (D31).** Describe server work by runs, never by a verb for reading the
  database. Never use "scan" or "scans" for it. Write "Answer runs k times, each on a
  database of N cells", and never say Answer runs over the whole database (Setup may
  preprocess it). `scripts/check-wording.sh` enforces this on every text file of the tree (its allow-list names the few exceptions).

## 10. Honesty rules

Never extrapolate a number you can measure; re-baseline when parameters change. When a fix changes what a measured
number would be (LanePIR's setup, D122), the archived run stays as measured and the docs say so where the number is
discussed. Every ported file carries a `PORTED-FROM` header, a `Changed:` paragraph, a row in its crate's
`ported.lock`, and an entry in its crate's `NOTICE.md`; `scripts/check-ported.sh` checks the header line, the lock row
and the verbatim hash, not the `Changed:` paragraph or the `NOTICE.md` entry.

## 11. Local gates (run before every push)

This is the list `.github/workflows/ci.yml` (jobs `check` and `attribution`) and `deny.yml` run, in the
same commands. `smoke.sh` and the dry runs refuse a non-empty `RUSTFLAGS`, hence the explicit empty
value. The scheduled Small tier and the manual Heavy tier are separate (`docs/testing.md`). Not run per pull request:
the default-feature tests (`cargo test --locked -p keyword-pir-zoo -p keyword-pir-bench -p keyword-pir-cli -p keyword-pir-lwe`,
the paper build without `mock` and `fast-kernel`), which job `small` runs weekly and which you run by hand after a change
to feature-gated code; the default-feature clippy line below is per pull request. Not run in CI at all: bash 3.2 (macOS)
compatibility of the scripts.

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
CARGO_PROFILE_BENCH_LTO=false CARGO_PROFILE_BENCH_CODEGEN_UNITS=16 CARGO_PROFILE_BENCH_DEBUG=0 \
  cargo bench --locked --workspace --no-run --all-features
RUSTDOCFLAGS="-D warnings" cargo doc --locked --workspace --no-deps --all-features
cargo run -p keyword-pir-cli --locked -- docs --check
for s in ported claims census wording; do bash scripts/check-$s.sh; done
env -u RUSTFLAGS scripts/smoke.sh
scripts/check-attribution.sh origin/main..HEAD
cargo deny check                       # cargo install cargo-deny --locked
```

After editing the paper's claims, run `scripts/check-claims.sh --paper <path>/main.tex` by hand (the paper
is not in this repository).

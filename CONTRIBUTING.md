# Contributing

This is a personal research repository (PGR workflow, see `CLAUDE.md` section 5). The
rules below apply to every change. The design is `docs/design.md`; the binding decision
log is `docs/decisions.md`.

## Toolchain and bump policy

Rust is pinned to **1.85.0** in `rust-toolchain.toml`; the paper's numbers and the
baselines were measured on it, and every dependency must have an MSRV of at most 1.85.
Bump the pin deliberately, in its own PR, never as a side effect of another change; a
bump invalidates the measurement baselines and the `trybuild` snapshots
(`trybuild =1.0.119`, whose `.stderr` files change only with the toolchain).

Edition 2024 traps (`gen` is reserved, `env::set_var` is unsafe, no std API newer than
1.85) are listed in `CLAUDE.md` section 7.

## Gates

Run before every push. This is the list CI runs (`.github/workflows/ci.yml`, jobs `check` and
`attribution`, and `deny.yml`), command for command; `scripts/smoke.sh` and the dry runs refuse a
non-empty `RUSTFLAGS`, hence the explicit empty value:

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

Tests marked `#[ignore]` take more than about 10 s or 2 GB and are never run in parallel
(`KWPIR_TESTKIT_PROFILE=heavy`, `docs/testing.md`, which also covers the scheduled Small tier and the
manual Heavy tier). The default-feature tests (the paper build without `mock` and `fast-kernel`) are not in the
list: CI runs them weekly in job `small`; run `cargo test --locked -p keyword-pir-zoo -p keyword-pir-bench
-p keyword-pir-cli -p keyword-pir-lwe` by hand after a change to feature-gated code. CI does not test bash 3.2 (macOS)
compatibility of the scripts.

## Lints

`[workspace.lints]` in the root `Cargo.toml` is the one lint table (every crate has `[lints] workspace = true`).
It holds `unsafe_code = "forbid"`, `missing_docs`, `missing_debug_implementations` (a public type that holds a
secret gets a `Debug` that prints no key, state, position or database), `todo`, `dbg_macro` and a **curated part of
`clippy::pedantic`**; the group as a whole is not enabled. CI runs clippy with `-D warnings`, so every lint below is an error there.

| Lint | Why it is on |
|---|---|
| `cast_lossless` | an `as` between integer or float types that `From` expresses cannot change meaning later, a `u64 as u32` can |
| `cloned_instead_of_copied` | a `.cloned()` over `Copy` items hides that nothing is cloned |
| `explicit_iter_loop` | `for x in v.iter_mut()` against `&mut v`: one spelling |
| `manual_let_else` | `let ... else` over a `match` that returns or panics |
| `needless_pass_by_value` | an argument taken by value and only read makes callers clone or lose the value |
| `redundant_closure_for_method_calls` | `\|x\| x.f()` against `T::f` |
| `return_self_not_must_use` | a builder method (`with_*`) whose result is dropped does nothing: a real mistake |
| `semicolon_if_nothing_returned` | the last statement of a unit function ends in `;`, so a later edit cannot change the return type by accident |
| `uninlined_format_args` | `{x}` against `"{}", x` |
| `unnested_or_patterns` | `A \| B` patterns written once |
| `ignored_unit_patterns` | `Ok(())` against `Ok(_)`: a changed `Ok` type fails to compile |

Left out, and why:

- `cast_possible_truncation`, `cast_sign_loss`, `cast_possible_wrap`, `cast_precision_loss`: about 480 casts of counts,
  lengths and positions whose range the sizes (`Limits`, `FingerprintBits`, checked constructors) already bound; a lint
  that cannot see those bounds would need an `allow` on each. The narrowing that matters goes through `try_from` and
  `keyword_pir_core::num`.
- `must_use_candidate` (238 sites, mostly getters) and `missing_errors_doc` / `missing_panics_doc` (the `# Errors`
  sections of the dynamic layer are kept by hand): churn on the public API with no mistake class that
  `return_self_not_must_use` and the default `must_use` on `Result` do not cover.
- `module_name_repetitions`, `too_many_lines`, `similar_names`, `many_single_char_names`, `doc_markdown`,
  `unreadable_literal`, `wildcard_imports`, `items_after_statements`: style, and the cryptographic code names things after
  the paper (`rho`, `omega`, `q`, `Q`).
- `float_cmp`: about forty exact comparisons of values that are exactly representable (pins, `0.0`, powers of two) in
  tests and in the cost model; an epsilon there would weaken them.
- `trivially_copy_pass_by_ref`, `unnecessary_wraps`, `unused_self`: they fire on trait-shaped signatures.

An `#[allow(clippy::..)]` stays only for a lint of this set or of clippy's default groups, with a one-line reason next to it (a
`stub` that passes `()` on purpose, a function that must take its argument by value because it frees it inside a timed
phase). A verbatim port (`ported.lock` row with `verbatim = true`: the LWE kernel files and `ribbon/src/word.rs`) is not
edited; its lints are allowed on the `mod` item in the parent file with the reason "verbatim port".
The lint names are those of clippy 1.85, the pinned toolchain.

## Workspace conventions

- Crate manifests inherit the workspace keys (`version.workspace = true`, and so on) and
  `[lints] workspace = true`. Crates live under `crates/<group>/<dir>/` and join the
  workspace through the `crates/*/*` glob.
- Add a dependency to the root `[workspace.dependencies]` first, then reference it with
  `name = { workspace = true }`. Verify the latest stable version on the registry, its
  MSRV (at most 1.85), its licence and its upstream repository; run `cargo tree -d`.
  `Cargo.lock` is regenerated by cargo, never edited by hand.
- A plugin crate depends on no workspace crate other than `keyword-pir-core` and `keyword-pir-hash` (it may have
  external dependencies: `lwe` takes `rand_core`, `rand_chacha` and `zeroize`, `ribbon` and `scf` take `rand_chacha`,
  `mphf` takes `ph`). PIR and adapter crates never depend on each other as normal dependencies; the testkit and
  `keyword-pir-compose` are dev-dependencies, and `bff` and `ribbon` also take `keyword-pir-lwe` as a
  dev-dependency (D86).
- `unsafe` code is forbidden. Public items are documented (`missing_docs`). Wire types
  never trust a count from the network: validate before allocating, return `Error`, never panic.
- Server work is described by runs, never with the banned word (see `CLAUDE.md` section 9;
  `scripts/check-wording.sh` checks the whole tree).
- A PR that changes code a paper claim depends on updates `docs/math/`, `docs/paper-numbers.md`
  and the generated docs in the same PR (`CLAUDE.md` section 8).

## Workflow

`origin` is the repository itself: no fork. Branch `type/slug` (`feat/ fix/ docs/ chore/
test/ perf/ deps/`) off a synced `main`, never commit to `main`, open a PR (what, why, how
verified, `Independent` or `Depends on #n`, `Touches:`), get CI green, then
`gh pr merge <#> --squash --delete-branch`. Commits are SSH-signed and use Conventional
Commits (`type(scope): summary`). There is no AI attribution in commits, PR titles or bodies
(`scripts/check-attribution.sh`).

**Parallel work (PGR-008, this repository only).** Up to three implementers may work at once,
each in its own git worktree on its own branch (`git worktree add ../keyword-pir-wt/<slug> -b
<type/slug> origin/main`), on disjoint crates. The shared files (root `Cargo.toml`,
`Cargo.lock`, CI files, `docs/decisions.md`, the index docs) change only in one serial PR.
Every worktree builds with `CARGO_BUILD_JOBS=3`, at most three cargo builds run at once, and
PRs merge one at a time. After a merge the worktree is removed (only if clean) and pruned,
and a `Cargo.lock` conflict is regenerated, never hand-merged.

## Licensing

Apache-2.0, inbound = outbound. Ported code keeps its `PORTED-FROM` header
(`// PORTED-FROM: <repo> <path> @ <sha> (<licence>)`, then a `// Changed:` paragraph listing every
edit; verbatim files say `// Changed: nothing`), is listed in its crate's `NOTICE.md`, and has a
row in its crate's `ported.lock` (`path,source_repo,commit,sha256,verbatim`; the hash is of the
body after the header block, as `scripts/check-ported.sh --print-sha <file>` prints it).

## How to add an index PIR

Start from `crates/pir/_template` (package `keyword-pir-template-pir`): a toy, insecure,
plaintext PIR that implements `IndexPir` with `Wire` types and runs `index_pir_conformance!`.
It is not registered anywhere; yours will be.

1. **Copy the template.** `cp -r crates/pir/_template crates/pir/<name>`. In the copy: rename the
   package to `keyword-pir-<name>`, update `description`, `README.md`, `NOTICE.md` and the test
   imports, keep `[lints] workspace = true` and `publish.workspace = true`. Add the crate to the
   root `[workspace.dependencies]` (`keyword-pir-<name> = { path = "crates/pir/<name>", version =
   "0.1" }`). No metadata key is needed: the catalogue test `catalogue_lists_every_workspace_plugin`
   discovers plugins by directory (`crates/pir/*`, `crates/adapters/*`) and skips directories whose
   name starts with `_`, which is why the templates are not listed (D100). Rename your copy's
   directory so it does not start with `_`.
2. **Implement `IndexPir`** (`crates/core/core/src/pir.rs`): the six associated types
   (`Public`, `ClientPriv`, `ServerDb`, `Query`, `QueryState`, `Answer`, all `'static + Send`; the
   three transmitted ones, `Public`, `Query` and `Answer`, implement `Wire`, for example with `wire_struct!`; the
   `QueryState` does not), and `info`,
   `plain_space`, `plan`, `plan_for`, `setup(db, ctx, rng)`, `query`, `answer`, `recover`. Add
   `client_init` if the client can be rebuilt from `pp`, and `requires_equal_parts` for an
   RLWE-like scheme. `plan(&DbShape { cells, width, space })` of the database (law I4) must equal
   `plan_for(pp)`, every payload size in the plan must equal the wire payload, and the arrangement must cover `N`
   cells. Public and server-side
   material is a pure function of `(config, db, ctx.seed())`; client secrets come only from `rng`.
   Validate every size from a `Public` against `Limits` before allocating (`Limits` counts `u32` words: use
   `Limits::check_u16` for a count of `u16` elements, which converts it (two per word), and sum the buffers that are
   live together before one check).

   **Client-keyed PIRs (D144).** A scheme whose client uploads evaluation keys once (Spiral, Respire, YPIR) draws the
   secret key in `setup` from `rng`, keeps it in `ClientPriv`, and puts the evaluation keys into `ServerDb` (`DB~`):
   `setup` simulates the interactive protocol, so the keys never go into `Public`, which stays a function of
   `(config, db, ctx.seed())`. Declare it with `Caps::CLIENT_KEYS` (in `info().caps`, and `flags: Caps::CLIENT_KEYS` in
   the catalogue block of step 5) and report the keys' size in `Sizes::upload` (bytes, one time, in `plan` and
   `plan_for`; 0 without the flag, which the law `upload_matches_caps` checks). The laws S1 and S2 take their keyed
   variants automatically: `setup_is_pure` still compares `Public` across two setup rngs but compares answers across two
   setups with one rng, and `client_secrets_from_rng_only` expects equal first queries from two setups of one rng seed
   under one query rng, a different query from a setup of another rng seed, and a different query under another query
   rng. The same variant of `client_secrets_from_rng_only` (not of `setup_is_pure`, since `DB~` is client-independent)
   applies to a `Caps::STATEFUL_CLIENT` PIR that draws its PRF key and hint in `setup` (RMS24, Piano), with no upload
   and no `CLIENT_KEYS`; its client secret must come from the setup rng. `client_init` stays `Unsupported`, since the
   keys are not in `pp`. Sigma_hom needs one key shared by the `d`
   partitions (the deferred `setup_group`), so a keyed PIR declares no `AdditivePir` yet. `MockPir::keyed()` is the
   testkit's model of such a PIR.
3. **Add capabilities only if true.** `AdditivePir` (`Partial`, `answer_partial`, `finalize`,
   `aggregate`, `recover_sum`, `alignment(pp)`, `log2_correctness_sum`; the sum happens before the
   final switch) and/or `LinearAnswerPir` (`plan_matrix`, `setup_matrix`, `query_vector`,
   `recover_vector`, `matrix_shape`; `y = x . DB` on all `omega` columns). The `on_unimplemented`
   messages name the fix when a construction rejects the type.
4. **Test it.** `tests/conformance.rs` holds one `index_pir_conformance!` line per configuration
   (`index_pir_conformance!(my_pir, MyPir::tiny())`), plus `additive_conformance!` and/or
   `linear_answer_conformance!` for each capability you declare. A real scheme also gets a
   `tests/security_smoke.rs` modelled on `crates/pir/lwe/tests/security_smoke.rs`, whose functions
   are named `smoke_*` and which says in its module doc that it is a sanity check, not a proof.
   Put a claim-named test (`prop_<slug>.rs`) in the crate if it proves a claim of the paper (see
   step 6).
5. **Register it.** Add a `declare_index_pir!` block to `crates/tools/catalogue/src/pirs.rs`
   (the plugin crate itself stays core-only; D64), and add the crate as a dependency of
   `keyword-pir-catalogue`. A parameter without a default must be registered as required (D100).
   The fields are `module`, `ty`, `id`, `name`, `maturity`, `cites`, `summary`, `notes`,
   `crate_name`, `caps: [Additive, LinearAnswer]`, `flags`, `serves: ShapeSupport::..`, `params`,
   `plan`, `build`, `ctor` and `conformance: [index_pir_conformance as <suite>, ..]`; the worked
   examples are in `crates/tools/registry/tests/registry_matrix.rs` and the rules in
   `docs/registry.md`. The macro checks the flags in three layers: an over-claim does not
   compile, an under-claim fails `declared_caps_equal_probed_caps`, and the named conformance
   macros run at the declaration site.
6. **Document it.** The crate `README.md` gives the parameter policy, the correctness bound (state
   which form each bound is, as in `docs/parameters.md`) and the shapes it serves. If it proves a
   claim of the paper, add a row to `docs/math.md`, a page `docs/math/<label with ':' as '-'>.md` and
   a test file `tests/<label with ':' and '-' as '_'>.rs` (`scripts/check-claims.sh` checks all
   three). Ported files get the header, a `NOTICE.md` entry and a `ported.lock` row.
7. **Recipe and generated docs.** For each construction it joins, add `recipes/<id>.toml`
   (`docs/recipes.md`) and list its file stem in the `embed!` macro of
   `crates/tools/zoo/src/recipes.rs`. A recipe tagged `paper` also needs a typed arm in the
   `typed_arms!` table of `crates/tools/zoo/src/arms.rs`; other recipes run through the erased path. **Every recipe
   that names a new `[pir] id` is rejected at parse time** (`pir.id must be frodo or simple (or mock)`), so `run` and
   `docs --check`, which resolves every recipe, fail until the recipe crate knows the id: add it to `PirKind` in
   `crates/tools/recipe/src/recipe/schema.rs` (with its `as_str`, `flavor` and `default_n`) and to `Flavor::from_pir_id` in
   `crates/tools/recipe/src/expr/ids.rs`, which resolves `auto` parameters. For a new PIR also add its id to `PIRS` in
   `crates/tools/catalogue/src/matrix.rs`, a fixed-size array (`[&str; 3]` today), so change its length too: the
   compatibility matrix iterates that list (and `ROWS` for adapters), so a PIR left out of it is missing from
   `docs/compat-matrix.md`. Try it with a dev run, then regenerate the generated docs
   (`docs/catalogue.md`, `docs/compat-matrix.md` and the zoo and CLI pages) and check them:
   ```
   cargo run -p keyword-pir-cli -- run <variant> --m 2000
   cargo run -p keyword-pir-cli -- docs --write
   cargo run -p keyword-pir-cli -- docs --check
   ```
   `run` builds the recipe on a small store and checks present and absent keys (`--keys K` for
   more). `docs --check` also resolves every recipe, so a recipe that does not parse fails it.

## How to add an adapter

Start from `crates/adapters/_template` (package `keyword-pir-template-adapter`): a one-probe
hash-to-bins adapter that implements `Adapter` and `PickDecode` and runs
`adapter_conformance!` and `pick_decode_conformance!`. It is not registered anywhere either.

1. **Copy the template.** `cp -r crates/adapters/_template crates/adapters/<name>`, rename the
   package, README and `NOTICE.md`, add the crate to the root `[workspace.dependencies]`, and keep
   the directory name free of a leading `_` (step 1 of the PIR guide).
2. **Implement `Adapter`** (`crates/core/core/src/adapter.rs`): `name`, `probes`,
   `fingerprint_bits`, `cell_width(codec)`, `encode(kv, codec, ctx)`, `codec(pp)`,
   `geometry(pp)` (and `part_len` for O(1)), `locate`, `decode`, `bounds(pp)` and `plan(shape,
   codec)`, with a `Public` that implements `Wire` and embeds the codec and every setting that
   changes decoding (`wire_struct!` for a named struct). Rules: `locate` and `decode` read only
   `&self`, `pp` and the key (R2); a mismatching `pp` gives `None`, never a wrong value (R1);
   `Public` holds derived seeds only (R3); `locate` lists the whole window (R4). `wire_struct!` writes the encoding but checks no ranges: write `Wire::decode` by hand and reject every field set
   that `encode` cannot produce (see the template). `Limits` counts `u32` words: two `u16` cells per word. Derive every
   seed from `ctx.seed()` through a `<crate>/<role>` label (a `const` next to its use, D77), and report reseeding
   attempts in `EncodeReport`.
   A leaf that produces linear structure implements `LinearAdapter` or `LaneStructure` instead;
   read `crates/adapters/ribbon` (`RibbonLanes`) for the second.
3. **Declare capabilities** by implementing `Partite`, `Windowed` (and `UnitWindowed` if tau = 1),
   `PickDecode` or `SumDecode` (write `decode` as `sum_decode(self, pp, key, cells)`), and
   `Mergeable`. The `on_unimplemented` messages name the fix. A `SumDecode` adapter whose
   coefficients are not all 1 must not implement `Mergeable`; the testkit reports a stale flag.
4. **Test it.** One macro line per capability in `tests/conformance.rs`: `adapter_conformance!`,
   `partite_conformance!`, `windowed_conformance!` (with `sum_decode = true` when it is also a sum
   decoder), `unit_windowed_conformance!`, `pick_decode_conformance!`, `sum_decode_conformance!`,
   `mergeable_conformance!`, `linear_adapter_conformance!` or `lane_structure_conformance!`. Give
   `small_f = <the same adapter with f = 8>` so the false-positive statistics run, and `mismatch =
   <a different configuration>`. `crates/adapters/bins/tests/conformance.rs` is a full example;
   `skip = [(property, reason)]` is allowed and printed, never silent. If the plan is a model
   (not exact), say so in the skip reason and test the model band in its own test.
5. **Register it.** Add a `declare_adapter!` block to `crates/tools/catalogue/src/adapters.rs`
   (the plugin crate itself stays core-only; D64), and add the crate as a dependency of
   `keyword-pir-catalogue`. A parameter without a default must be registered as required (D100).
   The fields are `module`, `ty`, `shape: Probe | Linear | LaneStructure`, `id`, `name`,
   `maturity`, `cites`, `summary`, `notes`, `crate_name`, `caps`, `flags`, `lane_twin`, `decode`,
   `typical_e`, `pp_r`, `probes`, `tau`, `params`, `build`, `ctor` and `conformance`. `lane_twin`
   (D99) is `None` unless a second entry of the same expression id serves under a `LaneStructure`
   compiler (`ribbon` names `Some("ribbon-lane")`); an adapter without a twin used there is
   `no E-UNSERVABLE`. The macro checks the declared capabilities and shape against the type, as
   for a PIR (`docs/registry.md`).
6. **Teach the recipe grammar the id.** Add an `IdDef` for the leaf (its parameters, ranges and
   defaults) to `IDS` in `crates/tools/recipe/src/expr/ids.rs`; an unknown id is a recipe error.
   Add the arm to `typed_arms!` in `crates/tools/zoo/src/arms.rs` if a `paper`-tagged recipe uses it; the
   constructor mapping is the builder fn of that arm in the same file (for example `fn scf`), and
   `crates/tools/zoo/src/params.rs` holds the value helpers (`uint`, `float`, `segment_rule`, `rho_policy`). The
   parameter ranges must agree in three places: the constructor, the `params` of `declare_adapter!`, and the `IdDef`
   in `IDS`. The D107 test checks it only for registered ids. If the adapter is public API, add it to the `prelude` of
   `crates/facade/keyword-pir/src/lib.rs` (the facade does not discover it).
7. **Document it.** `docs/adapters/<name>.md` (expression and parameters, layout, `Public` bytes,
   capabilities, bounds with their `Basis` label, plan, compositions), the crate `README.md`, and a
   claim page (see step 6 of the PIR guide) if new bounds are proved. If you port code: header,
   `NOTICE.md` entry and `ported.lock` row.
8. **Recipes.** One recipe per construction it joins (step 7 of the PIR guide, including the
   `embed!` line and `docs --write`). The compatibility matrix does not discover a new adapter or PIR:
   add a row (an adapter or compiler expression) to `ROWS`, or a column to `PIRS`, in
   `crates/tools/catalogue/src/matrix.rs`, then run `docs --write` to regenerate
   `docs/compat-matrix.md`. The test `every_catalogue_entry_has_a_matrix_row_or_column` fails,
   naming `matrix.rs`, if you forget; a plan-only or test entry is excused only through the
   commented exclusion lists in that test.

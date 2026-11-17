# Testing

How the workspace is tested, what each tier proves, and what the labelled smoke tests do not.
The testing decisions are in `docs/decisions.md` (D84, D86, D95 and the entries it cites); the testkit README lists
every macro and knob.

## Tiers

| Tier | Where | What it checks |
|---|---|---|
| Unit | `src/` of each crate | Ported code against its original tests; arithmetic, codecs, wire. |
| Conformance | `tests/conformance.rs` of each PIR, adapter and construction crate | The laws of the traits, through the testkit macros. |
| Claims | `tests/thm_*.rs`, `prop_*.rs`, `cor_*.rs`, `lem_*.rs`, `fig_*.rs`, `app_*.rs` (named by paper label) | One test file per claim of `docs/math.md`; `scripts/check-claims.sh` checks the files, the pages and (with `--paper`) the paper's labels. |
| Negative controls | `crates/dev/testkit/tests/negative_controls.rs`, `crates/compose/compose/tests/negative_controls.rs` | Each check fails with its specific `FailureKind` on a deliberately broken subject. Not covered: the D96 `map_bytes(pp)` hook, `plan_matches_build` for `HashBins` and `Mphf`, and mutation testing (deferred). |
| Compile-fail | `crates/compose/compose/tests/compile_fail/` (CF1-CF10, CF12, CF9b), `crates/tools/registry/tests/compile_fail/` (CF11 `declare_overclaim`) | trybuild `=1.0.119`; each case has a passing control in `compile_pass/`; `.stderr` files change with the toolchain, and the CF11 snapshot also when a `Mergeable` implementor is added to a crate the registry tests link. |
| Security smoke | `tests/security_smoke.rs` of `keyword-pir-lwe`, `keyword-pir-spiral`, `keyword-pir-respire`, `keyword-pir-rms24`, `keyword-pir-compose`, `keyword-pir-zoo` | Gross leaks only (below). |
| Heavy | `#[ignore]` tests, `KWPIR_TESTKIT_PROFILE=heavy` | More than about 10 s or 2 GB; never run in parallel. |

`KWPIR_TESTKIT_PROFILE=tiny|small|heavy` selects the sizes (default `tiny`, the CI tier).
The conformance macros emit plain `#[test]`s whose sizes follow the profile, so the Small and Heavy
conformance tiers run only when the profile is set.
The LWE conformance suites (`crates/pir/lwe/tests/conformance.rs`) also take their parameters from the tier: Tiny
`n = 64`, `kappa = 8`; Small `n = 256`, `kappa = 9`; Heavy the flavor's default `n` (1566 Frodo, 1275 Simple) at
`kappa = 9`. A fixed `small_*` set of suites runs at `n = 256`, `kappa = 9` in every tier.

Tests outside the macros take their size from the same variable through `Tier::from_env().pick(tiny, small, heavy)`.
A default-tier test that takes more than about 8 s (measured alone in the test profile) and whose assertion is statistical
or scale-driven keeps a small instance in the default tier and moves its expensive configuration to Small, with the
same seeds and the same assertion: the small instance draws a prefix of the large one's samples. The security smoke of
the typed arms (`crates/tools/zoo/tests/security_smoke_arms.rs`) does so: 3 rounds of 300 samples and 100 mutations by
default (about 0.8 s for the file), 6 rounds of 1500 samples and 400 mutations at Small and Heavy (about 8.6 s); its
negative control over `MockPir` keeps the full game in every tier. A claim's named test always exists and runs in the
default tier (`scripts/check-claims.sh`).

The same rule trims the tests of the client-keyed and the DoublePIR crates, where one run of `Answer` costs 0.1 s to 2 s
(measured alone in the test profile on a loaded 8-core machine, before and after):

- `keyword-pir-spiral`: the games of `security_smoke.rs` (3 rounds of 100 queries by default, 6 of 400 at Small; 12.8 s to
  about 2 s), `sum_before_switch.rs` (the stress parameters on 256 items by default, on the 1024 items of the full
  shape at Small; 19 s to 5.5 s), `lemma_rlwe_spiral.rs` (2 index tuples per `d` by default, 6 at Small; 15 s to 5.7 s),
  `q2_table.rs` (the sizes 16, 19 and 30 by default, all of 16 to 30 at Small; 11 s to 2.3 s), `free_first_dim.rs` (3 rows
  by default, 6 at Small) and `round_trip.rs` (the 70-item case of `l256` at Small only).
- `keyword-pir-respire`: `sum_before_compress.rs` (2 and 4 trials by default, 6 and 12 at Small; 11 s to 4.8 s),
  `lemma_rlwe_respire.rs` (fewer tuples and `gamma` patterns by default) and `conformance.rs`: the testkit's
  `edge_errors` answers about 300 mutants of a valid query, so the default tier skips it and runs
  `edge_errors_with_fewer_mutants` (the same law with 40 mutants; 34 s to 14 s for the file), and the Small and Heavy
  tiers run the testkit's check (the suite is capped at Tiny, so only that skip is conditional).
- `keyword-pir-rms24` and the DoublePIR smoke of `keyword-pir-lwe`: the game against the real PIR is 2 rounds of 200
  (rms24) and 3 rounds of 75 (DoublePIR) by default; the negative controls keep the full game.
- `keyword-pir-catalogue`: `agree` assembles every valid cell of a client-keyed PIR but round-trips a store through only
  four of them by default (`KEYED_ROUNDTRIP_TINY` in `crates/tools/catalogue/tests/common/mod.rs`: the cheapest generic
  and partite cell of `spiral` and of `respire`), and through the six of `KEYED_ROUNDTRIP` at Small (`matrix.rs`: 57 s to
  16 s).

Both larger tiers run under the workspace profile `heavy` (`cargo test --profile heavy`, defined in the
root `Cargo.toml`): the `test` profile's overflow checks and debug assertions stay on (an accidental `+` on
a `Z_q` or `Z_2^kappa` value traps, and `ph` keeps the `debug_assert!` guards that `corrupt_memory_safety`
relies on), at opt-level 3 and without the fat LTO of `release`. Never use `cargo test --release` for these
tiers: it builds the test binaries without those guards. The `release` and `bench` profiles are untouched.

| Tier | Where it runs | Command |
|---|---|---|
| Tiny | every PR and push to `main` (`check` job) | `cargo test --locked --workspace --all-features` |
| Small | weekly (`schedule`, Monday 03:41 UTC) and on request, job `small` of `.github/workflows/ci.yml` | `KWPIR_TESTKIT_PROFILE=small cargo test --locked --profile heavy --workspace`, then the default-feature tests below |
| Default features | weekly, in job `small` (not per PR, D143) | `cargo test --locked -p keyword-pir-zoo -p keyword-pir-bench -p keyword-pir-cli -p keyword-pir-lwe` |

The default-feature run is the paper build: no `mock`, no `fast-kernel`. It checks the code behind
`cfg(not(feature = ..))`, for example `mock_recipes_have_no_arm_without_the_feature` (no INSECURE MockPir arm in the paper
build). The per-PR `check` job lints that build (`cargo clippy` on the same four packages) but does not run its tests;
run them by hand after a change to feature-gated code.
| Heavy | manual only (D108): job `heavy`, `workflow_dispatch` with `tier = heavy` | `KWPIR_TESTKIT_PROFILE=heavy cargo test --locked --profile heavy --workspace`, then the same with `-- --ignored --test-threads=1` |

Launch the Heavy tier, or a Small run on request, from the command line with
`gh workflow run ci.yml --ref main -f tier=heavy` (or `-f tier=small`), and follow it with
`gh run watch`. The first command of the Heavy job runs every test, including the conformance tiers at Heavy
sizes; the second runs the `#[ignore]` probes one at a time. Scheduling the Heavy tier is deliberately not
done: it has never been timed in CI, and the private repository has a limited monthly Actions allowance.

## Conformance macros

A subject gets a whole suite from one line, for example
`index_pir_conformance!(frodo_tiny, FrodoPir::tiny())`. Each macro expands to a module of `#[test]`
functions, one per property, and each calls a generic check `checks::<area>::<property>(&X, &Knobs)`.
The families are `index_pir_conformance!`, `additive_conformance!`, `linear_answer_conformance!`,
`adapter_conformance!` (and its windowed, partite, sum-decode and mergeable variants),
`linear_adapter_conformance!`, `lane_structure_conformance!`, `compiler_conformance!` and
`keyword_pir_conformance!`. Reductions need their own types, so `reduction_structure` (KW5) lives in compose's
`thm_*` tests and the alignment rules (KW9) in `alignment_rules.rs`.

## Statistics rules

- Every random choice comes from a `ChaCha20Rng` seeded from SHAKE128 of
  `(suite, property, tier, case)`. A failure prints `suite/property case=N seed=<hex>`, and
  `KWPIR_TESTKIT_SEED=<hex> KWPIR_TESTKIT_CASE=N` replays exactly that case (a check derives everything a case does from the
  case's seed). A malformed `KWPIR_TESTKIT_PROFILE`, `KWPIR_TESTKIT_SEED` or `KWPIR_TESTKIT_CASE` panics instead of being
  ignored.
- **A seed is never changed to make a test pass.** A failing statistical test is a finding.
- **Proptest blocks use a fixed seed.** Each `proptest!` block of the crates that own their tests sets
  `ProptestConfig { rng_algorithm: ChaCha, rng_seed: Fixed(..), failure_persistence: None, .. }` (a `fixed(cases)` helper
  in the file), so two runs draw the same cases and a failure reproduces without a `proptest-regressions` file. Two
  places keep proptest's default random seed: the verbatim files `crates/pir/lwe/src/kernel/matvec.rs` and
  `crates/adapters/ribbon/src/word.rs` (a verbatim file is not edited).
- Rates are checked with the Clopper-Pearson helpers of `testkit::stats` (`claim_not_refuted`,
  `rate_in`) at alpha = 1e-6 per side. `scripts/check-census.sh` bounds the number of call sites (a
  two-sided one counts twice). A call site runs once per conformance suite or loop iteration, so a Tiny run evaluates
  them more often than there are sites (228 in the census's unit, measured 2026-11-12); the budget of 1000 at
  alpha = 1e-6 keeps the family-wise error below 1e-3 with margin. A check that cannot run on its subject reports a
  skip (`[testkit] SKIP suite/property: reason`, counted in `Knobs::skipped`) instead of a silent pass.
- The smoke statistics use the same alpha. A chi-square or KS test rejects iff its p-value is
  below `1e-6`; the p-values come from `testkit::smoke` (regularised incomplete gamma, asymptotic
  Kolmogorov law), checked there against textbook critical values.

## Security smoke tests

**These are sanity checks, not security proofs.** They can catch a query whose bytes visibly depend
on the index, a secret copied into a public value, or a decoder that trusts a count. They say
nothing about the hardness of LWE. Every function is named `smoke_*`, and each file's module doc
starts with that sentence. Subjects: `LwePir` (both flavors) at its conformance parameters
(n = 64, kappa = 8), `DoublePir`, `SpiralPir::tiny()`, `RespirePir` at the toy shape and `Rms24Pir` (each in its
own file), Sigma_lane over `MockPir` (compose) and over LWE (zoo, typed arm
`LinearReduction<LwePir<Frodo>, LanePlacement<RibbonLanes<u128>>>`). Compose's smoke also covers the client paths of
all four reductions (`smoke_client_paths_of_the_four_reductions`: mutated `Public`s through `client_init`, `query` and
`recover`, mutated answers through `recover`), the compiler `Public`s (`smoke_compiler_publics`,
`smoke_linear_compiler_publics`), the distinct seeds of the `d` instances (`smoke_instances_have_distinct_seeds`) and
present against absent keys (`smoke_present_and_absent_keys_probe_alike`).

| Test | What it does |
|---|---|
| `smoke_query_indistinguishable` | 2000 queries for each of two indices, in six rounds. Three statistics: byte-histogram chi-square (homogeneity), per-coordinate mean and variance z-tests (Bonferroni over coordinates), and a two-sample KS on the `u32` words. The advantage is the rejection rate on two indices minus the rate on two query sets of one index. The LWE queries must show no rejection and uniform bytes. |
| `smoke_probe_distribution` | Compose, `PartiteReduction<MockPir, Interleave<ToyBff>>`: the probe positions of each of the `d` queries are uniform on the interior of the partition (a windowed adapter ramps over one segment at each end), and two disjoint key families give homogeneous histograms. |
| `smoke_shape_independent` | Query count, every message length (encoded and payload) and the cells each answer run processes are equal for present and absent keys. The cell-access counts of `decode` are not observable, since a plain `&[u16]` cannot count reads. |
| `smoke_no_secret_in_public` | No window of eight consecutive words of the client secret (or its negation) occurs in `Public` or `Query`; two queries for one key differ in every word. The secret is replayed from the client rng, which the test validates against a recording scheme. |
| `smoke_wire_hardening` | 10 000 random mutations (byte flips, truncation, extension, extreme counts) per wire type: no panic, and a decoded value is never larger than its input (no count is trusted, so nothing is allocated beyond the input). A corrupt erased `Public` is `Err` at `DynPir::bind_public`. |

**Negative controls.** The distinguisher is only believed if it flags known leaks with advantage
above 0.99: `MockPir` (selector in the clear) and `LeakyLwe` (an LWE with zero secret and zero
error, so `qu = Delta * u_row`). A bare `e = 0` is invisible to marginal statistics, because `A s`
is uniform whatever the error; seeing it needs the public matrix and `rho > n`, which these tests
do not attempt. The probe-uniformity test has its own control (one key asked 6000 times). The
search for secrets has a planted-secret control.

`MockPir` is strict by default: it binds a state to its own query and instance, so a state handed to the wrong probe,
or states in the wrong order to `recover_sum`, give garbage (`MockPir::with_strict(false)` restores the old behaviour,
in which the plain mock read only the lane of the state; control:
`review_compose_2.rs::the_strict_mock_catches_states_handed_to_the_wrong_probe`). The keyword laws also run on real
LWE for `Sigma_gen`, `Sigma_part` and `Sigma_hom` in `crates/adapters/bff/tests/keyword_lwe.rs`.

The compose hardening test also runs `cost` and `bounds` on every accepted mutated construction `Public`
(MockPir plan arithmetic is checked, so these return `Err`, never panic).

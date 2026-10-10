# Design overview

Condensed from the design documents (`implement-design/README.md` and `03-architecture.md`
in the author's working folder). The decision log `docs/decisions.md` is binding; where
this overview and the log disagree, the log wins.

## The idea

Every keyword PIR is a triple **(construction, index PIR, adapter expression)**. The
paper's categories become **capability traits**:

- Index PIRs: `IndexPir`, `AdditivePir` (Agg/Recover with an alignment model) and
  `LinearAnswerPir` (x . DB).
- Adapters: `Adapter`, `Partite`, `Windowed`, `UnitWindowed`, `PickDecode`, `SumDecode`,
  `Mergeable`, `LinearAdapter` and `LaneStructure`.

The four constructions are generic types whose bounds are the paper's fit conditions:
`GenericReduction`, `PartiteReduction`, `HomomorphicReduction` and `LinearReduction`. An
invalid combination is a compile error that names the fix. **Compilers** (`Interleave`,
`Stack`, `OneLane`, `WholeRows`, `LanePlacement`) turn one adapter into another.

The same code runs **typed** (monomorphic, for the paper's numbers) and **erased** (for a
CLI that lists, explains, estimates, runs and traces any valid triple). Each built scheme
composes its theorem-level bounds and its analytic costs. Recipes (TOML) regenerate every
paper number with provenance.

## Workspace

A Cargo workspace, `members = ["crates/*/*"]`, resolver 3, edition 2024, Rust 1.85.0,
Apache-2.0. 19 crates; the paper-critical path needs 12 (hash, core, lwe, bff, ribbon,
scf, pla, compose, testkit, recipe, zoo, bench), the framework milestones add 7 (bins,
mphf, erased, registry, catalogue, cli, facade).

| Crate | Directory | Role |
|---|---|---|
| `keyword-pir-hash` | `crates/core/hash` | SHAKE128 XOF, open domain labels, fingerprints, seed derivation. Leaf. |
| `keyword-pir-core` | `crates/core/core` | Cells, codec, `Seed`, `BuildCtx`, `Wire`, `Error`, bounds/cost/plan types, all traits, `core::lane`. |
| `keyword-pir-testkit` | `crates/dev/testkit` | `MockPir`, toy adapters, conformance macros, statistics. Dev-dependency only. |
| `keyword-pir-compose` | `crates/compose/compose` | Compilers, the four reductions, bound and cost composition. |
| `keyword-pir-lwe` | `crates/pir/lwe` | `LwePir<Frodo or Simple>`: verbatim kernel, samplers, bounds. |
| `keyword-pir-bff`, `-ribbon`, `-scf`, `-pla` | `crates/adapters/*` | Binary fuse, Ribbon (with `RibbonLanes`), d-ary segmented cuckoo, PLA. |
| `keyword-pir-bins`, `-mphf` | `crates/adapters/*` | Hash-to-bins, MPHF (F1). |
| `keyword-pir-recipe` | `crates/tools/recipe` | Recipe TOML schema, expression parser, result schema. |
| `keyword-pir-zoo` | `crates/tools/zoo` | Typed visitor dispatcher, one monomorphic arm per zoo triple. Feature `mock`. |
| `keyword-pir-bench` | `crates/bench/bench` | Measurement contract, CSV, benches, report, expansion study, drift. Feature `mock`. |
| `keyword-pir-erased`, `-registry`, `-catalogue`, `-cli` | `crates/tools/*` | Erased layer, registry, plugin list, command line (F2). |
| `keyword-pir` | `crates/facade/keyword-pir` | Facade with prelude re-exports; feature `testkit`. |

## Dependency graph (every edge points one way)

```
hash <- core <- { lwe, adapters, compose, testkit, recipe }
zoo   <- lwe + adapters + compose + recipe
bench <- zoo
erased <- registry <- catalogue <- cli        (F2, off the paper path)
```

- `core` depends only on `hash`, `rand_core` and std.
- PIR crates and adapter crates depend on `core` (and `hash`), never on each other and
  never on `compose`.
- `compose` depends only on `core`; its compilers and reductions are generic and are tested
  against `MockPir` and toy adapters before any real plugin exists.
- The testkit depends on `core` and `hash` only, so plugins use it as a dev-dependency.
- Only `zoo`, `bench`, `catalogue` and `cli` know the concrete plugin set.

## Profiles and the measurement boundary

| Profile | Kernel | Threads on timed paths | Where reported |
|---|---|---|---|
| `reference` (default) | verbatim IKPIR `matvec_accumulate`, `#[inline(never)] block_pass` | 1 | paper tables |
| `fast` (feature `fast-kernel`) | same `block_pass`, row blocks over `std::thread::scope` | n | separate rows |

There is no explicit SIMD in v1. Only `keyword-pir-bench` mints the `ContractToken` that
the paper CSV sink requires; the CLI has no Criterion dependency.

## Discipline

- One `keyword_pir_core::Error` (non-exhaustive) plus a `Copy` `ErrorKind`; no panics on
  caller input; sizes are checked against `Limits` before allocation.
- Setup is deterministic from the seed for everything public and server-side. Client
  secrets come only from the rng argument.
- Anything that changes decoding (codec, d, beta, window, lane rule) is in `Public` and
  checked by `decode`.
- No `unsafe` anywhere in the workspace.

## Cost wording

Server work is stated as runs: "Answer runs k times, each on a database of N cells".

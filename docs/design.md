# Design overview (as built)

This page describes the framework as it stands in the repository. The binding decision log is `docs/decisions.md`;
where this overview and the log disagree, the log wins. The numbers behind the paper are in `docs/paper-numbers.md`,
the claims in `docs/math.md`, the measurement contract in `docs/bench.md` and the reproduction steps in
`REPRODUCIBILITY.md`. Parameter choices per recipe are in `docs/parameters.md`.

## The triple model

Every keyword PIR is a triple **(construction, index PIR, adapter expression)**.

- An **index PIR** serves one cell of an array by its index (paper Def. 1). Trait `IndexPir`.
- An **adapter** turns a key-value store into a relaxed database of cells and tells the client which cells to ask
  for, `locate`, and how to read the value from them, `decode` (Def. 2). Trait `Adapter`, or `LinearAdapter` when the
  client asks for a vector `x` and reads `y = x . DB` (Def. 8).
- A **construction** is one of four generic types, `GenericReduction`, `PartiteReduction`, `HomomorphicReduction`
  and `LinearReduction`, whose trait bounds are the paper's fit conditions. The type implements `KeywordPir`.

A **compiler** turns one adapter into another so that a leaf can be laid out in the shape a construction needs:
`Interleave` (windowed to d-partite) and `Stack` (an adapter to the adapter of its flattened array), `OneLane` and
`WholeRows` (probe adapter to linear adapter) and `LanePlacement` (a lane structure to a linear adapter). The adapter expression names a chain, for example
`anylane{eta=4,l0=0,rho=fit_square(0.99)}(ribbon{beta=128,f=64})`.

## Capability traits

The paper's categories are traits, so an invalid combination is a compile error that names the fix
(`#[diagnostic::on_unimplemented]`).

| Family | Traits |
|---|---|
| Index PIR | `IndexPir`; `AdditivePir` (`Agg` and `Recover*` with an alignment model); `LinearAnswerPir` (`y = x . DB` on all `omega` columns) |
| Adapter | `Adapter`; `Partite`; `Windowed`; `UnitWindowed`; `PickDecode`; `SumDecode`; `Mergeable`; the separate `LinearAdapter` and `LaneStructure`; `FixedGeometry` (public, deferred: no adapter implements it in v1) |
| Construction | `KeywordPir`, implemented by the four reductions |

Every associated type is `'static + Send` (otherwise boxing it into `dyn Any` in the erased layer fails with E0310).
All wire types implement `Wire`: `payload_len` is the paper's size with no framing, `encoded_len` adds the documented
framing, and decoding validates every count before allocating.

## The four reductions

| Construction | Type | Fit condition (bounds on the type) | Server work |
|---|---|---|---|
| `generic` (Sigma_gen) | `GenericReduction<P, A>` | any adapter | Answer runs `d` times, each on a database of `N` cells |
| `partite` (Sigma_part) | `PartiteReduction<P, A>` | `A: Partite`; a PIR that needs equal parts gets zero padding, counted in the costs | Answer runs `d` times, each on a database of `N/d` cells |
| `homomorphic` (Sigma_hom) | `HomomorphicReduction<P, A>` | `P: AdditivePir`, `A: Partite + Mergeable` and an alignment the PIR accepts | one answer after `Agg` |
| `linear` (Sigma_lane) | `LinearReduction<P, A>` | `P: LinearAnswerPir`, `A: LinearAdapter` | Answer runs once on `rho L` cells |

Each built scheme composes its theorem-level bounds (`compose_bounds`, Theorems 1 to 4) and its analytic costs
(`compose_costs`, the Table I and II columns) from component plans alone, with no allocation.

## Typed and erased paths

The same code runs on two paths.

- **Typed.** Monomorphic. The zoo (`keyword-pir-zoo`) holds one arm per paper recipe, `dispatch(recipe, visitor)`
  builds the concrete type, and the bench times the typed `K::answer`. Rows from this path are the only ones that can
  be contract rows.
- **Erased.** `keyword-pir-erased` wraps a PIR (`DynPir`), an adapter (`DynAdapter` and the checked marker newtypes)
  and a keyword PIR (`ErasedKeywordPir`) behind object-safe forms, so the registry and the CLI can assemble a triple
  known only at run time. Erased rows carry `path = dyn` and never enter a paper table. Details: `docs/erased.md`.

## Data flow of one query

1. **Setup (server and client, once).** The adapter's `encode(kv, codec, ctx)` builds the relaxed database and
   `pp_R`; the PIR's `setup(db, ctx, rng)` builds `pp`, `cpriv` and `DB~`. Everything public and server-side is a pure
   function of `(config, db, seed)`; client secrets come only from the `rng` argument.
2. **Query (client).** `locate(pp_R, key)` returns `d` probes `(part, pos)`, or for a linear adapter a vector `x`.
   The construction turns the probes into one PIR query per part (`generic`, `partite`), into one query whose
   answers add (`homomorphic`), or into one `query_vector` (`linear`).
3. **Answer (server).** The server runs `Answer` on `DB~` with the query. It does not see the key.
4. **Recover (client).** The PIR's `recover` (or `recover_sum`, or `recover_vector`) returns the cells; the adapter's
   `decode(pp_R, key, cells)` picks or sums them, checks the fingerprint, and returns the value, or `None` for the
   paper's bottom.

Anything that changes decoding (codec, `d`, `beta`, window, lane rule) is stored in `Public` and re-checked by
`decode`. The lane map and the solver seed never enter `Public`.

## Crates and the dependency graph (as built)

| Crate | Directory | Role |
|---|---|---|
| `keyword-pir-hash` | `crates/core/hash` | SHAKE128 XOF, open domain labels, fingerprints, seed derivation. Leaf. |
| `keyword-pir-core` | `crates/core/core` | Cells, codec, `Seed`, `BuildCtx`, `Wire`, `Error`, bound, cost and plan types, every trait, `core::lane` (placement and rho fitting). |
| `keyword-pir-lwe` | `crates/pir/lwe` | `LwePir<Frodo or Simple>`: verbatim kernel, samplers, bounds. |
| `keyword-pir-bff`, `-ribbon`, `-scf`, `-pla`, `-bins`, `-mphf` | `crates/adapters/*` | Binary fuse, Ribbon (with `RibbonLanes`), d-ary segmented cuckoo, PLA, hash-to-bins, MPHF. |
| `keyword-pir-compose` | `crates/compose/compose` | The five compilers, the four reductions, bound and cost composition. |
| `keyword-pir-testkit` | `crates/dev/testkit` | `MockPir`, toy adapters, conformance macros, statistics. |
| `keyword-pir-recipe` | `crates/tools/recipe` | Recipe TOML schema, expression parser, result schema. |
| `keyword-pir-zoo` | `crates/tools/zoo` | Typed visitor dispatcher, one monomorphic arm per zoo triple, the synthetic workload and the pin check shared by the bench and the CLI. Feature `mock`. |
| `keyword-pir-bench` | `crates/bench/bench` | Measurement contract, CSV, benches, report, expansion study, drift. Feature `mock`. |
| `keyword-pir-erased`, `-registry`, `-catalogue`, `-cli` | `crates/tools/*` | Erased layer, registry, plugin list (feature `mock` on the catalogue), command line (its `mock` feature forwards to the catalogue and the zoo). |
| `keyword-pir` | `crates/facade/keyword-pir` | Facade: `keyword_pir::prelude` re-exports the core types and traits, the compilers and reductions, `FrodoPir`/`SimplePir`, the six adapters and the recipe parser; feature `testkit` re-exports the testkit (an optional normal dependency). |
| `keyword-pir-template-pir`, `-template-adapter` | `crates/pir/_template`, `crates/adapters/_template` | Insecure templates to copy; registered nowhere. |

Normal dependency edges as built (every edge points one way):

```
hash <- core <- { lwe, bff, ribbon, scf, pla, bins, mphf, compose, testkit, recipe, erased }
lwe, adapters, compose, testkit -> core, hash   (recipe and erased take core only)
compose  -> core, hash
registry -> core, erased                 (compose and testkit are dev-dependencies)
catalogue -> registry, erased, compose, recipe, core, lwe, every adapter; testkit only under feature `mock`
cli      -> catalogue, registry, erased, recipe, zoo, core
zoo      -> core, hash, compose, recipe, lwe, every adapter; testkit only under feature `mock`
bench    -> zoo, and (listed directly) the crates the zoo uses; testkit only under feature `mock`
keyword-pir (facade) -> core, hash, compose, recipe, lwe, every adapter; testkit only under feature `testkit`
```

Dev-dependencies add the testkit everywhere, `compose` to the adapters and `registry`, `keyword-pir-lwe` to `bff`
and `ribbon` (their claim tests run on real LWE), `erased` to `lwe` and `zoo` to `catalogue`.

- `core` depends only on `hash`, `rand_core` and std.
- PIR and adapter crates depend on `core` and `hash`, never on each other as normal dependencies and never on
  `compose` (they take `compose`, `testkit` and, for `bff` and `ribbon`, `lwe` as dev-dependencies for their claim
  tests, D86).
- `compose` depends on `core` and `hash` only; its compilers and reductions are generic and are tested against
  `MockPir` and toy adapters.
- `registry` knows no concrete plugin. Only `zoo`, `bench` and `catalogue` (and so `cli`) know the concrete plugin
  set, and the facade re-exports it; the registry holds the macros and the compatibility logic, the catalogue holds
  the declarations.
- The templates depend on `core` (and `hash`) and the testkit as a dev-dependency, like any plugin.

The facade is the single dependency for users: `use keyword_pir::prelude::*;` (its doc test builds a tiny scheme end to end). Its only extra dependency is `rand_chacha`, as a dev-dependency of that doc test.

## Profiles and the measurement boundary

| Profile | Kernel | Threads on timed paths | Where reported |
|---|---|---|---|
| `reference` (default) | verbatim IKPIR `matvec_accumulate`, `#[inline(never)] block_pass` | 1 | paper tables |
| `fast` (feature `fast-kernel`) | same `block_pass`, row blocks over `std::thread::scope` | n | separate rows; a recipe with `profile.name = "fast"` is refused (D123) until a `fast-kernel` path exists in the zoo and the bench |

There is no explicit SIMD in v1. Only `keyword_pir_bench::measure::criterion_contract` mints the `ContractToken` that
the paper CSV sink requires; the CLI has no Criterion dependency and stamps its timings `contract=false`. Rows from
the CLI, `--dev`, a debug build, the `fast` profile, `MockPir`, or any override are not contract rows.

## Discipline

- One `keyword_pir_core::Error` (non-exhaustive) plus a `Copy` `ErrorKind`; no panics on caller input; sizes are
  checked against `Limits` before allocation.
- Setup is deterministic from the seed for everything public and server-side (S1). Client secrets come only from the
  rng argument (S2). The one exception is a client-keyed PIR (`Caps::CLIENT_KEYS`, D144): its client key comes from the
  setup rng and its evaluation key, uploaded once (`Sizes::upload`, in `run.json` and the CLI, not in the CSV), lives in
  `DB~`. `Public` stays a pure function of `(config, db, seed)`, and S1 and S2 have keyed variants: answers are compared
  across two setups with the same client rng, and two setups from one rng give one query while another rng gives another.
- Derived seeds go through `<crate>/<role>` labels (D12, D77) and the open domain registry of `keyword-pir-hash`;
  the labels in `keyword_pir_hash::RESERVED_DOMAINS` belong to the hash crate (D126).
- Secret hygiene (`keyword-pir-lwe`): the client's secret, the negated secret, `s^T H` and the recovered vectors are
  wiped on drop and no `Debug` prints them or the queried lane; the policy text is in the `lwe/mod.rs` module docs and the
  crate README. The compose reductions' client states wipe their keyword copy and key-derived position the same way
  (`Zeroizing`), and their `Debug` is redacted; `SECURITY.md` lists what the caller owns and is not wiped.
- `unsafe_code = forbid` in the whole workspace.
- Server work is stated as runs: "Answer runs k times, each on a database of N cells".

## Where each paper object lives in code

| Paper | Code |
|---|---|
| Def. 1, index PIR | `keyword_pir_core::IndexPir` (`crates/core/core/src/pir.rs`) |
| Def. 2, adapter; cell space and pick/sum | `core::{Adapter, PayloadCodec, PickDecode, SumDecode}` (`adapter.rs`, `codec.rs`) |
| Def. 3 / 4, partite / windowed | `core::{Partite, Windowed, UnitWindowed}` |
| Fig. 2 / Thm 1, Sigma_gen | `compose::GenericReduction` (`crates/compose/compose/src/reduction/generic.rs`), `compose::compose_bounds` (`bounds.rs`) |
| Fig. 3 / Thm 2, Sigma_part | `compose::PartiteReduction` (`reduction/partite.rs`) |
| Prop. 1, Interleave (Fig. 9, Appendix D) | `compose::Interleave` (`interleave.rs`) |
| Def. 5 / 6, mergeable, homomorphic fit | `core::{Mergeable, AdditivePir}` |
| Thm 3, Prop. 2 (Frodo fit), Sigma_hom | `compose::HomomorphicReduction` (`reduction/hom.rs`), `lwe::LwePir` as `AdditivePir` (`crates/pir/lwe/src/lwe/`) |
| Def. 7 / Prop. 3, linear-answer PIR | `core::LinearAnswerPir`, `lwe::LwePir` as `LinearAnswerPir` |
| Prop. 4, one query reads a rectangle | no code: it is a statement about every `DB`; checked by brute force on tiny shapes in `crates/core/core/tests/prop_rect.rs` (`docs/math/prop-rect.md`) |
| Def. 8, linear adapter | `core::LinearAdapter` |
| Fig. 6, Lemma 1 (lift), Prop. 5, any-lane Ribbon | `ribbon::RibbonLanes` (`crates/adapters/ribbon/src/lanes.rs`), `core::lane` (`crates/core/core/src/lane/`), `compose::LanePlacement` (`laneplace.rs`) |
| Fig. 5 / Thm 4 / Cor. 2, Sigma_lane, LanePIR | `compose::LinearReduction` (`reduction/linear.rs`), recipes `lanepir-s` and `lanepir-f` |
| App. B, three layouts | `compose::{OneLane, WholeRows, LanePlacement}` (`onelane.rs`, `wholerows.rs`, `laneplace.rs`) |
| Tables I to V, Fig. 7 (expansion), setup times | `recipes/*.toml` and the report of `keyword-pir-bench` (`crates/bench/bench/src/report/`) |

Each claim also has a page `docs/math/<label-slug>.md` and claim-named tests (`docs/math.md`, `docs/testing.md`).

## References to the design phase

The design was written in a separate working folder before this repository existed, and a few comments and pages still
use its vocabulary: decision ids (`D12`), the paper-note ids `N1` to `N12`, law ids such as `N4`, `A1` to `A9` and `KW1`
to `KW8` (each is defined where the testkit states its laws, `crates/dev/testkit/README.md`), and the prototype labels
"pitfall P3" and `S1`/`S2`. Those documents are not part of this repository: the decision log (`docs/decisions.md`)
and this document bind, and where a comment names a paper note it also says what the note is about (for example the
sub-Gaussian form that the paper does not prove, `docs/parameters.md`).

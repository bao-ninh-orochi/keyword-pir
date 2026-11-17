<!-- Living log. D1 to D76 originate in implement-design/12-decisions.md of the CSF2027 working folder (design date 2026-10-10); D77 onwards were written in this repository. Text of an existing decision is not rewritten: a decision that no longer holds gets a dated note that names what supersedes it, and new decisions are appended at the end. References such as `implement-design/`, `discussion/`, `14-future-extensions.md`, paper notes N1 to N12 and design sections written as `NN §` point to design-phase documents that are not part of this repository; the decision text is what binds. -->

# 12 — Decision log

This log binds the implementation. Each entry gives the decision, the reason, the
alternatives rejected, and who raised it: `U` = the author (2026-10-10 Q&A), `L` = the
lead, `A/B/C/D/P` = design agents A–D and the prototype agent (their full arguments are
in `discussion/`). Where this log and an agent's design disagree, the log wins.

Status words: **binding** (implement as written), **default** (implement, may be revisited
with a recorded reason), **deferred** (designed for, built after v1).

---

## Part 1 — The author's decisions (binding)

| # | Decision |
|---|---|
| U1 | The framework **replaces the CSF 2027 artifact**: Tables II/III, the expansion figure and the setup times come from it, before the 2026-10-15 deadline. |
| U2 | v1 index PIRs: **FrodoPIR + SimplePIR** (port of the LanePIR LWE kernel). Spiral, Respire and others are designed for, not built. |
| U3 | v1 adapters: **BFF + the Ribbon family** (plain Ribbon, any-lane, hashed-lane), **d-ary SCF**, **PLA**, **hash-to-bins**, **MPHF**. |
| U4 | Performance contract: a **reference** profile (verbatim IKPIR kernel, Rust 1.85.0, single-threaded timed paths, no explicit SIMD) plus opt-in **fast** backends that are always reported separately. |
| U5 | Table III uses **native framework rows** on one kernel (RisePIR = Σ_part(Π, SCF), KPIR-index = Σ_lane(SimplePIR, WholeRows(PLA)), ChalametPIR = Σ_lane(Frodo, OneLane(BFF))). The authors' code runs as an **external cross-check**. |
| U6 | **Fresh numbers and fresh pins.** No bit-for-bit compatibility with LanePIR or interleaved-bff-pir. |
| U7 | Repo name **`keyword-pir`** (owner `bao-ninh-orochi`, PGR workflow). |

## Part 2 — Architecture (binding unless marked)

### The central model

- **D1 (L)** — Every keyword PIR is a triple **(construction, index PIR, adapter
  expression)**. The paper's categories are **capability traits**. A construction
  compiles only when its capability bounds hold. *Rejected:* an enum-based "mode"
  dispatcher (both old repos did this, and it forced hand-wiring and `unreachable!()`
  arms).
- **D2 (L, P)** — There is **one wrapper type per construction**:
  `GenericReduction<P, A>`, `PartiteReduction<P, A>`, `HomomorphicReduction<P, A>`,
  `LinearReduction<P, A>`. All of them implement `KeywordPir`. *Rejected:* blanket
  `impl KeywordPir for (P, A)`, which gives overlapping impls (E0119) without
  specialization.
- **D3 (L, B)** — **Compilers** are adapter→adapter wrappers in the tower-`Layer` style:
  `Interleave`, `Stack`, `OneLane`, `WholeRows`, `LanePlacement`. Capabilities pass through
  by conditional impls (table in `05-adapters-and-compilers.md` §2.6).
- **D4 (L)** — Plugins are **configured values**, and trait methods take `&self`.
  Per-build data lives in associated types. *Rejected:* ibff's zero-sized markers with
  `params` arguments, because runtime configuration and the erased layer need values.

### Core types

- **D5 (L, A)** — Cells are **Z_{2^κ}^w, κ ∈ [1, 16], stored as `u16`**. The types are
  `PlainSpace`, `CellArray`, `CellMatrix` (ρ × L·w, with strided lane views),
  `RelaxedDb { parts }` and `Probe { part, pos }`. The LWE PIR lifts to `u32` once, in a
  fused pass inside its own setup. Prime moduli are deferred (the `PlainSpace` field is
  private so they can be added later).
- **D6 (L, A)** — One shared **`PayloadCodec`** (the LanePIR `RecordCodec` rules,
  verbatim): fp‖v as an LSB-first bit stream, w = ⌈(f + 8ℓ)/κ⌉. The adapter declares f, the
  PIR declares κ, and the construction builds the codec. Bucket adapters put b payloads in
  one cell (width b·w). Every adapter `Public` **embeds the codec parameters** (16 B),
  because `decode` takes no codec argument (B).
- **D7 (A)** — **`KvSource: Sync`** with **fallible** `key_into` / `value_into`. This is
  the union of the two old traits: `Sync` for the lane-parallel solve, `Result` for
  file-backed stores. `VecKv` lives in core. `SyntheticKv` lives in the testkit and the
  workload module, because it needs `rand_chacha`.
- **D8 (A, C, P)** — **Single `Wire` trait**, cursor style (P): `encoded_len`,
  `encode_into(&mut Vec<u8>)`, `decode(&mut &[u8])`, plus provided `to_bytes` and
  `from_bytes` (which rejects trailing bytes). Cursor decoding lets tuples, `Vec<T>` and named
  structs compose without hand-written framing. *(Framing and the size identity are refined by D51: `payload_len` is the measured size, and `encoded_len` includes framing.)*
  The erased layer uses `Msg::{Typed, Raw}` and validates and caches a decoded `Public` once
  at the boundary, so no large object is re-parsed per call (P4). C's proposal to split it
  into `Encode`/`Decode` is rejected, because agents A and P compiled the single-trait
  erased layer and it costs plugin authors less. The measured sizes are the paper's 4ρ and 4ω bytes (payload, D51).
- **D9 (A)** — **One `Error`** (non_exhaustive) for all trait methods, with an `ErrorKind`
  copy enum for matching and a boxed plugin source. It is hand-rolled, with no thiserror.
  Plugins keep private error enums and implement `From` for the common kinds.
- **D10 (A, L)** — **Seeds and randomness.** `Seed([u8;32])` with labelled `derive` /
  `derive_indexed` (SHAKE128, tag `keyword-pir/v1`). Setup is a pure function of
  (config, db, seed) for everything public and server-side (rule S1). **Client secrets
  come only from an `rng` argument (S2).** Therefore `IndexPir::setup` takes both a seed
  (in the context) and an rng, because Spiral keys and Piano hints must not come from a
  reproducibility seed. Instance j gets `seed.derive_indexed("part", j)`.
- **D11 (A; overrides the brief)** — **`rand_core` / `rand` / `rand_chacha` 0.10.x.**
  They have MSRV 1.85, and ChaCha20 gives the identical stream (checked). The sampler port
  is one line. `CryptoRng` appears in every plugin signature, so moving later would break
  everyone. A `RngRef` shim in core handles the `?Sized` → `dyn` coercion. Dev-only
  crates may pull another rand major; no public signature mentions it.
- **D12 (L, A)** — The hash crate `keyword-pir-hash` is a **leaf**, and core depends on it
  (for `Seed::derive`). Domains are an **open registry of string labels**, so a new
  adapter never edits the hash crate.
- **D13 (A, B, D)** — **Build context.** Adapter `encode` and PIR `setup` take
  `&mut BuildCtx` = { seed, limits, threads, phase log }. Phases (`fit`, `place`, `solve`,
  `peel`, `hint`, …) are recorded through `ctx.phase(name, || …)`, which gives setup-phase
  timing with no global state. `threads` defaults to 1. It may be > 1 only in untimed
  preambles, and output must be bit-identical for any value.

### Index PIR family

- **D14 (A)** — `IndexPir` has these associated types (all with `Send`/`Sync` bounds):
  `Public: Wire` (self-describing), `ClientPriv` (`&mut` in query and recover),
  `ServerDb`, `Query: Wire`, `QueryState` (moved into recover), `Answer: Wire`. Methods:
  `info`, `plain_space`, `plan(&DbShape)` / `plan_for(&pp)` (analytic, the source of
  `sizes` and `log2_correctness`), `setup(db, ctx, rng) → PirSetup` (a named struct),
  `client_init(pp)` (provided, `Unsupported` by default), `query(pp, cpriv, index: u64,
  rng)`, `answer(pp, db, q)` (pp is the paper's implicit input; C's pp-free form is
  rejected), and `recover → Vec<u16>`. Metadata accessors return `Result`, so erased
  objects never panic. **Every associated type is `'static + Send` (`+ Sync` where
  shared)**. Without `'static`, boxing into `dyn Any` fails with E0310 (P), so the bound
  goes on the trait, not on every wrapper. `AdditivePir` and `LinearAnswerPir` each have a
  provided capability check (default `Ok`), named `additive_available()` / `linear_available()` by D58, which the constructions call in
  `new()`/`setup()`. That is how an erased PIR reports a missing capability (P).
- **D15 (A, C)** — `AdditivePir: IndexPir` adds `type Partial`, `answer_partial`,
  `finalize`, `aggregate(&[&Public], Vec<Partial>) → Answer`, `recover_sum(&[&Public],
  &mut [&mut ClientPriv], Vec<QueryState>, &Answer, slot)`, `alignment(pp) → Any |
  SameSlot`, `merge_slot(pp, i)` and `log2_correctness_sum(&[&Public])` (δ_hom). Agg sums
  `Partial`s and finalizes once. Rust types enforce ibff's sum-before-switch rule.
  Group-key hooks for RLWE (`setup_group`) are **deferred** as provided methods (C's R-P6),
  which is non-breaking.
- **D16 (A)** — **No `Merge` type parameter on `AdditivePir`.** A later `HomFit<M>` with a
  blanket impl for `SumMerge` is non-breaking. The adapter side carries `Mergeable::merge`
  (B).
- **D17 (A)** — The **shared-secret Σ_hom variant** is a separate capability
  `SharedSecretPir: AdditivePir` with its own construction `SharedHom<P, A>`. It is
  **deferred**, because no paper row needs it: the Chalamet layout covers the one-hint
  case.
- **D18 (A, C)** — `LinearAnswerPir: IndexPir` adds `plan_matrix`, `setup_matrix(CellMatrix,
  ctx, rng)` (adapter-given shape, DB~ = DB), `query_vector(&QueryVector)`,
  `recover_vector → Vec<u16>` (all ω columns), `matrix_shape(pp)` and
  `log2_correctness_vector` (δ_lin). Law: `setup(db)` equals
  `setup_matrix(policy.arrange(db))`.
- **D19 (L; overrides A)** — `QueryVector` is **owned**: `Unit(u32)`,
  `Sparse(Vec<(u32, u16)>)` (sorted, unique, nonzero), `Dense(Vec<u16>)`, non_exhaustive.
  One allocation per query is negligible next to a millisecond-scale Answer.
- **D20 (A)** — `LwePir<S: LweScheme>` is one engine. The flavor marker carries
  samplers, n and centering. Everything else is runtime configuration:
  `ShapePolicy::{OnePerRow, Square, Lanes(L), Fixed}`, κ, n, centering, kernel profile,
  and A-expansion (`Resident` default, `Stream` deferred). The kernel module is verbatim.
  `FrodoPir = LwePir<Frodo>` defaults to OnePerRow, and `SimplePir = LwePir<Simple>`
  defaults to Square.
- **D21 (A; paper note N2)** — The LWE bounds report **LanePIR's `bounds.rs` form**
  (Hoeffding for ternary, Gaussian for SimplePIR; see D69, not the paper's App. C) and, next to it, the **sub-Gaussian
  form**, each labelled. At κ = 9, Σ_hom on Frodo with ρ = N gets −32.0 under Hoeffding and
  −53.4 sub-Gaussian. The recipe chooses κ through `LwePir::max_kappa`. The author decides
  which bound the paper cites. (D117 retires the Hoeffding paper form for the ternary error: the paper form is now
  the Bernstein tail, label `bernstein`.)
  *Note 2026-11-12: the κ = 9 values above are canonical-cell values. Centering (D116), the Bernstein tail (D117) and the per-variant κ of D118 supersede them; `max_kappa` is not the gate (see the note on D50).*

### Adapter family

- **D22 (B)** — `Adapter` has associated `Public: Wire + Clone` and `Private` (server
  only). Methods: `name`, `probes`, `fingerprint_bits`, `cell_width(&codec)`,
  `encode(&dyn KvSource, &codec, &mut BuildCtx) → Encoded { db, public, private, report }`,
  `geometry(pp)` / `part_len`, `locate(pp, key, &mut Vec<Probe>)`,
  `decode(pp, key, &[&[u16]])`, `codec(pp) → PayloadCodec` (read from the embedded
  parameters; it replaces the prototype's `SumDecode::kappa`), `bounds(pp) → AdapterBounds`
  (δ_R, ξ_R as log2, with a `Basis`), and `plan(StoreShape, &codec) → AdapterPlan`
  (analytic). A subtrait cannot default a supertrait method (E0210 for a blanket impl, P),
  so every `SumDecode` adapter's `decode` calls the free helper
  `sum_decode(a, pp, key, cells)`. **Anything that changes decoding (lane rule, d, β,
  window, codec) is in `Public` and checked in `decode`**: client configuration must never
  silently mismatch the server (P8). Construction and compiler `Public` types are **named
  structs**, not nested tuples (P9). Locate is **total**:
  it lists the whole window (Ribbon returns all β cells, and Decode ignores the θ = 0
  ones), so **no dummy probes** are needed.
- **D23 (B)** — Capabilities: `Partite` (marker), `Windowed` (`window(pp) → {S, τ, d}`),
  `UnitWindowed` (marker, τ = 1; makes `WholeRows<Bff>` a compile error), `PickDecode`,
  `SumDecode` (`coefficients`, `check`), `Mergeable: SumDecode` (all coefficients 1,
  provided `merge`). Every capability trait carries `#[diagnostic::on_unimplemented]` text
  that names the fix (stable since Rust 1.78).
- **D24 (B)** — `LinearAdapter` is a **separate trait**, not a subtrait. Methods:
  `encode → LinearEncoded { db: CellMatrix, … }`, `geometry(pp) → {rows, lanes,
  cell_width}`, `locate(pp, key) → QueryVector`, `decode(pp, key, y)`, `bounds`, `plan`.
  The shape policy (ρ policy, L0, target lanes) is **adapter configuration**, set
  explicitly in recipes. C's `ShapeRequest` from the PIR is rejected. The recipe resolver
  may offer `auto` defaults per PIR flavor.
- **D25 (B)** — `LaneStructure` (an incremental linear structure for one lane) has the
  associated `Item` (what placement may see: a band, never a fingerprint) and `Lane`.
  `try_insert` leaves the lane unchanged on rejection, and `solve` replays the accepted
  items. It also carries `type Public: Wire + Clone` (the seeds and β shared by all lanes). Ribbon
  implements it as `RibbonLanes<W>`. The trait lives in core (D61). BFF cannot implement it (its peeling is
  all-at-once).
- **D26 (B, L)** — **Ribbon is `SumDecode`, not `Mergeable`.** Def. 5 needs a key-free
  Merge, and the Ribbon's θ(k) is key-dependent. All four agents confirmed this. Two
  repairs are designed and both are deferred: `Ribbon<W, ZeroCell>` (redirect θ = 0
  probes to a zero cell, which makes it `Mergeable`), and weighted queries on a PIR that
  is both `AdditivePir` and `LinearAnswerPir`. Paper note N1.
- **D27 (B)** — `Stack` is kept as a thin type for the catalogue and tests. Constructions
  flatten through `Geometry::flat_index` directly.
- **D28 (B, C)** — Unequal partitions (d ∤ S) are allowed. Zero-row padding for
  equal-size PIRs happens **in the construction** (when `requires_equal_parts`), and the
  padding is counted in costs.

### Constructions, bounds, costs

- **D29 (C)** — The four reductions follow the paper's figures line by line, with step tags
  `[F2.S1]` and so on in comments. `GenericReduction` flattens a multi-part `RelaxedDb`
  implicitly. `HomomorphicReduction` checks alignment **in `new()` and again in
  `setup()`**, and checks the per-key slot at query time (`Error::Misaligned`). If the PIR
  reports `SameSlot` with more than one slot and the adapter is not slot-aligned (no v1
  adapter is), the error explains the fix: use FrodoPIR, or `HashedSlots` (deferred).
- **D30 (C)** — `Bounds` and `CostReport` are plain data in core. **One `compose_costs` and
  one `compose_bounds`**, each matching on `ConstructionKind`, are fed either by plans (before
  setup) or by built components.
  Byte columns must agree exactly (a hard failure). Only expansion and shape can drift (this
  is reported). Basis labels: `Proven(ref)` / `Derived` / `Empirical`. Only Prop. 4 is
  proven in the paper. The other adapter error terms are `Derived` until claim pages exist.
- **D31 (C)** — The paper wording rule is enforced in code and docs: costs say "Answer
  runs k times, each on a database of N cells" (never "scan").

### Catalogue, erased layer, recipes, CLI

- **D32 (C, D)** — The registry is an **explicit aggregator**: `register(&mut Registry)`
  functions are generated by `declare_*!` macros (for v1 plugins inside `keyword-pir-catalogue`,
  D64), and `keyword-pir-catalogue` lists the plugins. *Rejected:* `inventory`/`linkme` (the linker
  drops unreferenced crates, iteration order is unspecified, WASM is weak) and build.rs
  over TOML (a second source of truth). External researchers register their own plugin in
  a 3-line `main`.
- **D33 (C)** — **Flags cannot lie**, through four layers:
  1. `declare_*!` macros emit compile-time bound checks (no over-claim).
  2. An autoref probe test catches under-claims. It needs a 30-minute spike on 1.85; if the
     trick fails there, fall back to an explicit list plus a review rule.
  3. The macros instantiate the conformance suite of each declared capability.
  4. A `matrix_agrees_with_erased_build` test.
- **D33a (P)** — **Erased adapters implement only `Adapter`.** Marker capabilities
  (`Partite`, `Windowed`, `SumDecode`, `Mergeable`) come as **checked newtypes**
  (`DynPartite::try_new`, `DynMergeable::try_new`, …). An erased object that implemented
  every marker would have to panic, or claim a property it cannot check. The newtypes are
  generated by a macro, and only for the capability combinations that recipes use. The
  runtime `assemble(construction, DynPir, DynAdapter)` lives in `keyword-pir-catalogue`,
  because it needs both the compilers and the constructions. Downcasts reborrow with
  `&mut **b`: `&mut Box<dyn Any>` silently fails to downcast otherwise (P2), so one helper
  funnels all downcasts.
  *Note 2026-11-12: layer 2 and the spike mentioned in it were resolved by D93 (6) (both spikes passed on 1.85.0), and the testkit gap named for layer 3 by D98 (1) was closed in the testkit (the `sum_decode` and `mergeable` suites use `geometry(pp).cell_width`).*
- **D34 (A, C)** — **Typed core, erased edge.** Paper benches and the CLI's zoo recipes go
  through a **typed visitor dispatcher** (`keyword-pir-zoo`), so the CLI checks and the
  bench times the same machine code. Free combinations go through dyn newtypes (`DynPir`,
  `DynAdapter`, …) that implement the typed traits with runtime capability checks. Rows
  with `path = dyn` never enter paper tables.
- **D35 (C)** — The adapter-expression grammar is `ident{params}(inner)`. Policy
  parameters belong to the compiler (`anylane{eta=4,l0=0}(ribbon{beta=128})`), not to the
  structure.
- **D36 (C, D)** — **Recipes are TOML** in `recipes/` and are the single source of truth
  for experiments (`scripts/lib.sh` asks the bench binary instead of mirroring the
  registry). Results are CSV plus a JSON sidecar, with a schema version, provenance,
  `path`, `profile`, `contract` and `insecure`. The report generator accepts only
  `contract = true, path = typed, insecure = false` rows.
- **D37 (C)** — The CLI never produces contract numbers. It has no Criterion dependency,
  and a `ContractToken` that only the bench crate can mint gates the paper CSV sink.

### Quality, measurement, process

- **D38 (D)** — The testkit is a **separate dev-dependency crate** (façade feature
  `testkit` for external authors), not a `dev` feature on core. Checks are generic
  functions, and the macros are one-line wrappers. Every macro is validated against
  deliberately broken toy plugins (negative controls).
- **D39 (D)** — Statistics use a hand-rolled Clopper–Pearson at α = 1e-6, fixed seeds,
  and a census capping the workspace at 1000 assertions (flake budget 1e-3 per seed
  change). `statrs` is rejected (MSRV 1.89). Tests are named by **paper label slug**
  (`thm_generic`, `prop_anylane`), not by number.
- **D40 (D)** — The measurement contract is unchanged from LanePIR: Criterion `=0.5.1`,
  `iter_custom`, 100 samples, 3 s / 5 s, a pool of 64, and a self-check of 16 present and
  16 absent keys before timing. Two print rules change (D, O7): times always have one
  decimal, and the map is an integer.
- **D41 (D)** — `trybuild =1.0.119`, because later versions need Rust 1.88. Its `.stderr`
  snapshots are tied to 1.85.0.
- **D42 (D)** — The build order puts the **constructions in P0** (testable on MockPir and
  toy adapters before any LWE code) and the **bench core right after P0**. Traits freeze
  when PR-07 merges, and later changes need the lead's sign-off.
- **D43 (A)** — `unsafe_code = forbid` holds workspace-wide. Consequence: no `std::arch`
  SIMD inside the workspace lint set, and no safe-SIMD crate meets MSRV 1.85 today. The
  v1 `fast` profile is therefore **threads only** (`std::thread::scope` over the same
  `block_pass`).
- **D43a (P)** — **Edition-2024 and testing traps from the prototype:**
  - `gen` is a reserved word, so Σ_gen is `generic` in identifiers.
  - Every `compile_fail` test is paired with a passing control, and its error is checked by
    hand once (a compile-fail test passes for any reason).
  - The testkit permanently carries a **non-uniform-coefficient** adapter (the toy Ribbon),
    because an all-ones adapter hides a missing coefficient permutation in `Interleave` (P3).
- **D44 (L; parallelism amended by the author's PGR-008, 2026-10-10)** — The repo follows the author's PGR rules: branch, draft PR, CI green,
  squash self-merge, SSH-signed commits, one implementer at a time in one checkout, the
  lead verifies diffs and pushes. **No AI attribution anywhere on GitHub**: the author's
  global rule overrides the harness default. The paper's AI-use acknowledgment is a
  separate, required disclosure.

### Plugin-specific rulings

- **D45 (B)** — **SCF** for the RisePIR row: arity 4, bucket 1, with explicit sizing
  `Pow2AtMostLoad(0.96)` (4 × 2^18 slots at m = 10^6, e = 1.0486) and reseeding.
  RisePIR's `from_num_items` would give e = 2.10. The hash moves from xxh3 to seeded
  SHAKE128. The updatable paths are not ported (deferred).
  *Note 2026-11-12: superseded for the paper run by D110, which uses (arity, bucket) = (2, 4); the (4, 1) sizing rule of this entry stays the rule for any recipe that asks for it.*
- **D46 (B)** — **PLA / KPIR-index parity:** `WholeRows{shape: Kpir, slack: 1}` reproduces
  the baseline's 2ε+3 repeated cells per row (paper note N3), and the window is
  d = 2ε+3 = 11 at ε = 4. κ = 8 at 1024 B (superseded by D111: κ = 9 at both sizes).
- **D47 (B)** — **MPHF crate: `ph` 0.11.0**, default features off, `phast::Function`
  (2.12 bits/key measured), with `fmph::GOFunction` as the alternative and `boomphf` 0.6.0 as
  the fallback. `ptr_hash` is rejected (its mandatory dependency is MPL-2.0). No RecSplit
  crate exists. The paper keeps citing Liang et al.'s RecSplit figures as literature (paper
  note N5).
- **D48 (C, D)** — There are **two Chalamet recipes**: `chalamet-layout-f` (f = 64,
  Table II) and `chalamet-f` (f = 32, Table III native row).
- **D49 (B)** — `HashBins{mean_load}` is a parameter. Calibrating it to Hao's
  1.142–1.873 needs the author's table (open; not paper-critical). Resolved by D112.
- **D50 (C, D)** — κ is **explicit** in recipes for v1 (no `kappa = auto`). `max_kappa`
  is a check that warns or fails if the chosen κ misses the δ target.
  *Note 2026-11-12: the second sentence is superseded by D118 and D119. `LwePir::max_kappa` is an analytic helper over `delta_lin` only and no recipe path calls it; the δ gate is `check_delta_target` in the bench on the composed bounds, and D118's κ per variant is checked by the recipe tests.*

## Part 3 — Deferred items (designed for, not in v1)

Spiral / Respire (via `setup_group`, `HashedSlots`, a per-preset `respire-shapes` crate
behind cargo features), the shared-secret Σ_hom, `HashedLanes<A>`, `HashedSlots<A>`,
`Ribbon<ZeroCell>`, weighted queries, `RowMajor` diagnostic compiler (F3), multi-server
PIR (`MultiServerPir`, a separate trait), updatable keyword PIR (`UpdatableAdapter` +
`UpdatablePir`), batch queries, `Persist` for `ServerDb`, Python/WASM bindings, prime
moduli, `AExpansion::Stream`. See `14-future-extensions.md`.

## Part 4 — Review-round rulings (2026-10-10, binding)

Two independent reviews (`discussion/review-1-code-consistency.md`,
`discussion/review-2-plan-paper-consistency.md`) found cross-document drift. These rulings
settle it. **`04-core-and-index-pir.md` is the single source for every core type**. Other
documents reference it and do not redefine core types.

### Core types and traits

- **D51 — Wire framing.** `Wire` has two lengths:
  - `payload_len()` is the measured size. It equals the paper's formula (4ρ for an LWE
    query, 4ω for an answer, 4nω for a hint plus header), with no framing.
  - `encoded_len()` is the actual bytes, which add documented framing: a u32 element count
    on each leaf vector, and a u64 count on a `Vec<T>` of messages.

  Composite messages report `payload_len = Σ payload_len`. `Sizes`, `CostReport`, the CSV
  columns and the paper tables use **payload** bytes. The testkit asserts both identities:
  `encoded_len == bytes.len()`, and `payload_len == plan` size. Decoding stays
  context-free. `Msg::Raw` carries its own framing.
- **D52 — Canonical names.** These are the canonical core names:
  - `Plan` and `Sizes` (04's fields), `Log2Prob`.
  - `PirSetup { public, client, server }`, `KeywordSetup { public, client, server, report }`.
  - `Alignment::{Any, SameSlot}` (unit variants). The slot count is
    `plan_for(pp)?.arrangement.lanes`, and Σ_hom rejects only `SameSlot` with lanes > 1.
  - `Caps`, `StoreShape` (`Clone, Copy`, defined once), `Basis` (defined once).
  - `Geometry { part_lens: Vec<u64>, cell_width: u32 }` with
    `flat_index(&Probe) -> Option<u64>`.
  - `Probe` derives `Default`.
  - The 06 enum previously called `BoundForm` is `BoundLabel`.

  Numeric types:
  - `cell_width`, rows, lanes and κ are `u32`.
  - Positions and cell counts are `u64`.
  - `QueryVector::Sparse` holds `(u32, u16)`.
  - Probabilities are always `Log2Prob`, never bare `f64`.
- **D53 — `KeywordPir`** is 04's trait plus `fn kind(&self) -> ConstructionKind`
  (`Generic | Partite | Homomorphic | Linear`). The cost method is named **`cost`**
  (singular). Associated types are `'static + Send`, and `Public`, `ServerDb`, `Query` and
  `Answer` are also `Sync`.
- **D54 — `Error` variants.** Add `Invariant { what }` and `Build { what, attempts }`.
  There is no `EncodeFailed` (use `Build`), no `Config` (use `InvalidParams`) and no
  `MissingCapability` (use `Unsupported { capability }`). `Plugin { plugin, source }`
  keeps its 04 shape. `Error::unsupported(cap)` always names the capability.
- **D55 — `BuildCtx` API.**
  - `phase(name, FnOnce() -> T)` takes a closure that does not need the context.
    `phase_with(name, FnOnce(&mut BuildCtx) -> T)` is for nested phases.
  - Derive seeds *before* the closure to avoid E0502.
  - `child(label)` and `child_indexed(label, j)` return a child with a derived seed and an
    empty log. The construction calls `ctx.absorb(child, Some(j))` after each instance.
  - `SetupReport` merges the absorbed phase records with the adapter's `EncodeReport`
    counters (attempts, metrics).
- **D56 — `PayloadCodec::new(f: u32, value_bytes: u32, space: PlainSpace)`.** The accessor
  is `space()`. Constructions call it as
  `PayloadCodec::new(a.fingerprint_bits(), u32::try_from(kv.value_len())?, pir.plain_space())`.
- **D57 — Hooks that were used but not defined.** Each gets a default:
  - `IndexPir::requires_equal_parts(&self) -> bool { false }`.
  - `AdditivePir::alignment_hint(&self) -> AlignmentHint { OneRecordPerAnswer | MayPack }`:
    pp-free, used in `HomomorphicReduction::new`. `alignment(pp)` is used in `setup`.
  - `AdditivePir::plan_sum(&[DbShape]) -> Result<Log2Prob>`: δ_hom before setup.
  - `Mergeable::slot_aligned(&self) -> bool { false }`: always false in v1, true for
    `HashedSlots` later.
- **D58 — Capability-check names.** `available()` becomes `additive_available()` and
  `linear_available()`. A concrete type that implements both traits would otherwise hit
  E0034 under method-call syntax.
- **D59 — Adapter plans.** `AdapterPlan` and `LinearPlan` carry `d`, `parts: Vec<u64>` (or
  rows/lanes), `cell_width`, `expansion`, `bounds: AdapterBounds`, `seed_bytes`,
  `map_bytes`, `aux_bytes` and `basis: PlanBasis` (`Model | Fitted`; distinct from the bound-term `Basis` of D30). Pre-setup bounds and costs
  therefore come from plans alone (D30).
- **D60 — Remove from v1.** `LinearAnswerPir::query_weighted` (deferred with weighted
  queries), `Windowed::dummy_position`, and `Mergeable::MERGE` / `MergeKind`.
  `LaneStructure::solve` takes `seed: &Seed` and derives its own free-row stream; there is
  no `&mut dyn RngCore`, which is deprecated in rand_core 0.10. Erased RNGs are
  `&mut dyn CryptoRng` through `RngRef`.
- **D61 — Lane placement lives in core.** The generic placer and the ρ-fit utilities
  (`Placer<S: LaneStructure>`, `PlacementPolicy`, `RhoPolicy`, `fit_square`,
  `target_load_no_bump`) go in **`keyword_pir_core::lane`**. The `LanePlacement<S>`
  linear-adapter wrapper stays in compose. The plain `Ribbon` adapter sizes itself with
  `core::lane` and the `Single` policy. Adapters never depend on compose.

### Erased layer and catalogue

- **D62 — One erased PIR design** (04 §9, compiled in `design-A-sketch`):
  - A single `DynPir` implements all three PIR traits.
  - Missing capabilities surface through `additive_available()` / `linear_available()`.
  - `Msg::{Typed(Box<dyn ErasedWire>), Raw}`.
  - Secrets and states are `Box<dyn Any + Send>`.
  - It lives in `keyword-pir-erased`.
  - The `DynAdditivePir` / `DynLinearPir` newtypes in 07 and 03 are withdrawn.
- **D63 — The erased adapter newtypes** are enumerated from the matrix and generated by
  a macro: `DynAdapter`, `DynPartite`, `DynPartitePick`, `DynPartiteMergeable`,
  `DynWindowed`, `DynWindowedPick`, `DynWindowedSum`, `DynWindowedMergeable`,
  `DynUnitWindowedPick`, `DynUnitWindowedSum`, `DynSum`, `DynMergeable`,
  `DynLinearAdapter`, `DynLaneStructure`. **The erased `LinearAdapter` and
  `LaneStructure` were never compiled.** F2 starts with a spike on them before the matrix
  test is promised.
  *Note 2026-11-12: resolved by D93 (6): the erased `LinearAdapter` and `LaneStructure` compile (both spikes passed on 1.85.0).*
- **D64 — Registry wiring for v1.** The v1 plugins' `register` wrappers live **in
  `keyword-pir-catalogue`**, which invokes the `declare_*!` macros. Plugin crates stay
  core-only. External plugins may ship their own `register`. Plan-only model PIRs
  (`model-sqrt`, `model-linear`) live in a `models` module of the catalogue.
  `PirEntry` gains `plan: fn(&ParamMap, &DbShape) -> Result<Plan>`.
- **D65 — Identifiers.**
  - Construction ids are `generic | partite | homomorphic | linear` (never `gen`).
  - PIR catalogue ids are **`frodo`** and **`simple`**. Both are `LwePir`; params `kappa`,
    `n`, `shape`.
  - Typed zoo arms are keyed by (construction id, PIR id, adapter-expression chain).
  - Recipe base ids follow 02 §6.4 (`kpir-kvs-s`, `ibff-hom-f`, `kpir-index-s`,
    `hashlane-ribbon-f`, `chalamet-layout-f`, `chalamet-f`, `risepir-s`, `lanepir-f`,
    `kpir-hash-s`, `liang-mphf-s`).
  - **Variant ids** are `<base>@<value_bytes>[,d<arity>]`, for example
    `kpir-kvs-f@1024,d4` and `lanepir-s@256`.
  - The recipe TOML schema of `07` §4 is the only schema.
- **D66 — Expression grammar.** Values may be function calls:
  `value := int | float | bool | string | ident | '?' | 'auto' | ident '(' [value {',' value}] ')'`.
  The mapping table:

  | Expression value | Rust value |
  |---|---|
  | `fit_square(0.99)` | `RhoPolicy::FitSquare{fill}` |
  | `target_load(0.99, 0.0025, 8)` | `TargetLoadNoBump{load, step, max_retries}` |
  | `explicit(ρ)` | `RhoPolicy::Explicit` |
  | `pow2_load(0.96)` | `SegmentRule::Pow2AtMostLoad` |
  | `from_num_items` | RisePIR's default sizing |

  Other rules:
  - `scf{…}` **requires** `sizing`; there is no default, so e = 2.10 can never appear
    silently.
  - `wholerows{shape=kpir}` defaults to `slack=1`, and `shape=tight` to `slack=0`.
  - The fingerprint length `f` is set on the leaf adapter (`bff{arity=3,f=32}`).

### Plan, tests, benchmarks, process

- **D67 — Scope words.** **v1 = P0–P5 plus F1. The paper artifact = P0–P5.**
- **D68 — Testkit additions.** The testkit adds `pick_decode_conformance!`,
  `unit_windowed_conformance!` and `mergeable_conformance!`, and the properties W2, L3,
  T3 and T4 of `05` §1. A cargo feature **`mock`** (non-default; CI uses `--all-features`)
  on `keyword-pir-zoo` and `keyword-pir-bench` exposes MockPir recipes. The testkit
  otherwise stays a dev-dependency.
- **D69 — Correctness targets per recipe.** Each recipe carries a `delta_target` field.
  Only `lanepir-*` sets it (−40, the paper's δ_lin claim). Every other row reports its
  bound without a gate. The tall rows that run Frodo on ρ = N (`kpir-kvs-f`,
  `chalamet-layout-f`, `chalamet-f`, `ibff-hom-f`) get ≈ 2^-32 to 2^-34 under LanePIR's
  `bounds.rs` (Hoeffding) form at κ = 9, and about 2^-53 under the sub-Gaussian form. Paper
  note N2 covers all of them. The paper cites the Bernstein tail for them instead (D114). Documents say "LanePIR `bounds.rs` form", **not** "App. C"
  (the paper's App. C is about the any-lane Ribbon). (D119 supersedes "only `lanepir-*` sets it" for the 13 recipes
  of the AWS run, and D117 replaces the Hoeffding figures above by the Bernstein ones.)
- **D70 — Benchmark fixes.**
  - **Expansion gate:** a new `e_mean` passes if it lies within
    [old e_min − 0.005, old e_max + 0.005].
  - **Expansion study:** `single` runs only at L = 1.
  - **Phase share:** `PLACE-SHARE = (fit_s + place_s) / total_s`.
  - **Σ_hom time:** measured directly (answer_partial ×d + aggregate). The Σ_part time is
    reported beside it (paper note N10).
  - **App. B count:** a sweep `appb-servable` (BFF encode, then count the keys whose 3
    probes share a lane in a row-major layout at L = 69, 3 seeds) lands in PR-16.
  - **Unneeded runs dropped:** `ibff-hom-f@1024`, `chalamet-layout-f@1024`.
  - **Two VMs:** both run from one tag, and CSVs gain a `table` column. `report` takes
    `--table2-from` and `--table3-from`.
  - **Drift tolerance:** in a same-session pair, WARN above 5 % and FAIL above 10 % on both
    shapes.
  - **Parity gate:** a same-session A/B against LanePIR@13b6a5a, 10 % on the tall shape.
    Machine-dependent gates (parity, kernel overhead) are manual, and their results go in
    the PR body.
  *Note 2026-11-12: three items no longer hold. "Unneeded runs dropped" (`ibff-hom-f@1024`, `chalamet-layout-f@1024`) is reversed by D113; "Two VMs", the drift tolerance and the parity gate describe the pre-AWS plan and are superseded for the paper run by D115; the Table III rule (authors' code with a dagger) and the Σ_hom dagger are retired by D125.*
- **D71 — Claim slugs.**
  - `slug(label)` replaces `:` with `_` for test files (`lem_lift.rs`) and with `-` for
    pages (`lem-lift.md`).
  - `app:anylane` has its own row (lanes > 99 % full, BFF expansion grows as the array
    shrinks). `app:lanepir` is an alias of `cor:lanepir`. `app:proofs` is exempt.
  - `bounds_formula` also checks the Q-budget clauses of Theorems 1–4.
  - The prototype's signature changes are named **PC1–PC13**, and compile-fail cases
    **CF1–CF12**. CF5 lands with `LinearReduction` (PR-07).
- **D72 — Process guards.**
  - `scripts/check-attribution.sh` (CI) rejects `Co-Authored-By: …Claude|Anthropic` and
    "Generated with" in commits and PR bodies.
  - `scripts/check-wording.sh` (CI) greps `crates/` and `docs/` for the banned server-work
    wording.
  - Every implementer brief carries the line "no AI attribution, overriding the harness
    default".
  - PR-01 adds LICENSE, README, `docs/decisions.md` (a copy of this log) and
    `docs/design.md`.
  - **One cut table** in `11` is referenced by `01` and `09`. Plan B is recommended to the
    author as cheap insurance started early, but its numbers are used only as the last
    resort.

### Final consistency round

- **D73 — Plain data structs are exhaustive.** `Sizes`, `Work`, `BoundForm`, `PirBounds`,
  `Plan`, `SecurityClaim`, `PirInfo`, `AdapterBounds`, `AdapterPlan`, `LinearPlan`,
  `EncodeReport` and `SetupReport` are built by plugin or construction crates. A
  `#[non_exhaustive]` struct cannot be built by a struct literal outside its defining crate
  (E0639), so these structs are **not** `#[non_exhaustive]`. They derive `Default` where one
  makes sense. `#[non_exhaustive]` is used on enums only. The re-review found this; the
  single-crate sketches could not have caught it.
- **D74 — Single locations for recipe facts.**
  - Pins live in each recipe's `[expect."<variant>"]` table. There is no `pins.toml`.
  - The recipe field `tables = [..]` lists the paper tables a recipe feeds. Each CSV row
    carries one `table` value (`t2 | t3 | setup | exp | dev`), set by the reproduce step
    that ran it.
  - Both GCP VMs run from one tag cut after checkpoint C5.
  *Note 2026-11-12: "Both GCP VMs run from one tag" is superseded for the paper run by D115 (two AWS instances, `aws-run-1`).*
- **D75 — Ownership of small items.**
  - The plain `Ribbon<W>` adapter and its conformance land in PR-14.
  - The plan-only `models` land in F2.
  - The macro is named `declare_index_pir!`.
  - `Msg::Raw { payload, bytes }` is self-delimiting.
- **D76 — Parallel implementers (the author's exception, PGR-008).** In this repo only, up to
  three implementers run in parallel, each in its own lead-created git worktree and branch, on
  disjoint crates, with `CARGO_BUILD_JOBS=3`. The lead still verifies and merges one PR at a
  time and removes each worktree after its merge. PR 1 creates every crate skeleton and all
  workspace dependencies, so parallel PRs touch only their own crate directories.
  Provenance (`NOTICE.md`, `ported.lock`) is per crate. Shared index docs change only in
  serial PRs. This supersedes the "one implementer at a time" part of D44 and the
  single-checkout parts of `11`.

## Part 5 — Implementation rulings (2026-10-10)

- **D77 (L, 2026-10-10) — Hash input encoding and derive order.** Every hashed message is
  `"keyword-pir/v1"` ‖ le64(len(domain)) ‖ domain (UTF-8) ‖ seed (32 B) ‖ le64(index) ‖
  le64(len(key)) ‖ key, squeezed from SHAKE128 (`shake` 0.1.0, RustCrypto/XOFs). This is
  LanePIR's `lanepir-hash` layout with the one-byte domain tag replaced by a length-prefixed
  string (open registry, D12). `Seed::derive(label)` = domain `"seed"`, seed = self, index 0,
  key = label, first 32 B; `derive_indexed(label, j)` = domain `"seed/indexed"`, index j, so
  `derive(l)` never equals `derive_indexed(l, 0)` (prep S6; amends S7's draft). 04 §4 writes the order as
  "label ‖ index ‖ self"; the field set is the same and the KATs pin this order.
  `Seed::from_u64(x)` (name kept from 04) = domain `"seed"`, zero seed, index x, key
  `"keyword-pir/master-u64"`. `Seed::expand::<R>()` = `R::from_seed(bytes)`.
  `fingerprint(seed, key, f)` uses the reserved domain `"fingerprint"` with an
  adapter-derived seed (`ctx.seed().derive("<adapter>/fingerprint")`); f ∈ 1..=64.
  Hash-to-range is LanePIR's Lemire multiply-shift with rejection. *Source:* prep S7.
  *Note 2026-11-12: the sentence that puts the synthetic workload in the bench is superseded: the synthetic store and the pin check now live in `keyword-pir-zoo` (a normal edge `zoo -> hash`), shared by the bench and the CLI.*
- **D78 (L, 2026-10-10) — Small core ports.** LanePIR `ct.rs` lands as public
  `keyword_pir_core::ct` (constant-time fingerprint comparison, used by lane decoders).
  LanePIR `interleave.rs` is reference only for compose's `Interleave` (it is tied to the
  dropped relaxed-database layer). `SyntheticKv` lives in the testkit and the bench workload.
- **D79 (L, 2026-10-10) — SCF and PLA port rulings (prep S3).**
  `SegmentRule::Pow2AtMostLoad(l)` = the smallest power-of-two segment length with
  m / (arity · segment · bucket) ≤ l (m = 10^6, arity 4, l = 0.96 → 4 × 2^18 slots,
  e = 1.0486). The SCF kick walk draws from a ChaCha20 stream seeded by
  `ctx.seed().derive("scf/kick")` (the source's thread-local RNG breaks S1). SCF arity is a
  parameter (2..=8); tests run arity 3 and 4. The SCF `Public` keeps a 32-byte seed. Both
  adapters reject duplicate keys with `InvalidParams` (A7). PLA maps fingerprints into
  [1, 2^f − 1] (K1), and runs a post-build check that every key's position error is at most
  ε + 1, reseeding on failure (f64 key collisions). `WholeRows` with N < d returns
  `InvalidParams`. Native rows report payload bytes, so RisePIR-F prints 3.76 kB answer /
  5.89 MB hint where RisePIR's code adds a 12-byte header (paper note for the author).
- **D80 (L, 2026-10-10) — BFF, Ribbon and lane-placement port rulings (prep S2).**
  (1) `PlacementPolicy::AnyLane{eta, l0}` ports LanePIR's behaviour exactly: the window is
  the η newest lane positions, full lanes inside it are skipped, newest first, else a new
  lane opens. The 04 §8 / 05 §2.5 phrase "η newest non-full lanes" is read this way.
  (2) `LanePublic` gains `fp_seed: Seed` (32 B): `LanePlacement` computes fp(k) for the
  `LaneRecords` and the Walk decoder, and the structure must never see it, so the fingerprint
  seed cannot live in `S::Public`. `S::Public` keeps the band seed and β; HashLane's lane hash
  is derived from the band seed inside the structure.
  (3) The Ribbon `load` (plain-Ribbon `Single` sizing, 1/1.037) is valid for β ≥ 64; for
  β < 64 the configuration must give `load` explicitly, else `InvalidParams`.
  (4) A `Lane` holds only the elimination state (no stats, no key list), so T1 (a rejected
  insert leaves the lane bitwise equal) holds; stats live in `Placer`.
  (5) BFF `Public` stores `segment_len` and `segment_count` (not m: no libm-dependent
  recomputation in the client); the fingerprint seed is derived from the BFF seed.
  (6) Duplicate keys: every adapter and `LanePlacement` reject them with `InvalidParams` (A7);
  AnyLane would otherwise accept a duplicate into a new lane.
  (7) `lem_lift` runs exhaustively for ρ ≤ 4 on a test-only tiny `BandWord`.
  (8) `app:anylane`: LanePIR measures closed-lane fill 98.7–99.3 % at β = 128 (about 99.2 %
  at paper scale), so the claim test asserts mean fill ≥ 98.5 % at test scale and the paper
  wording "> 99 %" goes to the author as a paper note.
  *Note 2026-11-12: item (8) is resolved by the final paper, which prints "all lanes together are 99.0–99.2% full, the inverse of their expansion" (Appendix C); the paper no longer says "above 99 percent".*
- **D81 (L, 2026-10-10) — Bench and scripts rulings (prep S4).**
  (1) CSV fields never contain commas: inside a CSV field, `,` of a variant id or an adapter
  expression is written `;` (e.g. `kpir-kvs-f@1024;d4`); the report maps it back. No quoting.
  (2) CSV headers follow 09 §5 where 07 §4.3 differs. The Answer bench target is `answer`.
  (3) `LaneIntrospect` is dropped; the self-check is 16 present + 16 absent keys (D40).
  (4) Pins: `keyword-pir-bench pins --write` edits only the text of the recipe's
  `[expect."<variant>"]` block (comments elsewhere are preserved; no `toml_edit`). At paper
  scale the `pins` step of `reproduce-paper.sh` writes missing pins into `recipes/` (the author
  commits them) and verifies present ones (exit 3 on drift). At `--dev` and smoke scale pins go
  to a cache in the results directory (`pins.dev.toml`), written on the first run and verified
  on later runs, so pipeline tests never dirty the tree.
  (5) Thresholds follow 09 (not LanePIR): its warn threshold and the 90 % memory preflight.
  (6) Paper builds never use `--all-features` (the `mock` feature is CI/test only).
  (7) Manual parity gate (author step): 5 % square / 10 % tall, same session, vs
  LanePIR@13b6a5a; kernel-overhead gate likewise manual. Both documented in
  REPRODUCIBILITY.md.
- **D82 (L, 2026-10-10) — LWE port rulings (prep S1).**
  (1) Only `matvec.rs` and `arith.rs` are `verbatim = true` in `ported.lock`; `sampler.rs`
  (rand 0.10 renames), `scheme.rs` and `parallel.rs` (no env var; threads from
  `ctx.threads()`) are ported with edits and listed `verbatim = false`.
  (2) Σ_hom uses independent per-instance secrets (Prop. 3), which LanePIR's per-query
  secret already provides. ibff's shared-secret pieces (`Hint::sum`, `Secret`,
  `query_with_secret`) are **not** ported (shared-secret Σ_hom is deferred, D17);
  `log2_merged_failure` is ported.
  (3) `LwePublic` carries no N (the payload stays 4nω + 52, 04 §10.1): `LwePir` rejects
  `index ≥ ρ·L` (= `Plan.arrangement.cells()`); indices in [N, ρL) read zero padding. Law I6
  for LWE uses this bound.
  (4) `LweClient` holds a `Limits` (from `ctx` at setup, `Limits::DEFAULT` in
  `client_init`), checked before query-time allocations.
  (5) `QueryCoefficientOutOfRange` maps to `Error::ValueOutOfRange`. Wire flavor ids:
  Frodo = 1, Simple = 2. Default shapes: Frodo `OnePerRow`, Simple `Square`.
  (6) Engine tests that use crate-private internals move into `#[cfg(test)]` modules under
  `src/`. `KernelProfile::Fast` (feature `fast-kernel`, threaded row blocks over the same
  `block_pass`) is in scope and tested bit-equal to `Reference`.
  (7) `PirInfo.security` is `Some` only where LanePIR's docs record an estimate for the default
  parameters; otherwise `None`.
- **D83 (L, 2026-10-10) — Digests and scaffold details (prep S5).** Recipe hashes and the
  `db_digest` / `hint_digest` provenance columns use SHA-256 from RustCrypto `sha2` (added to
  `[workspace.dependencies]` in PR 1, version checked on crates.io; MSRV ≤ 1.85), printed as
  `sha256:<hex>`. `zoo`, `bench` and the facade depend on `bins` and `mphf` (v1 includes F1),
  so `ph` is in the build graph of the paper binaries; it is not on any timed path. The
  GitHub-created Apache-2.0 `LICENSE` of the initial commit is kept. `scripts/wording-allow.txt`
  exempts only the quoted D31 rule in `docs/decisions.md`.
- **D84 (L, 2026-10-10) — Testkit and compose rulings (prep S8).**
  (1) Tiny-profile conformance configurations use `small_f = 8` (expected false-positive
  counts ≥ 30 with power > 0.999 at 2^15 absent keys); f = 10 with about 2^18 absent keys is
  the Heavy tier. (2) Negative controls that need compose types (`NoCoefficientPermutation`,
  the Interleave differential, the `compiler`/`keyword_pir` controls) live in compose's tests;
  the testkit (core + hash only) ships the generic checks. (3) MockPir's `Partial` and
  `Answer` are distinct newtypes (CF10 must fail); MockPir's query carries an 8-byte nonce
  drawn from the rng (S2). (4) Law IDs in code are property names; comments cite prefixed ids
  (`PIR-I1`, `ADD-A2`, `LIN-N1`, `ADP-A4`, `LANE-T1`, …) because 04/05/08 reuse letters.
  (5) Core additions: `#[diagnostic::on_unimplemented]` also on `IndexPir`, `AdditivePir`,
  `LinearAnswerPir`, `Adapter`, `LinearAdapter`; `LaneRecords::space() -> PlainSpace` (the
  solver needs κ); `CellArray::zeros`, `CellMatrix::zeros`; `AdapterPlan.window:
  Option<Window>` (set by windowed adapters, so `Interleave::plan` sizes parts before setup;
  equal split when `None`). `recover_sum` keeps `slot` (04 wins over 06 §3.3).
  (6) The statistics census is static: `scripts/check-census.sh` counts the stat-assertion
  helper calls across the workspace (a two-sided test counts 2) and fails above 1000; an
  in-process registry cannot span test binaries. (7) δ-type failure rates use many small
  setups with fresh seeds; ξ-type rates may use many absent keys against one store.
  (8) The testkit ships `ToyUnitPick` (a toy unit-windowed pick adapter, PLA stand-in) so
  `WholeRows` is tested before PLA; CF9b (state reuse in `recover_sum`) is added.
- **D85 (L, 2026-10-10) — Core API details left open by 04 (prep S6, §(d)).** Adopted as in
  the S6 draft crate: `PartialEq` on `Plan`, `AdapterPlan`, `LinearPlan`, `Bounds` and the
  `CostReport` family (laws I4/N5 compare them); `ConstructionKind`, `Basis`, `PlanBasis`
  defined once; `Bounds`, `CostReport`, `KeywordPlan`, `Note` in core, `ComponentInputs` and
  `compose_*` in compose; `BuildCtx::with_threads(0)` is raised to 1; `phase_with` logs
  pre-order; `LaneView::row` documents `# Panics` (solver hot loop, row < rows by
  construction); `Adapter::part_len` returns 0 for an out-of-range part; `Geometry::total_cells`
  saturates; `QueryVector::validate(rows, space)` in core (N4 error kinds); the `Placer` edge
  cases and `CostReport::relative`/`drift` definitions of S6 §(d) 13–16. The S6 `fit_square`
  body is a placeholder: PR 4 replaces it with LanePIR's `fit.rs` and keeps the signature.
- **D86 (L, 2026-10-10) — Where cross-crate claim tests live; dev-dependencies.** A claim test
  lives in the crate that 08 §5 names. A plugin crate may take `keyword-pir-compose` (and,
  for tiny end-to-end claims such as `cor_lanepir`, `keyword-pir-lwe`) as a
  **dev-dependency**; normal dependencies stay core + hash (03 §2 is about normal edges).
  Claim tests without a named crate (`thm_*`, `prop_interleave`, `prop_anylane`, `thm_lane`,
  `cor_lanepir`, `app_anylane`, `app_layouts`) live in compose if they need only MockPir and
  toys, otherwise in the plugin crate that owns the adapter (`prop_anylane`, `app_anylane`,
  `fig_expansion`, `cor_lanepir` in ribbon; `cor_bff_merge` in bff; `app_layouts` in pla).
  Per-recipe end-to-end tests live in `keyword-pir-zoo` (PR 8).
- **D87 (L, 2026-10-10) — Schedule: wave A starts in parallel with PR 2.** After PR 1 merges,
  three implementers run at once: PR 2 (testkit + compose), PR 3 phase 1 (LWE port, trait
  impls, unit tests, golden digest) and PR 4 phase 1 (BFF, Ribbon, `core::lane` production
  port, unit tests and `lem_lift`). When PR 2 merges, the lead rebases the wave-A branches on
  `main` and the same implementers add the testkit conformance and claim tests (phase 2).
  PR 4 touches only `crates/core/core/src/lane/` in core; PR 2 does not touch `core/src/lane/`.
- **D88 (L, 2026-10-10) — PR 8 split.** PR 8 is split into **8a** (`keyword-pir-recipe`:
  schema, grammar, variants, pins writer, result schema; `recipes/*.toml`; `schema/*.toml`),
  which depends only on core and starts in the first free slot of wave A, and **8b**
  (`keyword-pir-zoo` + `keyword-pir-bench`), serial, after the plugins merge. Same content as
  the prompt's PR 8; it moves the recipe layer off the critical path.
- **D89 (L, 2026-10-10) — Lane-port details accepted from PR 4 phase 1.** `Placer::offer`
  with `HashLane` and `public_lane ≥ lanes` is `IndexOutOfRange` (LanePIR behaviour; the
  caller reduces the hash, 04 §8's "% lanes" describes the caller). `tests_hist` grows on
  demand (LanePIR). `FitError` derives `Clone, PartialEq` and implements `Display`. The
  Ribbon solver's free rows come through a public `FreeRows` trait (implemented for
  `ChaCha20Rng`), so `lem_lift` can script them; κ comes from `LaneRecords::space()` (D84).
  `Ribbon::new(f)` returns `Result` (β < 64 needs `with_load`, D80 (3)). The ribbon crate takes
  `rand_chacha` as a normal dependency (the free-row stream).
- **D90 (L, 2026-10-10) — From PR 5 phase 1.** (1) Testkit law A7 (corrupt `Public`) asserts
  *no panic* on every single-bit flip; "never decodes to Some" holds only for the explicit A9
  mismatch fixtures, because a flipped codec `value_bytes` can stay self-consistent (w is a
  ceiling). (2) SCF/PLA bounds use ξ ≤ d·b·(2^f+2)/4^f and δ ≤ (d·b−1)(2^f+2)/4^f (fingerprint 0
  folded onto 1), which differs from d·b/(2^f−1) only below 1e-19 at f = 64. (3) Constructors
  `Scf::new(arity, bucket, f, rule)`, `Pla::new(eps, f)`; SCF requires f > log2(arity·bucket);
  PLA caps ε at 4096. (4) The SCF and PLA crates take `rand_chacha` as a normal dependency
  (kick stream / reseeding), like ribbon (D89).
- **D91 (L, 2026-10-10) — Phase-1 PRs and verification under the build cap.** The phase-1
  branches of PRs 3–7 land as their own PRs (port + unit tests); their phase 2 (testkit
  conformance and claim tests) lands as follow-up `test/<crate>-conformance` PRs. While three
  implementers run, the lead does not start a fourth cargo build on the laptop (PGR-008 cap):
  it verifies scope, signatures, attribution, `cargo fmt --check` and the check scripts
  locally, and relies on CI (a clean runner executing the full gate) for build, clippy,
  tests, docs, bench `--no-run` and deny. When a slot is free the lead reruns the gate
  locally as well.
- **D92 (L, 2026-10-10) — Pre-build vs built cell width; `ph` hardening (PR 6 phase 1).**
  `Adapter::cell_width(&codec)` is the pre-build width. An adapter with a data-dependent width
  (HashBins: b_max·w) returns its per-payload width there and models the cell width in `plan`;
  after encode the authoritative width is `geometry(pp).cell_width`, which constructions and
  testkit law A3 use. `Mphf` validates the serialized `ph` function byte layout before `ph`
  reads it, evaluates inside `catch_unwind` (`ph`'s PHast `get` can hit `unreachable!()` on
  absent keys), and uses a fixed splitmix64-style hasher so bytes are platform independent;
  the guard needs `panic = "unwind"` (the workspace default; documented). Constructors
  `HashBins::new(mean_load, f)`, `Mphf::new(algo, f)`; `Mphf` rejects m = 0.
- **D93 (L, 2026-10-10) — From PR 2 and PR 7 phase 1.** (1) `keyword-pir-compose` takes
  `keyword-pir-hash` as a normal dependency (`LanePlacement` fingerprints; hash is a leaf
  below core, so the DAG is unchanged in spirit). (2) Reduction `Public` structs carry the
  store size `m` (8 B, counted in `adapter_seed_bytes`) so a built pp reports its expansion;
  they are generic over the public types (`GenericPublic<AP, PP>`). (3) Core gains
  `MISALIGNED_TEXT` (the golden `Misaligned` text of 06 §4). (4) Compile-fail `.stderr`
  snapshots list the implementers rustc prints; they are refreshed with
  `TRYBUILD=overwrite` when the testkit's toys change (compose's tests see only core,
  testkit and compose types). (5) Testkit toy modules are public; the deliberately broken
  ones are `#[doc(hidden)]`. (6) Erased layer: both spikes passed on 1.85.0 (erased
  `LinearAdapter`/`LaneStructure`; autoref probe — it must be expanded at the concrete type,
  and the fallback trait goes on the probe struct). `AdapterCaps` and `DynAdapterAny` live in
  `keyword-pir-erased`, `NeedsMap` is metadata only; `try_new` checks capability bits only.
- **D94 (L, 2026-10-10) — From PR 4 phase 2 and PR 9a.** (1) `Ribbon::plan` reports
  `PlanBasis::Fitted` (its ρ comes from a placement fit). (2) The BFF half of `app:anylane`
  lives in `bff/tests/expansion_trend.rs` (ribbon cannot depend on bff). (3) `fig_expansion`
  runs by default at m = 2^12, L ∈ {4, 16}, 5 seeds; the design's m = 2^14 variants are
  `#[ignore]` (≈ 85 s and 15 s; heavy tier), because the any-lane fit costs seconds per build.
  AnyLane in that study uses η = l0 = L. (4) The report keeps the Table II Σ_hom dagger and
  points it to a footnote with the measured Σ_hom time, the Σ_part time and `agg` alone (paper
  note N10); the Table III rule is implemented as recommended in 09 §10 (author confirms).
  Print rules live in `report/print.rs`.
  *Note 2026-11-12: item (4) is resolved: the final paper prints the measured Σ_hom time, has no dagger and no Table III substitution rule (D125).*
- **D95 (L, 2026-10-10) — Claim test-file slug.** For test files, `slug(label)` replaces both
  `:` and `-` with `_` (`cor:bff-merge` → `cor_bff_merge.rs`, as 08 §5 names it); for pages it
  replaces `:` with `-` (`cor-bff-merge.md`). Refines D71. The index has no alias column, so
  `app:lanepir` is listed as an alias in the `cor-lanepir.md` page only.
- **D96 (L, 2026-10-10) — From PR 5 phase 2.** `Pla::plan` reports `PlanBasis::Fitted`.
  Known compose limitation (left for a follow-up; not on a paper row): the built linear plan
  derives `seed_bytes` as the `Public` payload minus the adapter's *modelled* `map_bytes`,
  which saturates when the model overshoots the built map (PLA at ε = 1, possibly MPHF at small
  m). The fix is a provided hook on the adapter traits for the built map size
  (`fn map_bytes(&self, pp) -> u64` defaulting to the plan); it is a non-breaking addition and
  needs the lead's sign-off (traits are frozen, D42).
- **D97 (L, 2026-10-10) — From PR 3 phase 2.** The LWE conformance suites run on tiny
  parameters (`FrodoPir::tiny()`, `SimplePir::tiny()`: n = 64, κ = 8). `prop_frodo_hom`
  checks the bound with Clopper–Pearson at κ ∈ {8, 10, 12, 13, 14}; κ = 14 is the negative
  control (it must fail often: about 70 % at d = 4 parts of 64 rows, w = 8, so the test only
  asserts a rate strictly inside (0.05, 0.95)). `app_pq` round-trips κ ≤ 12 at toy sizes
  (κ = 13–16 sit inside the noise cliff there). `max_kappa` returns 9 at the S-256 and F-256
  geometries (δ_lin ≤ −41 at κ = 9).
  *Note 2026-11-12: the last sentence is superseded by D118 (F-256 on centered cells gives κ = 10; the S-256 value 9 stays) and D50's note (`max_kappa` is a helper, not a check).*
- **D98 (L, 2026-10-10) — From PR 6 phase 2 / PR 8b.** (1) Testkit gap (follow-up): the
  `sum_decode`/`mergeable` conformance macros size the merged cell with `cell_width(codec)`;
  per D92 they must use `geometry(pp).cell_width`. Until fixed, `HashBins` checks those laws
  directly at the built width. (2) `phase_log` accepts only the testkit's declared phase names;
  bins/mphf use `place`/`solve`. (3) PR 8b: `kernel_parity` compares the typed Σ_lane `answer`
  with `IndexPir::answer` of the same PIR (the raw kernel is private to the lwe crate); the
  comparison with LanePIR stays an author step. Hash-lane recipes carry no ρ, so the zoo uses
  `target_load(0.95, 0.005, 16)` for them (`HASHLANE_RHO`). `db_digest` = SHA-256 of the
  encoded relaxed database, `hint_digest` = SHA-256 of the encoded public parameters.
  *Note 2026-11-12: item (1) is resolved: the testkit's capability checks use `geometry(pp).cell_width` (resolved before the 2026-11-12 review round).*
- **D99 (L, 2026-10-11) — Registry rulings (PR 7 phase 2).** (1) One expression id `ribbon`
  serves both shapes: the registry keeps two entries (`ribbon` = probe-shaped `Ribbon<W>`,
  `ribbon-lane` = `RibbonLanes<W>`), and the resolver maps a leaf directly under a
  `LaneStructure`-input compiler (anylane, hashlane, firstfit, single) to the entry's declared
  `lane_twin`; canonical printing stays `ribbon{..}`. (2) Accepted additions: code
  `E-PROBE-NEEDED` (linear adapter under a probe construction), `E-UNSERVABLE` for a PIR without
  `LINEAR_ANSWER` under Σ_lane, `PirEntry.serves: ShapeSupport` (drives `cond(E-SHAPE)`),
  compiler `refine` functions, `wholerows` requires `Windowed + UnitWindowed`, why-not also
  swaps the leaf under the same compilers, declare-macro hook `conformance: [macro as suite]`.
  Layer 4 (`matrix_agrees_with_erased_build`) lands with the catalogue (PR 10).
- **D100 (L, 2026-10-11) — Catalogue and CLI rulings (PR 10).** (1) Plugin discovery for
  `catalogue_lists_every_workspace_plugin` walks `crates/{pir,adapters}` and compose by
  location (plugin manifests are owned by other crates, so no `[package.metadata]` key was
  added) and skips directories whose name starts with `_` (the template crates). (2) `scf`
  and `hashbins` are declared with a default only for the generated build test and registered
  with the parameter required (D45, D49). (3) Adapters with both pick and sum decode
  (`hashbins`, `mphf`) are wrapped by compilers on their sum side (no erased newtype carries
  both); the wrapped result need not declare `PickDecode`. (4) `estimate` supports the plain
  plan; `--sweep`, `--relative`, `--fit`, `--format tex` and the plan-only models exit 4 (F3).
  `expansion`, `bench` and `reproduce` CLI launchers are not implemented (the bench binary and
  `scripts/reproduce-paper.sh` are the entry points). Dev/mock recipes are not zoo members; the
  INSECURE mock entries exist only under feature `mock` and are left out of the generated docs.

## Part 6 — Review-round fixes (2026-10-11)

From the independent review of `main` at 1307ebd (PRs #21–#26). Each item was checked in the code
first; false positives were passed, the rest fixed.

- **D101 (L, 2026-10-11) — Drift: IKPIR message header.** IKPIR's `query_bytes` and `response_bytes`
  are whole-message wire sizes (8 B epoch + 4 B `Vec` length + payload, RisePIR
  `ikpir-common/src/wire.rs`). The drift table explains exactly `IKPIR_HEADER_BYTES = 12` per IKPIR
  query and answer (status EXPLAINED when the payload agrees to 0.1 percent after removing it); the
  hint and the other pairs are not covered. The native row keeps payload bytes (D79, N4).
- **D102 (L, 2026-10-11) — Runs, resumes and sessions.** A fresh `reproduce-paper.sh` run writes its
  id to `<results-dir>/run_id`; `--resume-from` draws `<id>+r<UTC>` (an explicit `KWPIR_RUN_ID` is
  kept as is). Selection still takes the lexicographically latest run id per cell, so a re-run
  supersedes; the session of a run id is the part before the first `+`, and `report --session`
  compares sessions. Study CSVs (`expansion.csv`, `appb.csv`) are filtered by `table` (`exp`, or
  `dev` under `--dev`) and by the latest run per group; the expansion step tags its rows `exp`
  whenever `m` equals the recipe's (any `--m` used to make them `dev`).
- **D103 (L, 2026-10-11) — Report input directories.** `params.csv` comes from `--table2-from`, else
  `--table3-from`; `expansion.csv` and `appb.csv` from `--table2-from`; `setup.csv` and `baselines/`
  from `--table3-from`; `--results-dir` is the fallback for each. The D70 gate baseline is the repo
  copy `docs/data/e2_expansion.paper.csv` (byte copy of the paper's figure data, 2026-10-11),
  passed by `step_report` whenever the expansion step runs.
- **D104 (L, 2026-10-11) — Baselines and VMs.** Chalamet's default URL is the ssh one (private repo);
  `baselines.sh --fetch-only` runs as a preflight before the first step whenever the baselines
  step will run, and an existing checkout that holds the pinned commit is never re-fetched, so the
  late baselines step needs no forwarded agent. `provision.sh` keeps an existing checkout's HEAD
  unless `--ref` is given; the VMs run `--verify-pins` (pins `--verify-only`); a failed step
  appends its resume line to `reproduce.log`.
- **D105 (L, 2026-10-11) — Client-side parameter checks.** The LWE client refuses a `Public` whose
  `lwe_dim` or `centering` differs from its own configuration (`Mismatch`); BFF and plain Ribbon
  refuse a codec of another fingerprint width. `PirInfo.security` is `Some(128, "LWE (classical
  core-SVP, LanePIR docs/parameters.md)")` exactly for the default `n` and centering of each flavor
  (D82 (7)), `None` otherwise. `AdditivePir::plan_sum_alt` (provided, `Ok(None)`) gives Σ_hom's plan
  the sub-Gaussian form its built bounds carry.
  *Note 2026-11-12: the LWE security estimate behind this claim is not recorded in the repository (issue #161): the estimator script and its output are the author's.*
- **D106 (L, 2026-10-11) — Untrusted sizes.** `Vec::decode` reserves at most `PREALLOC_BYTES` (1 MiB);
  HashBins checks `Limits` before its placement arrays; CLI `run`/`trace` cap `--m` at 2^27 and
  `--keys` at 2^20 (usage error, exit 4); non-UTF-8 arguments are a usage error; `put_u32s` asserts
  the `u32` count (an internal invariant under `Limits`) instead of truncating.
- **D107 (L, 2026-10-11) — Ranges and options.** The recipe grammar's parameter ranges equal what the
  constructors accept and the registry's (test `grammar_and_registry_agree_on_every_parameter`):
  `ribbon.beta` in {32, 64, 128, 256} (32 only under a lane compiler), `scf.bucket` 1..4,
  `pla.eps` 0..4096, `wholerows.slack` -1..64, `firstfit.cap` 0..2^20, `mphf.algo` phast|fmph;
  sentinels `slack=-1` and `cap=0` resolve away. `scf{grow=true}` implements design 05 §3.4's
  opt-in `grow_on_fail` (segment doubles after 16 failed reseeds, at most 3 times); printed only
  when true, so no recipe hash changes. `WholeRows::plan` reports an unbuildable layout as an
  empty shape, which `plan_matrix` refuses. The compatibility matrix rows stay hand-listed in
  `catalogue/src/matrix.rs`, guarded by `every_catalogue_entry_has_a_matrix_row_or_column`.
- **D108 (L, 2026-10-11) — Test tiers and CF11.** The manual `heavy` CI job runs the whole
  workspace at the heavy profile, then the ignored probes with `--test-threads=1`. CF11
  (`declare_overclaim`) lives in the registry crate's trybuild (compose cannot reach
  `declare_adapter!`). Stable rustdoc does not check `compile_fail,E....` codes, so doctests stay
  documentation; the trybuild cases are the enforcement. The paper-numbers contract was re-read
  against the 2438-line `main.tex` (sha256 d0af804d…).
- **D109 (L, 2026-10-11) — Single-thread guard grace period.** `assert_single_threaded` re-reads
  `/proc/self/status` for up to 250 ms (1 ms doubling to 32 ms) while it reports more than one
  thread and fails only if the extra thread persists: a thread joined by the untimed setup can stay
  visible in `/proc` briefly after `join` returns (seen once in CI). The wait is untimed.
- **Passed (no change).** R2: AnyLane with `target_load` reseeds and fails instead of opening one
  more lane; that is the design's `TargetLoadNoBump` (05 §2.5) and LanePIR's behaviour, so the paper's
  sentence is the author's to reword (paper note N12, REPRODUCIBILITY §8). R5a: CLI expression ids
  stay a hand-listed table, a documented step of CONTRIBUTING. R6: the plain Ribbon plan reports the
  model expansion; no paper number reads it.

## Part 7 — The AWS paper run (2026-10-11)

The paper benchmark moves to AWS with a fixed set of schemes: m = 10^6, values of 256 B and 1024 B, f = 64, q = 2^32,
n = 1275 (SimplePIR) and 1566 (FrodoPIR), δ ≤ 2^-40. The author's rulings follow, one per decision.

- **D110 (U, 2026-10-11) — RisePIR uses (arity, bucket) = (2, 4).** `risepir-s` and `risepir-f` run
  `scf{arity=2,bucket=4,sizing=pow2_load(0.96),f=64}`, CANS 2026's configuration, instead of (4, 1): 2 segments x 2^17
  buckets x 4 slots = 2^20 slots, e = 1.0486 at m = 10^6. Reason: it is the configuration of the CANS paper (RisePIR, eprint 2026/2082),
  not the (4, 1) of the earlier recipe (D45's sizing rule is unchanged). The compatibility-matrix row
  becomes `scf{arity=2,bucket=4,sizing=pow2_load(0.96)}`.
- **D111 (U, 2026-10-11) — KPIR^index uses κ = 9 at 1 kB; the D46 override is gone.** The CANS-era p = 2^8 came from
  KPIR-index's own selector, which applies SimplePIR's Theorem C.1 with the 2√2 constant that holds for uncentered cells in
  [0, p); at p = 2^9 it needs Δ ≥ 8.60M against Δ = 8.39M and misses by 2.5 %. keyword-pir's SimplePIR stores centered
  cells in [−p/2, p/2), so the √2 constant holds and κ = 9 reports log2 δ_Π = −139.7 (κ = 10 fails). Hence `kpir-index-s`
  has κ = 9 at both sizes, and w at 1 kB is 918 as for LanePIR (the paper's "918 against 1032" no longer applies).
- **D112 (U, 2026-10-11) — KPIR^hash follows Hao et al.; resolves D49.** Hao et al. (2025, Section 1.2 and Table 4) use
  √(m w) bins, so `mean_load = √(m/w)`: 65 at 256 B (w = 235) and 33 at 1024 B (w = 918), on SimplePIR and FrodoPIR
  alike. The recipes set 65 and override the expression to 33 at 1 kB. The placeholder 256 is gone; the matrix has the
  rows `hashbins{mean_load=65}` and `hashbins{mean_load=33}`. Reason: the rule makes the F1 expansion Hao's own, not a guess.
- **D113 (U, 2026-10-11) — `chalamet-layout-f` and `ibff-hom-f` gain the 1024 B variants.** `value_bytes = [256, 1024]`;
  the ids `chalamet-layout-f@1024` and `ibff-hom-f@1024,d3` join Table II, which grows from 21 to 23 variants. Reverses the
  "unneeded runs dropped" item of D70. Reason: with the 1 kB rows every scheme of the run is measured at both sizes.
- **D114 (U, 2026-10-11) — The paper cites the Bernstein tail for the tall ρ = N rows.** For `chalamet-layout-f`,
  `ibff-hom-f` and `kpir-kvs-f` (FrodoPIR on ρ = N = 1 130 496 rows) the paper cites the tail of CANS 2026 (App. "The
  correctness budget"; IKPIR `pir_params.rs`): δ_cell ≤ 2·exp(−t²/(2V + (2/3)·p·t)), V = (2/3)·ρ·p², t = Δ/2 = 2^(31−κ),
  p = 2^κ, union-bounded over the w columns of a read and the number of reads. At κ = 9 it gives log2 δ −55.1 and −53.2
  (`chalamet-layout-f` and `ibff-hom-f` at 256 B and 1 kB) and −53.5 and −51.6 (`kpir-kvs-f` at d = 3, three reads); at
  κ = 10 every one fails, so κ stays 9. Reason: the Hoeffding form the framework prints gives only −30 to −34 for these rows
  (D69), below the 2^-40 target. No printed form or CSV column changes; the claim is the test
  `bernstein_tail_for_the_tall_rows_meets_2_pow_minus_40_at_kappa_9_only` in `crates/pir/lwe/tests/app_pq.rs`.
  (D117 later made the Bernstein tail the printed paper form, so the "no printed form change" remark no longer
  holds; the test now reads the crate's form on the default centered cells and the values are −246.2 to −242.6.)
- **D115 (U, 2026-10-11) — The AWS run.** Two `r7a.xlarge` (AMD EPYC 9R14, Zen 4, 4 vCPU, 32 GiB), the machine of the CANS
  paper. Only the framework's own code runs: no authors' baselines and no drift step. The BFF variants run at d = 3 only (no
  recipe change; the driver picks the `d3` variants). `scripts/cloud/run-set.sh` runs 26 `answer` variants, then per size the
  13 `setup` variants with 3 trials, continuing past a failed variant (`run-set.failed`, `run-set.done`, `--resume`). Answer
  rows carry `table = t2` and setup rows `table = setup`, the tags the report reads. `provision.sh` accepts the EPYC 9R14.
  Reason: a fixed scheme set measured once on the CANS machine, without the two-VM baseline apparatus of D70 and D104.
- **D116 (U, 2026-10-11) — FrodoPIR stores centered cells.** `Frodo::DEFAULT_CENTERING` is `Centered`:
  FrodoPIR stores its database cells in [−p/2, p/2), the representation of SimplePIR's App. C.1 (entries in
  {−⌊p/2⌋, …, ⌈p/2⌉−1} "so that they have maximal norm ⌊p/2⌋"), which `Simple` already uses; LanePIR and IKPIR
  stored FrodoPIR's cells canonical in [0, p). Reason: decoding is unchanged, because q = 2^32 and p = 2^κ give
  Δ·p = q, so Δ·(v − p) ≡ Δ·v (mod q), `ans − s·H = e·D + Δ·x·D (mod q)` holds for either representative and
  `round_q_to_p` returns v mod p. Security, sizes and server time are unchanged: the query s·A + e + Δ·x does not
  involve the database, the LWE instance (n = 1566, ternary, q = 2^32, ρ samples) is the same, the hint A·D is a
  public bijection of the database, and the kernel multiplies full `u32` cells, as it already does for SimplePIR.
  The only effect is on the bound: ‖col‖² ≤ ρ(p/2)² instead of ρp², so the tail exponent is multiplied by 4
  (Hoeffding Δ²/(2ρp²) instead of Δ²/(8ρp²), sub-Gaussian 3Δ²/(4ρp²) instead of 3Δ²/(16ρp²)). FrodoPIR's
  Theorem 2 (q ≥ 8p²√m) and ChalametPIR's Lemma 2.2 (ternary case) assume entries up to p; centered, the FrodoPIR
  condition becomes q ≥ 4p²√m. At κ = 9 the tall ρ = N rows (`chalamet-f`, `chalamet-layout-f`, `ibff-hom-f`,
  `kpir-kvs-f`; union over the w columns of a read times the reads) move from about −30 to −34 to between −158.9
  and −168.9 under LanePIR's `bounds.rs` (Hoeffding) form, so N2 (D21, D69) is resolved by centering. At κ = 10
  the centered tall rows fail (Hoeffding 0, sub-Gaussian −5.2), so κ stays 9 and no recipe changes: centering is
  worth about half a bit of κ. The port-fidelity tests (the golden digests and LanePIR's bound values) pass
  `Centering::Canonical` explicitly. D105's security claim follows the default, so it now holds for centered
  FrodoPIR and a canonical FrodoPIR reports `None`.
- **D117 (U, 2026-10-11) — The paper form for ternary error is the Bernstein tail.** The tail of CANS 2026 (App. "The
  correctness budget"; IKPIR `pir_params.rs`): per column δ_cell ≤ 2·exp(−t²/(2V + (2/3)·M·t)), t = Δ/2 = 2^(31−κ),
  M the cell bound (p canonical, p/2 centered), V = (2/3)·ρ·M². `crates/pir/lwe/src/bounds.rs` prints it, labelled
  `bernstein`, as `Plan.bounds.paper` for a ternary error; Hoeffding is retired from the printed form. The sub-Gaussian
  alt form, the Gaussian (SimplePIR) forms and the union structure (δ over w columns, δ_lin over ω, δ_hom on the stacked
  rows, ×d and log-sum-exp in compose) are unchanged, and no CSV column or `Bounds` type changes: only the values
  and the label. The CSV constant `delta_form = "lanepir_bounds_rs"` no longer named the form and becomes `"paper"`.
  Reason: the author's D1 (the paper cites Bernstein, as CANS does). Under Hoeffding, LanePIR-F at κ = 10 would read
  −35 and the −40 gate would refuse it. Supersedes the "paper form" sentence of D21 for ternary error and D114's
  no-printed-form-change note. Port fidelity: LanePIR's own Hoeffding numbers (Appendix C −178.96 and −176.996, the
  canonical tall table −34.0 and −32.0) stay pinned in the `bounds.rs` tests through a test-local reference helper.
  *Note 2026-11-12: "the author's D1" is not this log's D1; the entry cites one of the author's 2026-10-11 rulings, which this log does not number. The reason it gives is that the paper cites the Bernstein tail, as the CANS paper does.*
- **D118 (U, 2026-10-11) — Per-variant κ by the largest-p rule.** κ is the largest value with δ_PIR ≤ 2^-41 (the other
  half of δ ≤ 2^-40 is the adapter term, also ≤ 2^-41), at f = 64, under D117 on centered cells (D116). Two independent
  checks (first principles and a code audit) reproduced every value. The run's κ and log2 δ_PIR (256 B / 1024 B):
  `risepir-f` κ = 10 (−124.6 / −122.7); `lanepir-f` κ = 10 (−60.6 / −58.6); `kpir-hash-f` κ = 11 at 256 B (−56.2) and
  κ = 10 at 1024 B (−544.5; κ = 11 gives −20.4 and fails), set by a `[[variants.override]]` with
  `when = { value_bytes = 1024 }` that sets `pir.kappa` next to `adapter.expr`; every other recipe stays at κ = 9, with
  `chalamet-layout-f` and `ibff-hom-f` at −246.2 / −244.2, `kpir-kvs-f` at d = 3 −244.6 / −242.6, `ibff-f` at d = 3
  −743.9 / −742.0 (each fails at κ = 10: −7.3 to −3.8 and −37.6 / −35.6), and all SimplePIR recipes (κ = 10 gives
  −22.6 to 0.0 on them). `ibff-f` at d = 4 would admit κ = 10 (−56.1 / −54.2), but the run is d = 3 only, so one κ = 9 serves
  the recipe. Paper note for
  the author: the old Appendix C claim "κ = 10 fails at all four LanePIR configurations" no longer holds for the Frodo
  shapes under centered cells (ρ = 255 000: −59.75 at ω = 940 and −57.78 at ω = 3672); the S shapes still fail at 10.
  Supersedes the "κ is 9 everywhere" line of the AWS run (D111, D114, D116 keep their own κ-9 statements for the
  recipes that stay at 9).
- **D119 (U, 2026-10-11) — `delta_target = -40` on every recipe of the AWS run.** The 13 recipes `ibff-s`, `ibff-f`,
  `ibff-hom-f`, `kpir-kvs-s`, `kpir-kvs-f`, `kpir-hash-s`, `kpir-hash-f`, `risepir-s`, `risepir-f`,
  `chalamet-layout-f`, `kpir-index-s`, `lanepir-s` and `lanepir-f` set it. Supersedes D69's "only `lanepir-*` sets −40"
  for them. Reason: the bench refuses any measured row that misses the paper's δ ≤ 2^-40. With D118's κ every variant
  totals at most −51 (the weakest is `kpir-hash-f@256` at −55.6, from the adapter term −57.4).
  *Note 2026-11-12: the archived CSV gives −55.673 for the weakest total, which prints as −55.7 (the figure above, −55.6, is truncated).*

## Part 8 — Review-round rulings (2026-11-12)

Rulings of the lead for the fix round that followed the review of commit `d431734`. They record how the round treats
what the paper run published; nothing here changes a published output.

- **D120 (L, 2026-11-12) — Published outputs are frozen for the round.** The wire formats, the `Public` encodings,
  the hash domains and labels, the derived-seed values, the pinned digests and known answers, the recipe hashes and the
  archived run `results/aws-20261011` (tag `aws-run-1`) do not change. A fix that would move one of them is wrong or
  out of bounds and is recorded as blocked or deferred. Timing-only improvements are allowed when every output stays
  byte-identical.
- **D121 (L, 2026-11-12) — `place_s` and the phase names keep their published meaning.** The setup phases `fit`,
  `place`, `solve` and `peel`, and the CSV column `place_s`, mean what the paper run measured: the duplicate-key pass
  stays outside the phases, and no phase is renamed, because the bench and the report key on the names.
- **D122 (L, 2026-11-12) — `LanePlacement::encode` reuses the placement of the fit.** The fit already places every key
  at the chosen `rho`, so `encode` keeps that placement instead of placing every key a second time. This is a timing
  change only: the output is byte-identical, which `crates/compose/compose/tests/lane_encode_pin.rs` pins. A LanePIR
  setup measured on this code is therefore shorter than the archived run (the replayed placement took about 37 s of 145 s
  at 256 B there); the archived numbers stay the paper's, and the setup columns of `docs/paper-numbers.md` keep
  describing the archived run.
- **D123 (L, 2026-11-12) — `[profile] name = "fast"` and file workloads are refused.** A recipe with
  `store.workload = { file = ... }` is rejected at parse time, and a recipe with `profile.name = "fast"` is refused by
  the zoo with `Unsupported`, because no bench or CLI path implements either: the first would measure the synthetic
  store under a file name, the second would label a reference run as `fast`. They can be wired in a later change.
- **D124 (L, 2026-11-12) — Recipe hashes are frozen by a test; unread sweep fields stay.** The hash of every shipped
  recipe is pinned (`shipped_recipe_hashes_are_frozen`, `crates/tools/recipe/tests/frozen_hashes.txt`), so editing a field
  changes the hash and fails the test. Sweep fields and `[checks]` entries that
  no code reads are kept, stay part of the hash and are documented as informational.
- **D125 (L, 2026-11-12) — The report is re-baselined on the final paper; the dagger rule is retired.** The paper
  contract of `docs/paper-numbers.md` follows the final paper (Tables II to V, one session of one machine type, only the
  framework's own implementations). `keyword-pir-bench report` reproduces those tables from `results/aws-20261011` with
  `--verify`; it takes one `--setup-from` per setup directory and `--paper FILE` to compare the contract with the paper
  on disk. The Table III rule of D70 and D94 (4) (an authors'-code number printed with a dagger instead of the native
  number) and the Σ_hom dagger no longer exist. `drift` stays an optional cross-check of the native rows against the
  authors' code at the native configurations (RisePIR (2, 4), KPIR-index at its own κ).
- **D126 (L, 2026-11-12) — Reserved hash domains are debug-asserted.** The labels in `keyword_pir_hash::RESERVED_DOMAINS`
  belong to the hash crate's own functions. `Xof::new` rejects them with a `debug_assert!` (a release build does not
  check), and the crate's own functions call `Xof::new_reserved`. The derived values do not change.
- **D127 (L, 2026-11-12) — The Gaussian error sampler is documented as not constant time.** The ternary sampler of
  both flavors is branch-free on the drawn value; the discrete Gaussian of SimplePIR indexes a weight table by the
  candidate and branches on acceptance. A constant-time sampler would change the RNG stream and so every pinned known
  answer, so the sampler stays and its documentation (rustdoc, the LWE README, `SECURITY.md`) says so.
- **D128 (L, 2026-11-12) — The archived AWS run is tracked in the repository.** `results/aws-20261011` is committed
  as measured, except Criterion's own cache, with a `SHA256SUMS` over every file and a `summary.md` that
  `scripts/archive-run.sh` writes and checks. The CSVs are never edited or regenerated; the paper's tables are
  reproduced from them by `report --verify`. The ignore rule for `results/` has an exception for this directory only.

## Part 9 — Review-round rulings, second list (2026-11-12 to 2026-11-13)

Rulings of the lead for the same fix round (Part 8). Like Part 8, they record what the round does with what the paper
run published; no published output changes. D129 to D134 record rulings given while the fixes were made; D135 and D136
record rules that the round's code states, and D137 lists what the round leaves undone.

- **D129 (L, 2026-11-12) — The CSV schema v1 is frozen; further run facts go to the `run.json` sidecar.** The five
  bench CSVs keep their columns, their order and their meaning (`schema` 1, D120). A fact that the review asked to
  record next to a row (the kernel's rows per pass, the per-trial `other_s`, the thread-check verdict, the CPU
  affinity and governor, the build profile, a run's commit and time) is written to the `runs` list of
  `<results-dir>/run.json` (`keyword-pir/run/v1`), one record per run, and never to a new CSV column. The paper's
  "work" column has no CSV column either: it is `answer_runs * rho * omega`, derived from the existing columns by
  the report and by `CostReport::work_elements` (issue #121).
- **D130 (L, 2026-11-12) — What `db_digest` and `hint_digest` mean.** `db_digest` is the digest of one untimed encode
  of the relaxed database for (config, store, seed), written into every row of a run; it is equal across the rows of one
  run by construction. `hint_digest` is computed per trial from that trial's own public parameters (which contain the
  hint `A * DB~`), so it is the determinism check of the timed trials (`SETUP-DET`). The cost of the untimed encode
  stays outside every phase (D121).
- **D131 (L, 2026-11-13) — The Sigma_hom `Agg` probe keeps recomputing its inputs.** The probe that times `Agg`
  (`AggProbe`, `agg_mean_ns`) builds each input with `d` untimed `answer_partial` calls and times only `aggregate`. Reusing
  cloned partials would shorten the untimed part of a run, but a measurement at small scale gave about half the time
  for `Agg` (the inputs are no longer cold in the cache), so it would change a published number (`HOM-AGG`, "Agg takes
  only 0.80 us"). The probe is therefore unchanged, and issue #83 stays open for the author: a cheaper probe needs a new
  decision, and its column would be a different, lower quantity than the paper's.
- **D132 (L, 2026-11-13) — `Error::Build` keeps its D54 shape.** `Build { what: &'static str, attempts }` does not
  carry the target and the last `rho` of a failed fit: D54 fixes the variant set, and compose reseeds on
  `kind() == Build`. The numbers stay in `FitError`'s own `Display`, and `Build.attempts` carries the candidates tried.
  Issue #118 is resolved by this ruling, not by a new variant.
- **D133 (L, 2026-11-13) — The anonymised snapshot is an export script; the repository is not rewritten.** The
  double-blind copy for review is produced by `scripts/anonymize.sh` from `git archive HEAD` (rewrite rules and a gate
  that rejects names, hosts and account identifiers) and the history of this repository is kept as it is. The script and
  its section of `REPRODUCIBILITY.md` are dropped from the snapshot.
- **D134 (L, 2026-11-13) — CI tiers.** The Small conformance tier runs weekly (Monday 03:41 UTC) and on manual dispatch;
  the Heavy tier runs on manual dispatch only (D108); there is no macOS job, so bash 3.2 compatibility of the scripts is
  not run in CI (`CLAUDE.md` section 11). Every CI command uses `--locked`.
- **D135 (L, 2026-11-13) — The unit rule of `Limits`; `FingerprintBits`.** `Limits::check` takes `u32` words and
  `Limits::check_u16` takes a count of `u16` elements and converts it, two per word, rounded up; a site that allocates
  several buffers sums them in words and checks once, so the ceiling bounds what is live together.
  The fingerprint width `f` is validated once, where
  it enters (an adapter's constructor, the payload codec), as a `FingerprintBits`; the checked hash functions stay as
  thin wrappers over the infallible entry points, with the same draws and the same values.
- **D136 (L, 2026-11-13) — The any-lane proposition is labelled `Prop. 5`.** The final paper numbers it Proposition 5
  (`prop:anylane`; Proposition 4 is `prop:rect`), so `Basis::Proven("Prop. 5")` is the label the bounds carry. The
  previous label `Prop. 4` appears in no archived output; the claim page `docs/math/prop-anylane.md` records the change.
  The claim `prop:rect` has a row, a page and an exhaustive tiny-shape test (`crates/core/core/tests/prop_rect.rs`).
- **D137 (L, 2026-11-13) — Deferred and cut items of v1, recorded.** Not done, and not hidden by a test or a doc: the D96
  `map_bytes(pp)` hook (a built linear plan derives `seed_bytes` from the modelled `map_bytes`); `plan_matches_build` for
  `HashBins` and `Mphf` (skipped); mutation testing of the testkit's controls; the manual parity A/B and the
  kernel-overhead gates of the measurement contract; a recorded run of the Heavy conformance tier (the CI job is manual
  only, D134); the `estimate` options `--sweep`, `--relative`, `--fit` and `--format tex` and the model estimates (F3);
  a file `docs/ai-disclosure.md` (the paper's acknowledgment carries the AI-use disclosure, and this repository has none).
  Each is a separate issue where one was filed, and none changes a published output.

- **D138 (L, 2026-11-16) — Derived-seed labels are named constants.** The labels the reductions share are the constants
  of `keyword_pir_core::seed::labels` (`ADAPTER`, `PIR`, `PART`) and of `compose::laneplace`; every other label is a
  constant of its crate (`MATRIX_SEED_LABEL`, the adapters', `keyword_pir_zoo::workload::VALUES_LABEL`,
  `keyword_pir_bench::instance::RNG_LABEL`). Their values are protocol constants and never change: they enter the derived
  seeds, hence every pin, golden and recipe-independent KAT. D12 stands: the registry of labels is open (a plugin names its
  own), and no test checks that two crates never choose the same label.
- **D139 (L, 2026-11-16) — The second bound form is typed at the PIR trait and mapped by name at `PirBounds`.**
  `AdditivePir::plan_sum_alt` and `log2_correctness_sum_alt` return `(BoundLabel, Log2Prob)`, so a PIR cannot report a form
  that has no label. `BoundForm.label` of a `PirBounds` stays a name (it also carries `bernstein` and `gaussian`, the two
  paper forms) and `compose_bounds` maps it with `BoundLabel::from_name`, refusing a name that denotes no label with
  `Error::Invariant`, never relabelling it. Every shipped value, `describe()` string and CSV value is unchanged.
- **D140 (L, 2026-11-16) — Proptest blocks use a fixed seed.** Every `proptest!` block outside the verbatim files of a
  `ported.lock` sets `rng_algorithm: ChaCha`, `rng_seed: Fixed(..)` and `failure_persistence: None` (a per-file `fixed(cases)`),
  so a CI run draws the same cases as a local run and a failure reproduces. The seed is changed only on purpose, like every
  statistical-test seed (`CLAUDE.md` section 7). The verbatim files `lwe/src/kernel/matvec.rs` and `ribbon/src/word.rs` keep
  the library default.
- **D141 (L, 2026-11-16) — `run.json` carries a `runs` list; two more `non_contract` reasons.** Schema-v1 CSVs record
  nothing new (D129); the sidecar `run.json` gains `runs`, one record per run (variant, table, hash, scale, `contract`,
  `non_contract`, provenance, the thread verdict, the build facts, and for an LWE answer run `kernel_rows_per_pass` and
  `kernel_omega`). Two values join the `non_contract` column next to `threads`, `dev` and `fast`: `build` (a binary not
  built as the measurement contract says: `RUSTFLAGS` or `CARGO_PROFILE_*` outside the lint flags) and
  `no-security-claim` (an LWE parameter set whose PIR states no security claim, for a row that is not `insecure`). A paper
  build and a paper recipe carry neither.
- **D142 (L, 2026-11-16) — Lints.** The workspace lint table holds the curated set listed in `CONTRIBUTING.md` section
  "Lints" (not the whole `clippy::pedantic` group) and `missing_debug_implementations`. A public type that holds a secret has
  a redacting `Debug`. An `#[allow(clippy::..)]` stays only for a lint of the set (or of the default groups), with a one-line
  reason, or at file level in a verbatim port.
- **D143 (L, 2026-11-16) — The per-PR CI check runs the all-features tests only.** The default-feature test run moves to the
  weekly Small job (D134); the default-feature clippy run stays per PR. Tests whose assertion is statistical or scale-driven
  take their expensive configuration from the Small tier (`Tier::pick`) and keep a small instance in the default tier.
- **D144 (U, L, 2026-11-17) — Client-keyed index PIRs: a one-time key upload.** RLWE PIRs (Spiral, Respire, YPIR) need
  client-specific evaluation keys. The author chose the papers' model: the client draws its secret key in `setup` from
  `rng` and uploads its evaluation keys once; they live in `DB~` (setup simulates the interactive protocol) and never in
  `Public`, which stays a pure function of `(config, db, seed)`. A PIR declares this with `Caps::CLIENT_KEYS`;
  `Sizes.upload` is the one-time upload in bytes (0 otherwise; reported in run.json and the CLI, not in the frozen CSV
  schema v1). The laws S1 and S2 get keyed variants: `Public` is compared across setup rngs as before; answers are
  compared across two setups with the same client rng; two setups with the same rng and query rng give one query, another
  setup rng gives another query (keys come from the rng, never from the seed). The alternative, a fresh key sent inside
  every query, was rejected: it makes Spiral and Respire queries megabytes each, multiplied by the probes of a keyword
  query. Σ_hom on a keyed PIR needs one key shared by the `d` partitions (`setup_group`, still deferred), so keyed PIRs
  declare no `AdditivePir` until then. The keyed client-secret law also applies to `STATEFUL_CLIENT` PIRs, which draw
  their client secrets in setup (RMS24), whether or not they upload anything; `setup_is_pure` stays keyed only for
  `CLIENT_KEYS`, because `DB~` of a PIR without an upload is client-independent.
- **D145 (U, L, 2026-11-17) — The 128-bit yardstick: the full lattice estimator.** "128-bit security" for a lattice PIR means:
  the minimum over all attacks of malb/lattice-estimator (commit 7d59f86, default cost model MATZOV) is at least 128; the
  lead's margin rule chooses parameters giving at least 128.5. Core-SVP (0.292 beta) is recorded next to it but is not the
  gate. The record and the script are in `docs/security/`. FrodoPIR n = 1566 (154.5) and SimplePIR n = 1275 (153.1) pass;
  DoublePIR moves from the paper's n = 1024 (121.5) to 1088 (129.4); Respire's error widths move to std 4.5 (ring 1, 128.8)
  and 110 (ring 2 at D2 = 512, 129.7); Spiral moves to ring d = 4096 (244.8; at d = 2048 the shipped set gives 118.3 and the
  paper's Gaussian secret 124.9). A `PirInfo.security` claim of 128 is made only for parameters recorded there.

*Notes 2026-11-13 on earlier entries (their text is not rewritten):*

- **D30:** "Only Prop. 4 is proven in the paper" now reads Proposition 5 (`prop:anylane`) in the final paper, see D136.
- **D83:** the sentence "`zoo`, `bench` and the facade depend on `bins` and `mphf`" holds for the zoo and the facade only;
  `bench` reaches both through the zoo and no longer lists them (the unused-dependency check, `cargo machete`).
- **Part 3:** "See `14-future-extensions.md`" names a design-phase document that is not in this repository; the list of
  deferred items above it is what binds.

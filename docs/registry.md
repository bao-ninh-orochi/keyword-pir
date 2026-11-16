# The registry (`keyword-pir-registry`)

Data model and logic of the catalogue. The registry knows no concrete plugin; the v1
`register` wrappers live in `keyword-pir-catalogue`, and the tests here register `MockPir` and
the testkit toys.

## Entries and the aggregator

`EntryMeta`, `PirEntry` (with `plan`, `build: Option<..>`, `serves: ShapeSupport`), `AdapterEntry`
(shape `Probe | Linear | LaneStructure`, `AdapterCaps`, `DecodeKind`, `ExpansionInfo`, `PpRClass`,
`ProbeRule`, `TauRule`), `CompilerEntry` with `CompilerSig` (`out = (in & preserves) | provides`),
`ConstructionEntry` (`standard_constructions()` gives the four), `ParamSpec`/`ParamMap`, `Maturity`.
`Registry` is an explicit list: `register_pir | adapter | compiler | construction | zoo`, lookups by id,
duplicate ids are rejected (adapters and compilers share one namespace because an expression names
either). `NeedsMap` is metadata only.

## Flags cannot lie (D33)

`declare_index_pir!`, `declare_adapter!` and `declare_compiler!` each expand to `pub mod <module>` with
`entry()` and `register()`, and:

1. **Layer 1, compile time.** One bound check per declared capability at the concrete `ty:`
   (compiler: on the witness pairs). An over-claim does not compile.
2. **Layer 2, test.** The autoref probe (`probe` module; spike in
   `crates/tools/erased/tests/spike_autoref.rs`) is expanded at the concrete type and compared with the
   declaration (`check::*`), so an under-claim fails `declared_caps_equal_probed_caps`. For compilers the
   functor rule is checked on every witness pair. Generated tests also check `info().caps` and that
   `build` produces an object with the declared capabilities.
3. **Layer 3, behaviour.** `conformance: [index_pir_conformance as suite, ..]` calls the named testkit
   macros at the declaration site (the registry does not depend on the testkit). The generated test
   `conformance_covers_declared_caps` asks that every declared capability has its suite in that list
   (`sum_decode_conformance` for `SumDecode`, `additive_conformance` for `Additive`, ...), or is named in
   `covered_elsewhere: [SumDecode => "where it runs"]`. For an adapter, `build_matches_declared` also checks
   the `ProbeRule` against the built adapter's `probes()` and the `DecodeKind` against its flags. An unknown
   capability name is a `compile_error!` that lists the valid names.
4. Layer 4 (`matrix_agrees_with_erased_build`) belongs to the catalogue.

## Matrix and why-not

`Registry::resolve` folds an `AdapterExpr` through the compilers over the leaf's facts at a reference
`m`. `Registry::evaluate(construction, pir, expr, m)` returns a `Verdict`: `ok` (a zoo recipe exists),
`ok*`, `cond(code)` or `no(code)`. Codes: `E-PARTITE-NEEDED`, `E-LINEAR-NEEDED`, `E-PROBE-NEEDED`,
`E-ADDITIVE-NEEDED`, `E-MERGE-PICK`, `E-MERGE-COEF`, `E-ALIGN` (its text is
`keyword_pir_core::MISALIGNED_TEXT`), `E-TAU`, `E-SUMDECODE`, `E-SHAPE`, `E-UNSERVABLE`.
`Registry::why_not` lists valid single-slot edits (another chain around the root, another root under the
chain, another construction, another PIR) ranked by edit distance, then cost. A compiler is proposed without
parameters (the evaluation fills the defaults); one with a required parameter (`wholerows{shape}`,
`hashlane{lanes}`) is proposed once per value of `ParamSpec::suggest`, and is never proposed when the spec has
none. `Registry::why_not_with` applies a function to every adapter candidate first; the catalogue's
`matrix::why_not` (what the command line calls) passes the one that writes `auto` out for the PIR's flavor, so
a suggestion that equals a zoo triple is spelled like it and shows `ok (recipe)`: `wholerows{shape=kpir,slack=1}`
for `kpir-index-s`, `anylane{eta=4,l0=4,rho=target_load(..)}` for `lanepir-f`.

## Lane twins (D99)

One expression id can name two entries. `AdapterEntry::lane_twin` names the entry used when the leaf sits
directly under a compiler whose input shape is `LaneStructure` (`anylane`, `hashlane`, `firstfit`,
`single`): `ribbon` (probe-shaped) resolves to `ribbon-lane` there, and stays `ribbon` everywhere else.
The canonical spelling is always `ribbon{..}`; the registry API (a programmatic `AdapterExpr`) may name
`ribbon-lane` explicitly, but the text grammar of recipes and the command line has no `ribbon-lane`
(`anylane(ribbon-lane{..})` is "unknown adapter or compiler id"). An adapter without
a twin (`bff`) under such a compiler is `no E-UNSERVABLE` with the text "has no lane twin". This is data
on the entry, not a case in the resolver.

# NOTICE: keyword-pir-bench

Files ported from other repositories (Apache-2.0, same author). Each file starts with a `PORTED-FROM` header whose
`Changed:` paragraph lists the edits; `ported.lock` records the source commit and the body hash. No file is
verbatim: every one is adapted (D81).

`src/workload.rs` re-exports the synthetic workload, which moved to `keyword-pir-zoo` (shared with the CLI).

Source: LanePIR `crates/lanepir-bench` @ 13b6a5a4cc3f17970893baf998638be9bd0509ad. The memory model of
`src/analytic.rs` follows `interleaved-bff-pir/crates/ibff-bench/src/analytic.rs` @ 7e440a7 (the formulas only; no
code is copied, so it carries no header).

| File | Source (`lanepir-bench/`) | Changes |
|---|---|---|
| `src/measure.rs` | `src/measure.rs` | `criterion_contract` returns `Measured` with a `ContractToken` that only this module can mint (D37) and the non-contract reasons; warning threshold 2 percent; `measure_sequential` and the qps statistics dropped |
| `src/csv.rs` | `src/csv.rs` | header from the recipe crate's schema (16 provenance columns), `RowBuilder` by column name, comma mapping of D81 (1), `PaperSink` gated by the proof |
| `src/env.rs` | `src/env.rs` | `KWPIR_*`, sidecar provenance fields, constructible from a fixed lookup |
| `src/guard.rs` | `src/guard.rs` | 90 percent of RAM as the memory ceiling (`docs/bench.md`); the bounded grace period of `assert_single_threaded` (`settle_thread_count`, D109); `CpuWatch` (CPU time against wall time of the timed regions) and `MachineState` (affinity, governor) |
| `src/fmt.rs` | `src/fmt.rs` | the D40 corrections (one-decimal times, integer map) and the thin space; placement formatters dropped |
| `src/error.rs` | `src/error.rs` | recipe, pin, size and contract variants; exit code 3 for pin drift |
| `src/cli.rs` | `src/cli.rs` | `--recipe <variant>`, scale flags, subcommands of the one binary |
| `src/instance.rs` | `src/instance.rs` | the pool/self-check flow as a `KeywordVisitor` over any typed arm; setup, probe and params visitors |
| `src/expand.rs` | `src/placement_study/{lanes_study,engine,csv_rows}.rs` | runs `core::lane::Placer` over `RibbonLanes<W>`; rows by column name |
| `src/appb.rs` | `src/bff_alignment.rs` | only the count of keys whose probes share a lane (and a row) is kept |

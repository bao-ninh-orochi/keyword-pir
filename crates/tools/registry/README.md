# keyword-pir-registry

The catalogue's data model and logic: entry types, the explicit `Registry` aggregator, the `declare_*!` macros
that keep capability flags honest (a flag that the typed instantiation does not have fails a generated test), the
compatibility matrix with its stable codes (`E-ALIGN`, `E-LINEAR-NEEDED`, ...) and the `why_not` suggestions.

The registry knows no concrete plugin. The v1 `register` wrappers live in `keyword-pir-catalogue`; the tests here
register `MockPir` and the testkit toys. `register_zoo` adds the triples of the recipes and rejects an unknown
PIR, an empty expression and a duplicate triple like every other `register_*`.

See `docs/registry.md`. Provenance: `NOTICE.md`, `ported.lock`.

# keyword-pir-erased

The erased layer: run-time composition of index PIRs and adapters that the typed core cannot express because the
combination is only known at run time (the CLI, `assemble`, the matrix test).

- `DynPir`: one erased PIR that implements `IndexPir`, `AdditivePir` and `LinearAnswerPir`.
- `Msg` and `DynPublic`: erased wire values. A `Public` is decoded, validated and cached once at the boundary;
  `bind` checks a raw public against its owner and `BoundPublic` cannot be built outside the crate.
- `DynAdapter` and the checked newtypes (`DynPartite`, `DynMergeable`, ...) with `try_new`, plus `DynLinearAdapter`
  and `DynLaneStructure`.
- `ErasedKeywordPir`, `Erase` and `EraseBound`: the keyword-level object. A scheme assembled from erased parts
  uses `EraseBound` so the nested publics are bound with their owners.

The typed path stays the one that is timed: rows with `path = dyn` never enter paper tables. See
`docs/erased.md`. Provenance: `NOTICE.md`, `ported.lock`.

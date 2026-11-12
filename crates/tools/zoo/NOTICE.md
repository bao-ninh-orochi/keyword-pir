# NOTICE: keyword-pir-zoo

Files ported from other repositories (Apache-2.0, same author). Each file starts with a `PORTED-FROM` header whose
`Changed:` paragraph lists the edits; `ported.lock` records the source commit and the body hash.

| File | Source | Changes |
|---|---|---|
| `src/workload.rs` | LanePIR `crates/lanepir-bench/src/workload.rs` @ 13b6a5a4cc3f17970893baf998638be9bd0509ad | implements `KvSource`; values from SHAKE128 (D77) instead of a ChaCha20 stream; moved here from the bench so the CLI builds the same store |

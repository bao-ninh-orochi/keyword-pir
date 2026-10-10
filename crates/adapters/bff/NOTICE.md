# NOTICE: keyword-pir-bff

Files ported from other repositories (Apache-2.0, same author). Each file
starts with a `PORTED-FROM` header listing its edits; `ported.lock` records the
source commit and the body hash.

| File | Source | Commit | Changes |
|---|---|---|---|
| `src/error.rs` | LanePIR `crates/lanepir-bff/src/error.rs` | 13b6a5a4cc3f17970893baf998638be9bd0509ad | private-style Copy `BffError`, `From<BffError> for Error` (D9); codec-owned variants removed |
| `src/geometry.rs` | LanePIR `crates/lanepir-bff/src/geometry.rs` | 13b6a5a4cc3f17970893baf998638be9bd0509ad | `for_keys` takes `u64`; `from_parts` validates public geometry values; formulas unchanged |
| `src/positions.rs` | LanePIR `crates/lanepir-bff/src/positions.rs` | 13b6a5a4cc3f17970893baf998638be9bd0509ad | open XOF label `bff/positions` (D77); known-answer test added |
| `src/peel.rs` | LanePIR `crates/lanepir-bff/src/build.rs` | 13b6a5a4cc3f17970893baf998638be9bd0509ad | `u16` cells with wrapping arithmetic; one attempt per call; keys from a `KvSource` |
| `src/adapter.rs` | LanePIR `crates/lanepir-keyword/src/rdb/bff.rs` | 13b6a5a4cc3f17970893baf998638be9bd0509ad | glue becomes `Adapter`/`Windowed`/`SumDecode`/`Mergeable`; only the record construction follows the source |
| `tests/geometry_pins.rs` | LanePIR `crates/lanepir-bff/tests/bff.rs` | 13b6a5a4cc3f17970893baf998638be9bd0509ad | geometry table, expansion and positions checks against the u64 API |

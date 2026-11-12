# NOTICE: keyword-pir-ribbon

Files ported from other repositories (Apache-2.0, same author). Each file
starts with a `PORTED-FROM` header listing its edits; `ported.lock` records the
source commit and the body hash.

| File | Source | Commit | Changes |
|---|---|---|---|
| `src/word.rs` | LanePIR `crates/lanepir-ribbon/src/word.rs` | 13b6a5a4cc3f17970893baf998638be9bd0509ad | verbatim; stale LanePIR section and file names in its docs are noted in its header (the body hash is locked) |
| `src/band.rs` | LanePIR `crates/lanepir-ribbon/src/band.rs` | 13b6a5a4cc3f17970893baf998638be9bd0509ad | adds `Band::from_hash`, the infallible constructor of the band hash (with the trivial band as its total fallback for an unsupported width) |
| `src/error.rs` | LanePIR `crates/lanepir-ribbon/src/error.rs` | 13b6a5a4cc3f17970893baf998638be9bd0509ad | placer variants, `PlaintextBitsOutOfRange` and the unused `Invariant` removed; `RowShapeMismatch` added; `From<RibbonError> for Error` |
| `src/lane.rs` | LanePIR `crates/lanepir-ribbon/src/lane.rs` | 13b6a5a4cc3f17970893baf998638be9bd0509ad | elimination state only (D80 (4)); infallible `try_insert` returning core's `Insertion` |
| `src/solve.rs` | LanePIR `crates/lanepir-ribbon/src/solve.rs` | 13b6a5a4cc3f17970893baf998638be9bd0509ad | `LaneRecords` from core with `kappa` from `space()`; `FreeRows` stream trait (D60); pivot-only dependence pre-check |
| `tests/lanes.rs` | LanePIR `crates/lanepir-ribbon/tests/lanes.rs` | 13b6a5a4cc3f17970893baf998638be9bd0509ad | oracle walk checks on the stateless lane |
| `tests/lem_lift.rs` | LanePIR `crates/lanepir-ribbon/tests/lemma_3.rs` | 13b6a5a4cc3f17970893baf998638be9bd0509ad | sampled solver checks re-based on the core placer; exhaustive `rho <= 4` part added (D80 (7)) |
| `tests/placer_ribbon.rs` | LanePIR `crates/lanepir-ribbon/tests/placement.rs` | 13b6a5a4cc3f17970893baf998638be9bd0509ad | `setup_never_fails_any_lane_*` and the fit check on `RibbonLanes` through core's placer |

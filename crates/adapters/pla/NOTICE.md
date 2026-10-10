# NOTICE: keyword-pir-pla

Files ported from other repositories (MIT OR Apache-2.0, same author). Each file
starts with a `PORTED-FROM` header listing its edits; `ported.lock` records the
source commit and the body hash.

| File | Source | Commit | Changes |
|---|---|---|---|
| `src/map.rs` | KPIR-index `crates/kpir-index/src/pla.rs` | a448323c29a024061c070f339391bae45f759915 | f64 geometry kept; `build` returns `Result`; `Segment` has a 24-byte `Wire` form; `from_parts` added; the final clamp of `extract` cannot panic on a corrupt `n`; tests on ChaCha20 plus wire checks |

The sorted-encode idea (array position `g` holds the payload of the g-th sorted
key) follows `scheme.rs::encode_db` of the same commit; the code is new (the
baseline's bit packing is the `PayloadCodec` stream here).

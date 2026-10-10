# NOTICE: keyword-pir-scf

Files ported from other repositories (Apache-2.0, same author). Each file
starts with a `PORTED-FROM` header listing its edits; `ported.lock` records the
source commit and the body hash.

| File | Source | Commit | Changes |
|---|---|---|---|
| `src/hash.rs` | RisePIR `crates/segmented-cuckoo/src/hash.rs` | fcfb2b540c1cfa92c2de5ec818db3aa9fc817395 | segmented d-ary slice only, generalised to arity 2 to 8 (four extra multipliers); `hash_and_i1` (xxh3_128) replaced by seeded SHAKE128 under `scf/positions` and `scf/fingerprint`; candidates in segment-local `u32` coordinates |
| `src/sizing.rs` | RisePIR `crates/segmented-cuckoo/src/filter.rs` and `util.rs` | fcfb2b540c1cfa92c2de5ec818db3aa9fc817395 | `MAX_KICKS_DEFAULT`, `MAX_LOAD_FACTOR`, `target_load_factor`, `next_power_of_2`; `Pow2AtMostLoad` is new (D79) |

`src/table.rs` (insertion, kicks, rollback) is rewritten after
`CuckooKVStore::insert` in `store.rs` of the same commit; it shares no code with
it (seeded generator, payload-in-slot layout, swap-replay rollback), so it has no
header. The delete, update and mutation-log paths of the source are not ported.

# Adapter `scf` (crate `keyword-pir-scf`)

The d-ary segmented cuckoo filter in RisePIR's layout. The array has `arity` segments of `segment` buckets, a bucket
is `bucket` slots of `w` cells, and a key has one candidate bucket per segment, so the adapter is natively
d-partite. A key sits in one of its candidate buckets, stored as `fp(k) || v(k)`; an empty slot is all zero.

## Expression and parameters

```
scf{arity=<2..8>,bucket=<1..4>,sizing=<rule>,f=<bits>[,grow=<bool>]}
```

| Parameter | Meaning | Range |
|---|---|---|
| `arity` | candidate buckets per key, `d` (one per segment) | 2 to 8 (default 4) |
| `bucket` | slots per bucket | 1 to 4 (default 1) |
| `sizing` | `pow2_load(l)`: the smallest power-of-two segment with load at most `l`; or `from_num_items` | required (D45, D66) |
| `f` | fingerprint bits, in `[1, 2^f - 1]` | `1..=64` |
| `grow` | after 16 failed reseeds double the segment, at most 3 times (opt in) | `false` |

There is **no default** for `sizing`: `pow2_load(0.96)` gives `e = 1.0486` at `m = 10^6` (arity 2, bucket 4, the
CANS configuration, D110) and `from_num_items` gives 2.10.

## Layout

- Part `j` is segment `j` (`segment` cells, a cell is a bucket of `bucket * w` elements); `geometry(pp)` has
  `arity` parts. Hashing is seeded SHAKE128 (`scf/positions`, `scf/fingerprint`) plus RisePIR's partial-key XOR
  chain, so any candidate and the fingerprint give all others.
- `Public` (64 bytes): codec, arity, bucket, segment and the derived public seed. `locate` and `decode` re-check it.
- Encode: insertion in key order, at most 500 kicks, exact rollback of a failed insertion, up to 16 reseeding
  attempts (`EncodeReport::attempts`), then `Error::Build`. The kick walk draws from a ChaCha20 stream seeded by
  `ctx.seed().derive("scf/kick")`, so a build is a pure function of the store and the seed. Duplicate keys are
  `InvalidParams`; the table size is checked against the allocation limit before allocating.

## Capabilities

`Adapter`, `Partite` and `PickDecode` (`candidate_slots = arity * bucket`). Not windowed.

## Bounds

| Term | Value | Basis |
|---|---|---|
| `delta_R` | `(d b - 1)(2^f + 2) / 4^f` | `Derived` |
| `xi_R` | `d b (2^f + 2) / 4^f` | `Derived` |

with `d = arity`, `b = bucket`: about `d b / 2^f`, the collision probability of fingerprints uniform on
`[1, 2^f - 1]` with 0 folded onto 1.

## Plan (no build)

`parts = [segment; arity]`, `d = arity`, `expansion = arity * segment * bucket / m` from the sizing rule,
`seed_bytes = 64`, `map_bytes = 0`, `PlanBasis::Model`. With `grow = true` the plan keeps the base sizing.

## Compositions

`scf{..}` on the generic and partite shapes (`risepir-f`, `risepir-s`). Not under `Sigma_hom` (`E-MERGE-PICK`: a pick
decode cannot be merged), a lane placement or a linear reduction.

# keyword-pir-scf

The d-ary segmented cuckoo filter adapter `Scf` (RisePIR's layout). It is natively
d-partite (`Partite`) and decodes by picking (`PickDecode`).

```text
scf{arity=2,bucket=4,sizing=pow2_load(0.96),f=64}
```

- **Layout.** `arity` segments of `segment` buckets; a bucket is `bucket` slots of
  `w` cells (`w` from the `PayloadCodec`); the PIR cell is the bucket. Part `j` is
  segment `j`, the `d = arity` probes are the key's candidate buckets. An empty slot
  is all zero, so fingerprints are in `[1, 2^f - 1]`.
- **Sizing has no default** (D66): `SegmentRule::Pow2AtMostLoad(l)` is the smallest
  power-of-two segment with load at most `l` (2 x 2^17 buckets of 4 slots = 2^20 slots,
  expansion 1.0486 at m = 10^6, arity 2, bucket 4, l = 0.96, the CANS configuration, D110); `FromNumItems` is RisePIR's conservative rule
  (expansion 2.10 at the same point).
- **Hashing.** Seeded SHAKE128 (`scf/positions`, `scf/fingerprint`) plus RisePIR's
  partial-key XOR chain, so any candidate and the fingerprint give all others.
- **Encode.** Insertion in key order, at most 500 kicks, exact rollback of a failed
  insertion, up to 16 reseeding attempts (`EncodeReport::attempts`), then
  `Error::Build`. The kick walk draws from a ChaCha20 stream seeded by
  `ctx.seed().derive("scf/kick")`, so a build is a pure function of (store, seed).
  Duplicate keys are rejected with `InvalidParams`.
- **Public** (64 bytes): codec, arity, bucket, segment, the derived public seed. It is
  re-checked in `locate` and `decode`; a corrupt or mismatched one gives probes the PIR
  rejects, or `None`, never a panic.
- **Bounds.** `xi_R <= d b (2^f + 2) / 4^f`, `delta_R <= (d b - 1)(2^f + 2) / 4^f`
  (about `d b / 2^f`; the exact collision probability of fingerprints that are uniform
  on `[1, 2^f - 1]` with 0 folded onto 1), `Basis::Derived`.

Not ported: the delete, update and mutation-log paths of the source. Provenance:
`NOTICE.md`, `ported.lock`.

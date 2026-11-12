# Adapter `bff` (crate `keyword-pir-bff`)

The binary fuse filter of Graf and Lemire. A key has `d = arity` positions in `d` consecutive segments of one
array; the cells at the positions sum to `fp(k) || v(k)` modulo `2^kappa`, every coefficient 1.

## Expression and parameters

```
bff{arity=<3|4>,f=<bits>}
```

| Parameter | Meaning | Range |
|---|---|---|
| `arity` | probes per key, `d` | 3 or 4 |
| `f` | fingerprint bits | `1..=64` |

`Bff::new(arity, f)` returns `InvalidParams` outside the ranges. The array size is a function of `m` (no
parameter): `segment_len = 2^floor(log_3.33 m + 2.25)` (arity 3) or `2^floor(log_2.91 m - 0.5)` (arity 4), at most
`2^18`, and a size factor `max(1.125, 0.875 + 0.25 ln(10^6) / ln m)` (arity 3) or
`max(1.075, 0.77 + 0.305 ln(6 * 10^5) / ln m)` (arity 4).

## Layout

- One array of `(segment_count + arity - 1) * segment_len` cells of `w = ceil((f + 8 l) / kappa)` elements.
  `geometry(pp)`: one part. A key's `d` probes lie in `d` consecutive segments (XOF `bff/positions`).
- `Public` (`BffPublic`, 60 bytes): the 16-byte codec, `arity`, `segment_len`, `segment_count` (u32 each) and the
  32-byte seed of the winning attempt (`ctx.seed().derive_indexed("bff/attempt", a)`); the fingerprint seed is
  its `bff/fingerprint` derivative. The geometry is stored as integers, so the client never recomputes it with
  floating point.
- Encode: peeling per attempt, cells assigned in reverse peel order; up to 100 attempts, then `Error::Build`
  (never a wrong decode). Duplicate keys are `InvalidParams`; key counts beyond `u32` are `TooLarge`. The
  allocation limit counts the records, the cells and every peel buffer.
- `locate`, `decode`, `check`, `geometry`, `part_len` and `window` re-check the arity and the geometry; a
  mismatched `Public` gives probes the PIR rejects, an empty geometry or `None`.

## Capabilities

`Adapter`, `Windowed` (`S = segment_count + arity - 1`, `tau = segment_len`, `d = arity`), `SumDecode` (all
coefficients 1) and `Mergeable`, so `Interleave<Bff>` works under `Sigma_hom` (`cor:bff-merge`).

## Bounds

| Term | Value | Basis |
|---|---|---|
| `delta_R` | 0 | `Derived` |
| `xi_R` | `2^-f` | `Derived` |

## Plan (no build)

`parts = [array_len]` (exact from the formulas), `d = arity`, `expansion = array_len / m`, `seed_bytes = 60`,
`PlanBasis::Model`. At `m = 10^6` the expansion is about 1.125 (arity 3) and 1.075 (arity 4); it grows as the
array shrinks (`app:anylane`, `tests/expansion_trend.rs`), which is why a lane holds a Ribbon.

## Compositions

`bff{..}` on the index PIRs of the kvs shapes; `interleave(bff{..})` on the partite and homomorphic shapes (ibff);
`onelane(bff{..})` on a linear-answer PIR (ChalametPIR layout). Not under a placement (`E-UNSERVABLE`: the probes
of a BFF lie in distinct segments and its build cannot accept or reject one key at a time).

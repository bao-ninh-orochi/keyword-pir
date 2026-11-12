# Adapter `pla` (crate `keyword-pir-pla`)

The piecewise-linear-approximation adapter in KPIR-index's layout. The keys' 64-bit digests are sorted and an
optimal `eps`-PLA of digest to rank is learned; the payload `fp(k) || v(k)` of the key of rank `g` sits at array
position `g`, so the array has exactly `m` cells (`e = 1`). A query reads a window of `2 eps + 3` consecutive cells
around the estimated position and the client picks the one whose fingerprint matches.

## Expression and parameters

```
pla{eps=<0..4096>,f=<bits>}
```

| Parameter | Meaning | Range |
|---|---|---|
| `eps` | position error bound; the window has `d = 2 eps + 3` cells | 0 to 4096 (default 4) |
| `f` | fingerprint bits, in `[1, 2^f - 1]` | `1..=64` |

Fewer than `d` keys and duplicate keys are `InvalidParams`.

## Layout

- One array of `m` cells ordered by digest. The digest is domain `pla/key`, the fingerprint domain
  `pla/fingerprint`. After the build, every key's error is checked to be at most `eps + 1`, and the build reseeds
  on a violation (f64 key collisions, D79).
- `Public`: 60 bytes of header (codec, `n`, `eps`, seed) plus the segments, 24 bytes each (`first_key`, `slope`,
  `intercept`): about `0.013 m` segments, 311 kB at `m = 10^6`, `eps = 4`. The client map is part of `pp_R`
  (`NEEDS_MAP`); `PlaPublic::map_bytes` is exact.
- Laid out in whole rows (`wholerows{shape=kpir}`, slack 1) this is KPIR-index: rows `ceil(sqrt(N w))`,
  `stride = max(ceil(N / rows), d)`, lanes `stride + d` (D46).

## Capabilities

`Adapter`, `Windowed` (`S = n`, `tau = 1`, `d = 2 eps + 3`), `UnitWindowed` and `PickDecode`.

## Bounds

| Term | Value | Basis |
|---|---|---|
| `delta_R` | `(d - 1)(2^f + 2) / 4^f` | `Derived` |
| `xi_R` | `d (2^f + 2) / 4^f` | `Derived` |

## Plan (no build)

`parts = [m]`, `d = 2 eps + 3`, `expansion = 1`, `seed_bytes = 60`, `map_bytes` modelled as
`0.01297 (4 / eps)^2 m` segments of 24 bytes (fitted at `eps = 4` only), `PlanBasis::Fitted`.

## Compositions

`wholerows{shape=kpir}(pla{eps=4,f=64})` on SimplePIR (KPIR-index, `kpir-index-s`); `wholerows{shape=tight}(pla{..})`
on either linear-answer PIR; `pla{..}` and `interleave(pla{..})` on the generic and partite shapes. Not under
`Sigma_hom`: a pick decode cannot be merged (`E-MERGE-PICK`).

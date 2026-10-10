# keyword-pir-pla

The piecewise-linear-approximation adapter `Pla` (KPIR-index's layout). It is
`UnitWindowed` (one part, `tau = 1`) and `PickDecode`.

```text
pla{eps=4,f=64}
```

- **Encode.** `D(k)` is a 64-bit SHAKE128 digest (`pla/key`); the digests are sorted
  and an optimal eps-PLA of digest to rank is learned (the PGM greedy convex-hull
  learner, ported from KPIR-index). Array position `g` holds the payload
  `fp(k) || v` of the g-th sorted key; `fp(k)` has its own domain
  (`pla/fingerprint`) and lies in `[1, 2^f - 1]`.
- **Window.** `d = 2 eps + 3` consecutive cells (11 at eps = 4) around the estimate;
  every key's error is at most `eps + 1`. After the build this is checked for every
  key and the build reseeds on a violation (f64 key collisions, D79).
- **Public.** 60 bytes of header (codec, n, eps, seed) plus the segments, 24 bytes
  each (`first_key`, `slope`, `intercept`): about `0.013 m` segments, 311 kB at
  m = 10^6, eps = 4. `plan` models the map as `0.01297 (4 / eps)^2 m` segments
  (fitted at eps = 4 only); the built `PlaPublic::map_bytes` is exact.
- **Errors.** Fewer than `d` keys and duplicate keys are `InvalidParams`.
- **Laid out in whole rows** (`WholeRows`, shape `kpir`, slack 1) this is KPIR-index:
  rows = ceil(sqrt(N w)), stride = max(ceil(N / rows), d), lanes = stride + d (D46).
- **Bounds.** `xi_R <= d (2^f + 2) / 4^f`, `delta_R <= (d - 1)(2^f + 2) / 4^f`,
  `Basis::Derived`.

Provenance: `NOTICE.md`, `ported.lock`.

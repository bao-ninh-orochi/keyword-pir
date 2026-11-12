# keyword-pir-bff

The binary fuse filter adapter `Bff` (Graf and Lemire, Table 1): arity 3 or 4, `d = arity` probes in `d`
consecutive segments, decoded by a sum with every coefficient 1. It is `Windowed`, `SumDecode` and
`Mergeable`, so `Interleave<Bff>` works under `Sigma_hom`.

```text
bff{arity=3,f=64}
```

- **Parameter policy.** `arity` is 3 or 4 and `f` is in `1..=64`; neither has a default in the crate
  (`Bff::new(arity, f)`), and anything else is `InvalidParams`. There is no sizing parameter: the geometry is a
  function of the key count.
- **Geometry.** `segment_len = 2^floor(log_3.33 m + 2.25)` at arity 3 and `2^floor(log_2.91 m - 0.5)` at arity 4,
  capped at `2^18`; the array has `segment_count + arity - 1` segments, sized by the factor
  `max(1.125, 0.875 + 0.25 ln(10^6) / ln m)` (arity 3) or `max(1.075, 0.77 + 0.305 ln(6 * 10^5) / ln m)`
  (arity 4). The expansion falls with `m` towards 1.125 and 1.075, which is why the any-lane placement uses a
  Ribbon and not a BFF (`app:anylane`, `tests/expansion_trend.rs`). Key counts beyond `u32` are rejected.
- **Encode.** Per attempt `ctx.seed().derive_indexed("bff/attempt", a)` maps each key to `arity` positions (XOF
  `bff/positions`); the fingerprint seed is that seed's `bff/fingerprint` derivative. The attempt peels the keys
  and assigns cells in reverse peel order so that the cells at the probes sum to `fp(k) || v(k)` modulo
  `2^kappa`. After 100 failed attempts (`with_max_attempts`) the build is `Error::Build`, never a wrong decode.
  Duplicate keys are rejected. The allocation limit counts the records, the cells and every peel buffer.
- **Public** (`BffPublic`, 60 bytes): codec (16), arity (4), `segment_len` (4), `segment_count` (4) and the seed of
  the winning attempt (32). The geometry is two integers, so the client never recomputes it with floating point.
  `locate`, `decode`, `check`, `geometry` and `window` re-check the arity and the geometry; a mismatched `Public`
  gives probes the PIR rejects, or `None`.
- **Bounds.** `delta_R = 0`, `xi_R = 2^-f`, `Basis::Derived`.
- **Plan.** Exact from the formulas (`PlanBasis::Model`): one part of `array_len` cells, `seed_bytes = 60`; at
  `m = 10^6`, `e` is about 1.125 (arity 3) and 1.075 (arity 4).
- **Setup phases.** One `peel` phase per attempt; it includes the key-value reads, fingerprint hashing, record
  encoding and position hashing of that attempt.

See `docs/adapters/bff.md` for the capabilities and compositions. Provenance: `NOTICE.md`, `ported.lock`.

# keyword-pir-ribbon

The Ribbon adapter. Two types share one band hash and one solver:

- `Ribbon<W>`, the plain adapter: one array of `rho` cells, `beta = W::BITS` probes at the band
  `[s, s + beta)`, decoded by a sum with the band's coefficients. It is `Windowed` (`S = rho`, `tau = 1`,
  `d = beta`), `UnitWindowed` and `SumDecode`, and it is **not** `Mergeable`: the coefficients are key
  dependent, not all 1 (D26).
- `RibbonLanes<W>`, the same Ribbon as a `LaneStructure`, the structure that core's `Placer` and compose's
  `LanePlacement` (any-lane, hash-lane, first-fit, single) run on. Its `Item` is the band only.

```text
ribbon{beta=128,f=64}
```

The band word `W` is `u32`, `u64`, `u128` or `U256` (`beta` 32, 64, 128, 256). `Ribbon::with_load` returns
`InvalidParams` for any other `BandWord`, and `RibbonLanes` is total for any word.

- **Parameter policy.** `Ribbon::new(f)` uses the default load `1 / 1.037` and needs `beta >= 64` (D80 (3));
  `Ribbon::with_load(f, load)` takes any load in `(0, 1]` (the catalogue builds the plain adapter with `new`, so
  `beta = 32` is available only under a lane compiler). The fingerprint width `f` is in `1..=64`. In a lane placement `f`
  belongs to the placement, not to `RibbonLanes`.
- **Band hash.** The XOF `ribbon/band` under the band seed gives 32 coefficient bytes (bit 0 forced to 1), a
  64-bit word that is discarded (it keeps the stream layout independent of `beta`), then
  `start = below(rho - beta + 1)`, exactly uniform. The first `beta / 8` coefficient bytes are the word.
  Hashing is total: `rho < beta` places the band at row 0 and every consumer rejects such a `rho`.
- **Sizing and solve (plain Ribbon).** `target_load_no_bump(m, 1, load, 0.0025, 8)` over core's `Single` placer
  picks `rho`, at least `beta`, growing it by 0.25 percent per retry; a failed attempt reseeds (up to 8 attempts,
  then `Error::Build`). One `Z_{2^kappa}` system is then solved by `kappa` Hensel-lifting passes of an `F_2`
  elimination (`lem:lift`, Lemma 1), with free rows drawn from the server-private stream
  `ribbon/solve` -> `ribbon/free-rows` (never in `Public`). The allocation limit is checked before the fit at
  the largest `rho` it can reach, and again before the solve.
- **Public** (`RibbonPublic`, 88 bytes): codec (16), `beta` (4), `rho` (4), band seed (32), fingerprint seed (32).
  `decode` and `check` re-check `beta` and the fingerprint width. `RibbonLanesPublic` is 36 bytes: `beta` and the
  band seed.
- **Bounds.** `delta_R = 0`, `xi_R = 2^-f`, `Basis::Derived`. A lane placement of `L` lanes has
  `delta_R <= (L - 1) 2^-f`, `xi_R <= L 2^-f` (`prop:anylane`; compose reports them as `Basis::Proven("Prop. 5")`).
- **Plan.** `rho = max(ceil(m / load), beta)`, `d = beta`, `seed_bytes = 88`, `PlanBasis::Fitted` (the built `rho`
  can exceed the plan by a few retry steps). At `m = 10^6` and the default load the plan has `e = 1.037`.
  Measured least expansions of a single lane at `beta = 128` are 1.009, 1.015 and 1.019 at `m` = 2^10, 2^12, 2^14
  (`tests/app_anylane.rs`): a Ribbon's expansion does not grow as the array shrinks. The load `1 / 1.037` is the
  published figure for `beta >= 64`; at a large `m` with `beta = 64` it can need more, in which case the fit's
  retries or the reseeding fail with `Error::Build`, never with a wrong decode.
- **Setup phases.** `fit` (every `rho` candidate, including the placement at each; the placement at the chosen
  `rho` is cached), `place` (only reorders the cached bands), `solve` (fingerprints, record encoding, the solve).

See `docs/adapters/ribbon.md` for the capabilities and compositions. Provenance: `NOTICE.md`, `ported.lock`.

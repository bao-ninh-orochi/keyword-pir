# Adapter `ribbon` (crate `keyword-pir-ribbon`)

The Ribbon filter (Dillinger and Walzer). A key has a band of `beta` consecutive rows, a start row `s(k)` and a
coefficient word `c(k)` with `c_0 = 1`; the cells at the band, weighted by the coefficients, sum to `fp(k) || v(k)`
modulo `2^kappa`. `d = beta`. The crate has two types: the plain adapter `Ribbon<W>` and its lane twin
`RibbonLanes<W>` (catalogue id `ribbon-lane`, D99), the structure under the placement compilers.

## Expression and parameters

```
ribbon{beta=<32|64|128|256>,f=<bits>}
```

| Parameter | Meaning | Range |
|---|---|---|
| `beta` | band width, `W::BITS` of the word (`u32`, `u64`, `u128`, `U256`) | 32, 64, 128, 256 (32 only under a lane compiler) |
| `f` | fingerprint bits (the placement owns it under a lane compiler) | `1..=64` |

`Ribbon::new(f)` uses the load `1 / 1.037` and requires `beta >= 64` (D80 (3)); `Ribbon::with_load(f, load)` takes a
load in `(0, 1]`. Both return `InvalidParams` for a band word of any other width, or a bad `f` or load.

## Layout

- One array of `rho` cells of `w = ceil((f + 8 l) / kappa)` elements. `geometry(pp)`: one part of `rho` cells.
- `locate` lists all `beta` cells `[s, s + beta)`, including those with coefficient 0. `decode` re-checks `pp.beta` and the fingerprint width and returns `None` otherwise.
- Hash: XOF `ribbon/band` under the band seed gives 32 coefficient bytes (bit 0 set), a discarded 64-bit word, and
  `s = below(rho - beta + 1)`. The fingerprint uses the framework's `fingerprint` domain under a second seed.
- `Public` (`RibbonPublic`, 88 bytes): the 16-byte codec, `beta` (u32), `rho` (u32), the band seed and the
  fingerprint seed (32 bytes each), both derived from the winning attempt seed
  `ctx.seed().derive_indexed("ribbon/attempt", a)`. `RibbonLanesPublic` is 36 bytes (`beta`, band seed).
- Encode: the fit picks `rho` (at least `beta`) with `target_load_no_bump` over core's `Single` placer (growth 0.25
  percent per retry, 8 retries), up to 8 reseeding attempts, then `Error::Build`. The solve is `kappa` Hensel-lifting
  passes of an `F_2` elimination; the free rows come from the server-private seed `ribbon/solve` -> `ribbon/free-rows`
  and never enter `Public`. The allocation limit is checked at the largest `rho` the fit can reach, before the first
  oracle call, and again before the solve.

## Capabilities

`Adapter`, `Windowed` (`S = rho`, `tau = 1`, `d = beta`; the empty window for a `pp` of another width),
`UnitWindowed` and `SumDecode`. Not `Mergeable`: the coefficients depend on the key, so `Interleave<Ribbon>` must
permute coefficients with the cells and is refused under `Sigma_hom` (`E-MERGE-COEF`). `RibbonLanes<W>` implements
`LaneStructure` (`Item` = the band only; laws T1 to T4 in `tests/conformance.rs`).

## Bounds

| Term | Value | Basis |
|---|---|---|
| `delta_R` | 0 | `Derived` |
| `xi_R` | `2^-f` | `Derived` |

Under a placement of `L` lanes, compose gives `delta_R <= (L - 1) 2^-f` and `xi_R <= L 2^-f` (`prop:anylane`).

## Plan (no build)

`parts = [max(ceil(m / load), beta)]`, `d = beta`, `expansion = rho / m`, `seed_bytes = 88`, `map_bytes = 0`,
`PlanBasis::Fitted` (the built `rho` can be a few retry steps above the plan). `e = 1.037` at the default load. A
lane placement with the chosen lane reaches about 1.01 at four lanes or more (`fig:expansion`); a single lane's
least expansion does not grow as the array shrinks (`app:anylane`, `tests/app_anylane.rs`).

## Compositions

`onelane(ribbon{beta=128})` on a linear-answer PIR; `anylane{..}(ribbon{..})` and `hashlane{..}(ribbon{..})` on
Frodo or Simple (LanePIR-F and LanePIR-S, `cor:lanepir`); `interleave(ribbon{..})` on the partite shapes of
the compatibility matrix.

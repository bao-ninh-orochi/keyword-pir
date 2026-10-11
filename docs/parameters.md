# Parameter policy

Which parameters a recipe sets, where each default comes from, and which bound forms are reported. The recipe
schema is in `docs/recipes.md`; the plans and bounds are computed by the crates named below. Notation follows
`CLAUDE.md` section 3. Server work is described by runs: "Answer runs k times, each on a database of N cells".

## Index PIR: `keyword-pir-lwe`

| Parameter | Policy |
|---|---|
| `kappa` | Explicit in every recipe (D50): the cell is an element of `Z_p`, `p = 2^kappa`, `kappa` in 1..=16 so `p` divides `q = 2^32`. The paper rows use `kappa = 9`, `kpir-index-s` at 1024 B included (D111: the CANS-era override to 8 came from KPIR-index's own selector, which applies SimplePIR's Theorem C.1 with the `2 sqrt 2` constant for uncentered cells; keyword-pir's SimplePIR stores centered cells, so the `sqrt 2` constant holds and `kappa = 9` reports `log2 delta_Pi = -139.7`). `LwePir::max_kappa` is a check that warns or fails when the chosen `kappa` misses the recipe's target. |
| `n` (LWE dimension) | `auto` resolves per flavor: 1566 for `frodo`, 1275 for `simple`. A recipe may give a number. |
| error and secret | `frodo`: ternary secret and error. `simple`: uniform secret, discrete Gaussian error with `sigma = 6.4`. |
| centering | Both flavors store centered cells in `[-p/2, p/2)`, the representation of SimplePIR's App. C.1; FrodoPIR since D116 (LanePIR stored its cells canonical in `[0, p)`). Decoding is unchanged because `p` divides `q`; the bound's exponent is 4 times the canonical one. Queries are never centered, and a coefficient `>= p` is rejected rather than reduced. |
| shape (`rho x L`, `omega = L w`) | `auto` is the flavor default: `OnePerRow` for Frodo, `Square` for SimplePIR. A recipe may say `one_per_row`, `square` or `lanes(L)`. A linear adapter (`onelane`, `wholerows`, `anylane`, `hashlane`) fixes the shape itself and bypasses the policy. |
| tests | Conformance runs at `n = 64`, `kappa = 8` (`FrodoPir::tiny()`, `SimplePir::tiny()`), where the failure bounds are far below `2^-30`. |

Flavor and shape are orthogonal: LanePIR-F is Frodo noise on `Lanes(4)`, LanePIR-S is Simple noise on `Square`,
ChalametPIR is Frodo on `OnePerRow`.

## Adapters

| Adapter | Parameters and policy |
|---|---|
| `bff` | `arity` 3 or 4 (default 3; the `ibff-*` and `kpir-kvs-*` recipes sweep both through `${arity}`), `f` (default 64; `chalamet-f` uses 32 to match the baseline). Failed peelings reseed, up to `DEFAULT_MAX_ATTEMPTS`. |
| `ribbon` | Band width `beta` (128 in the paper rows; `w` in the Ribbon papers), `f` (64). The plain `Ribbon` has a default load of `1/1.037` for `beta >= 64`; below 64 a load must be given. |
| `scf` | `arity` (4), `bucket` (1), `f` (64), and a **required** `sizing` (D45, D66): `pow2_load(0.96)` is the smallest power-of-two segment with load at most 0.96 (the RisePIR recipes use CANS's `arity = 2`, `bucket = 4`, D110: 2 segments x 2^17 buckets x 4 slots = 2^20 slots, expansion 1.0486 at `m = 10^6`); `from_num_items` is RisePIR's rule (expansion 2.10 at the same point). At most 500 kicks per insertion and 16 reseeding attempts, then `Error::Build`; the opt-in `grow=true` (`grow_on_fail`) instead doubles the segment and reseeds again, at most 3 times (e doubles; the plan keeps the base sizing, and `grow=false` is the same recipe as no `grow`). |
| `pla` | `eps` (4), `f` (64). The window is `d = 2 eps + 3` (11 at `eps = 4`). `plan` models the map as `0.01297 (4/eps)^2 m` segments, fitted at `eps = 4` only. Laid out with `wholerows{shape=kpir}` this is KPIR-index (`slack` 1, D46). |
| `hashbins` | `mean_load` has **no default** (D49) and `f` (64). The F1 recipes follow Hao et al. (D112, which resolves D49): `sqrt(m w)` bins, i.e. `mean_load = sqrt(m / w)`, which is 65 at 256 B (`w = 235`) and 33 at 1024 B (`w = 918`), on SimplePIR and FrodoPIR alike (`docs/adapters/bins.md`). |
| `mphf` | `algo` (`phast`; `fmph` is the alternative, D47) and `f` (64). Expansion is exactly 1. |

## Compilers

| Compiler | Parameters and policy |
|---|---|
| `interleave`, `stack`, `onelane`, `single` | None. |
| `wholerows` | `shape` (`kpir` or `tight`, required) and `slack` (1 for `kpir`, 0 for `tight`, D46). |
| `anylane` | `eta` (4: the server offers a key to the `eta` newest lanes, then opens a new one), `l0` and `rho`, both `auto` per flavor. |
| `hashlane` | `lanes` (required). |
| `firstfit` | `cap` (optional). |

### The `rho` policy of `anylane` (D66)

`rho` is a function value, resolved by `keyword_pir_core::lane`:

| Value | Used by | Meaning |
|---|---|---|
| `fit_square(fill)` | SimplePIR flavor (`l0 = 0`) | `fit_square(0.99)`: the smallest `rho` for which placing all `m` keys needs at most the square lane budget `L*` at fill 0.99. Grown by 1 percent up to 16 times, then bisected; the analytic lower bound is trusted, not probed. |
| `target_load(load, step, max_retries)` | Frodo flavor (`l0 = 4`) | Start from `rho = max(ceil(m / (l0 * load)), beta)` and raise it by `step` (as `ceil(rho (1 + step))`) while placement opens more than `l0` lanes, at most `max_retries` times. The paper rows use `target_load(0.99, 0.0025, 8)`. |
| `explicit(rho)` | any | A fixed row count. |

`auto` picks `fit_square(0.99)` with `l0 = 0` for `simple` and `target_load(0.99, 0.0025, 8)` with `l0 = 4` for
`frodo`. `estimate` uses the analytic square-fit model by default and the placement-exact `rho` with `--fit`.

## Bounds that are reported

Every plan and every built instance reports both forms of the LWE correctness bound, labelled (D21):

- the **paper form**: the form LanePIR's `bounds.rs` proves, labelled `hoeffding` (ternary error) or `gaussian`
  (SimplePIR). Documents call it "LanePIR's `bounds.rs` form", never "App. C" (the paper's App. C is about the any-lane
  Ribbon);
- the **sub-Gaussian form**, labelled `subgaussian`, for a ternary error only; the paper does not prove it (paper note
  N2). It is `None` for the Gaussian flavor.

Per-column exponent `E`, with `Delta = 2^(32-kappa)`, tail `log2(2 e^-E)`:

| error x centering | paper form `E` | sub-Gaussian form `E` |
|---|---|---|
| ternary, canonical | `Delta^2 / (8 rho p^2)` | `3 Delta^2 / (16 rho p^2)` |
| ternary, centered | `Delta^2 / (2 rho p^2)` | `3 Delta^2 / (4 rho p^2)` |
| Gaussian, centered | `Delta^2 / (2 sigma^2 p^2 rho)` | none |
| Gaussian, canonical | `Delta^2 / (8 sigma^2 p^2 rho)` | none |

`delta` unions the tail over the `w` columns of one record; `delta_lin` unions over all `omega` columns (Def. 7);
`delta_hom` (Def. 6) uses the stacked rows `sum_j rho_j`. At `kappa = 9` and `N = 1.13e6` stacked rows the Frodo
bound is `-162.5` (Hoeffding) and `-248.2` (sub-Gaussian) at `w = 235` (`-34.0` and `-55.4` with canonical cells).

The tall rows that run Frodo on `rho = N` (`kpir-kvs-f`, `chalamet-layout-f`, `chalamet-f`, `ibff-hom-f`) get between
`2^-158.9` and `2^-168.9` under the paper form at `kappa = 9`, unioned over the `w` columns of a read and the reads
(D116). With canonical cells they got about `2^-32` to `2^-34`, and about `2^-53` under the sub-Gaussian form (D69, paper
note N2); centering resolves N2. At `kappa = 10` the centered tall rows fail (paper form vacuous, sub-Gaussian about
`2^-5`), so `kappa` stays 9. The framework prints both forms.

The adapter terms (`delta_R`, `xi_R`) carry a `Basis`: `Proven(label)` for the any-lane Ribbon (Prop. 4),
`Derived` for the fingerprint-collision forms of `bins`, `scf` and `pla`, `Empirical` where measured. Constructions
add them to the PIR terms by Theorems 1 to 4 (`compose_bounds`).

## `delta_target`

Each recipe carries `[checks] delta_target`, either `"none"` or a log2 value. Only the `lanepir-*` recipes set it,
to `-40` (the paper's `delta_lin` claim, D69). A recipe with a target prints `met` or `missed` next to the bound;
every other recipe reports its bound without a gate.

## Store scale

Paper recipes use `m = 10^6` and values of 256 and 1024 bytes (the `dev-*` and `tiny-*` recipes are for development).
`f = 64` everywhere except `chalamet-f`. `--m`, `--keys` and `--set key=value` change the scale of a CLI run; a
rescaled row is never a contract row.

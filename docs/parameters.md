# Parameter policy

Which parameters a recipe sets, where each default comes from, and which bound forms are reported. The recipe
schema is in `docs/recipes.md`; the plans and bounds are computed by the crates named below. Notation follows
`CLAUDE.md` section 3. Server work is described by runs: "Answer runs k times, each on a database of N cells".

## Index PIR: `keyword-pir-lwe`

| Parameter | Policy |
|---|---|
| `kappa` | Explicit in every recipe (D50): the cell is an element of `Z_p`, `p = 2^kappa`, `kappa` in 1..=16 so `p` divides `q = 2^32`. The AWS run sets `kappa` per variant by the largest-`p` rule (D118): the largest `kappa` with `delta_PIR <= 2^-41` under the paper form on the cells the PIR stores, the other half of `delta <= 2^-40` being the adapter term. That is 10 for `risepir-f` and `lanepir-f`, 11 at 256 B and 10 at 1024 B for `kpir-hash-f`, and 9 for every other recipe of the run (all SimplePIR recipes, `ibff-f`, `ibff-hom-f`, `chalamet-layout-f`, `kpir-kvs-f`); `kpir-index-s` at 1024 B is 9 too (D111: the CANS-era override to 8 came from KPIR-index's own selector, which applies SimplePIR's Theorem C.1 with the `2 sqrt 2` constant for uncentered cells; keyword-pir's SimplePIR stores centered cells, so the `sqrt 2` constant holds and `kappa = 9` reports `log2 delta_Pi = -139.7`). `LwePir::max_kappa` is an analytic helper over `delta_lin` only (no read count, no adapter term); no recipe path calls it. The `delta_target` gate is `keyword_pir_bench::rows::check_delta_target` on the composed `Bounds`, and D118's per-variant `kappa` is checked by `recipes.rs::the_aws_recipes_carry_their_per_variant_kappa`. |
| `n` (LWE dimension) | `auto` resolves per flavor: 1566 for `frodo`, 1275 for `simple`. A recipe may give a number, at most 8192 (the LWE crate's limit). |
| error and secret | `frodo`: ternary secret and error. `simple`: uniform secret, discrete Gaussian error with `sigma = 6.4`. |
| centering | Both flavors store centered cells in `[-p/2, p/2)`, the representation of SimplePIR's App. C.1; FrodoPIR since D116 (LanePIR stored its cells canonical in `[0, p)`). Decoding is unchanged because `p` divides `q`; the bound's exponent is 4 times the canonical one. Queries are never centered, and a coefficient `>= p` is rejected rather than reduced. |
| shape (`rho x L`, `omega = L w`) | `auto` is the flavor default: `OnePerRow` for Frodo, `Square` for SimplePIR. A recipe may say `one_per_row`, `square` or `lanes(L)`. A linear adapter (`onelane`, `wholerows`, `anylane`, `hashlane`) fixes the shape itself and bypasses the policy. |
| tests | Conformance runs at `n = 64`, `kappa = 8` (`FrodoPir::tiny()`, `SimplePir::tiny()`), where the failure bounds are far below `2^-30`. |

Flavor and shape are orthogonal: LanePIR-F is Frodo noise on `Lanes(4)`, LanePIR-S is Simple noise on `Square`,
ChalametPIR is Frodo on `OnePerRow`.

## Security yardstick

"128-bit security" of a lattice PIR means the minimum over all attacks of malb/lattice-estimator (commit 7d59f86, default
cost model MATZOV) is at least 128, with parameters chosen for at least 128.5 (D145). Core-SVP is recorded next to it and
is not the gate. The script, the numbers and the grids behind the chosen widths are in `docs/security/` (`README.md`,
`results.md`, `results.json`, `estimate.py`); a `PirInfo.security` claim of 128 bits is made only for parameters listed
there: FrodoPIR n = 1566 (154.5), SimplePIR n = 1275 (153.1), DoublePIR n = 1088 (129.4), the Respire widths (128.8 at ring 1,
128.9 for the vectorisation key, 129.7 at ring 2 with D2 = 512) and the Spiral ring d = 4096 (244.8). The estimate covers the
LWE problem only: it models neither noise (the failure bounds below do) nor circular-security assumptions.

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
`frodo`. `estimate` uses the analytic square-fit model; the placement-exact `rho` (`--fit`), `--sweep` and
`--relative` are not available in v1 and are refused with exit 4.

## Bounds that are reported

Every plan and every built instance reports both forms of the LWE correctness bound, labelled (D21):

- the **paper form**: for a ternary error the Bernstein tail of the CANS 2026 paper (IKPIR `pir_params.rs`), labelled
  `bernstein` (D117; LanePIR's `bounds.rs` printed the weaker Hoeffding tail, which this crate no longer prints); for
  SimplePIR the Gaussian tail of its App. C, labelled `gaussian`. Documents never call it "App. C" of this paper (that
  appendix is about the any-lane Ribbon);
- the **sub-Gaussian form**, labelled `subgaussian`, for a ternary error only; the paper does not prove it (paper note
  N2). It is `None` for the Gaussian flavor.

Per-column exponent `E`, with `Delta = 2^(32-kappa)`, tail `log2(2 e^-E)`; for the ternary error `t = Delta/2`, `M` is
the cell bound (`p` canonical, `p/2` centered) and `V = (2/3) rho M^2`:

| error x centering | paper form `E` | sub-Gaussian form `E` |
|---|---|---|
| ternary, canonical | `t^2 / (2V + (2/3) M t)`, `M = p` | `3 Delta^2 / (16 rho p^2)` |
| ternary, centered | `t^2 / (2V + (2/3) M t)`, `M = p/2` | `3 Delta^2 / (4 rho p^2)` |
| Gaussian, centered | `Delta^2 / (2 sigma^2 p^2 rho)` | none |
| Gaussian, canonical | `Delta^2 / (8 sigma^2 p^2 rho)` | none |

`delta` unions the tail over the `w` columns of one record; `delta_lin` unions over all `omega` columns (Def. 7);
`delta_hom` (Def. 6) uses the stacked rows `sum_j rho_j`. At `kappa = 9` and `N = 1.13e6` stacked rows the Frodo
bound is `-246.3` (Bernstein) and `-248.2` (sub-Gaussian) at `w = 235` (`-55.2` and `-55.4` with canonical cells; LanePIR's
Hoeffding tail read `-162.5` and `-34.0`).

The tall rows that run Frodo on `rho = N` (`kpir-kvs-f`, `chalamet-layout-f`, `chalamet-f`, `ibff-hom-f`) get between
`2^-242.6` and `2^-246.2` under the paper form (Bernstein, D117) at `kappa = 9`, unioned over the `w` columns of a read
and the reads (D116). With canonical cells they got about `2^-53` under Bernstein and `2^-32` to `2^-34` under LanePIR's
Hoeffding tail (D69, paper note N2); centering and the Bernstein tail resolve N2. At `kappa = 10` the tall rows fail
(`2^-3.8` to `2^-7.3`), so `kappa` stays 9. The framework prints the paper and the sub-Gaussian forms.

For the Frodo shapes of LanePIR (`rho = 255 000`) the centered paper form is `2^-59.7` (`omega = 940`) and `2^-57.8`
(`omega = 3672`) at `kappa = 10`: those shapes pass the `2^-41` target at 10 and fail it at 11, while the SimplePIR
shapes fail at 10 (the old claim "`kappa = 10` fails all four configurations" no longer holds for the Frodo shapes, D118).

The adapter terms (`delta_R`, `xi_R`) carry a `Basis`: `Proven(label)` for the any-lane Ribbon (`Basis::Proven("Prop. 5")`, the final paper's Proposition 5),
`Derived` for the fingerprint-collision forms of `bins`, `scf` and `pla`, `Empirical` where measured. Constructions
add them to the PIR terms by Theorems 1 to 4 (`compose_bounds`).

## `delta_target`

Each recipe carries `[checks] delta_target`, either `"none"` or a log2 value. The 13 recipes of the AWS run
(`ibff-{s,f}`, `ibff-hom-f`, `kpir-kvs-{s,f}`, `kpir-hash-{s,f}`, `risepir-{s,f}`, `chalamet-layout-f`, `kpir-index-s`,
`lanepir-{s,f}`) set it to `-40` (the paper's `delta` claim, D69, D119): the bench refuses any measured row whose total
failure bound is above it, and with the per-variant `kappa` of D118 every variant of the run totals at most `-51`. A
recipe with a target prints `met` or `missed` next to the bound; every other recipe (`chalamet-f`, `hashlane-*`,
`liang-mphf-*`, `ibff-hom-s`, `setup-times` and the development recipes) reports its bound without a gate.

## Store scale

Paper recipes use `m = 10^6` and values of 256 and 1024 bytes (the `dev-*` and `tiny-*` recipes are for development).
`f = 64` everywhere except `chalamet-f`. `--m`, `--keys` and `--set key=value` change the scale of a CLI run; a
rescaled row is never a contract row.

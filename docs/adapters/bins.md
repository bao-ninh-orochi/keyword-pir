# Adapter `hashbins` (crate `keyword-pir-bins`)

Hash-to-bins, the layout of Hao et al.'s `KPIR^hash`. One public hash sends a key to one of `n_bins` bins; every
bin is padded to the largest load `b_max`; the cell is the whole bin, `b_max * w` elements. `d = 1`.

## Expression and parameters

```
hashbins{mean_load=<float>,f=<bits>}
```

| Parameter | Meaning | Range |
|---|---|---|
| `mean_load` | target keys per bin, `lambda`; `n_bins = max(1, ceil(m / lambda))` | `(0, 2^20]` |
| `f` | fingerprint bits | `1..=64` |

There is **no default** for `mean_load` (decision D49). `HashBins::new(mean_load, f)` returns
`InvalidParams` outside the ranges.

## Layout

- Cell `b` is bin `b`: `b_max` payload slots of `w = ceil((f + 8 l) / kappa)` elements, occupied slots first (input
  order), then zero padding. `geometry(pp)`: one part of `n_bins` cells of `b_max * w` elements.
- `b_max` is the largest load that occurs in the build; nothing can overflow, so the build never fails.
- `Public` (60 bytes): the 32-byte seed `ctx.seed().derive("bins")`, `n_bins` (u64), `b_max` (u32), the 16-byte
  codec. The position hash is domain `"bins/position"` under that seed; the fingerprint seed is
  `seed.derive("bins/fingerprint")`.
- `Adapter::cell_width(codec)` returns `w` (the slot), because `b_max` exists only after a build; the cell width is
  `geometry(pp).cell_width`.

## Capabilities

`Adapter`, `Partite` (d = 1), `Windowed` and `UnitWindowed` (`S = n_bins`, `tau = 1`, `d = 1`), `PickDecode`
(`candidate_slots = b_max`), `SumDecode` (coefficient `[1]`; `check` compares every slot's fingerprint with
`keyword_pir_core::ct::ct_eq_u64_mask`, no early exit) and `Mergeable` (the merge of one cell is the cell).

## Bounds

| Term | Value | Basis |
|---|---|---|
| `delta_R` | `(b_max - 1) 2^-f` (another slot of the bin shares the key's fingerprint) | `Derived` |
| `xi_R` | `b_max 2^-f` (padding slots hold fingerprint 0 and count) | `Derived` |

## Plan (no build)

`parts = [n_bins]` (exact), `cell_width = b_max * w` with `b_max` modelled, `expansion = n_bins * b_max / m`,
`seed_bytes = 60`, `map_bytes = 0`, `aux_bytes = 0`, `PlanBasis::Model`.

The model treats bin loads as Poisson with mean `m / n_bins` and takes the median of the maximum: the smallest
`b >= 1` with `n_bins * P[Poisson > b] <= ln 2`. `HashBins::model_b_max(m)` exposes it. Against a real build the
modelled `b_max` is within two slots or 12 % (tests). Modelled expansion at `m = 10^6`:

| `mean_load` | 1 | 2 | 4 | 8 | 16 | 32 | 64 | 128 | 256 | 512 | 1024 |
|---|---|---|---|---|---|---|---|---|---|---|---|
| `b_max` | 9 | 11 | 16 | 23 | 36 | 58 | 98 | 173 | 315 | 590 | 1127 |
| `e = b_max / mean_load` | 9.00 | 5.50 | 4.00 | 2.88 | 2.25 | 1.81 | 1.53 | 1.35 | 1.23 | 1.15 | 1.10 |

## Calibration to Hao et al. (D112, resolves D49)

Hao et al. (2025, Section 1.2 and Table 4) use `sqrt(m w)` bins for `m` keys of `w` elements, so the framework takes
`mean_load = m / n_bins = sqrt(m / w)`. At `m = 10^6`:

| value size | `w` | `mean_load` | recipe override |
|---|---|---|---|
| 256 B | 235 | 65 | none (the recipe default) |
| 1024 B | 918 | 33 | `[[variants.override]]` setting `adapter.expr` to `hashbins{mean_load=33,f=64}` |

`kpir-hash-s` and `kpir-hash-f` use these two values on SimplePIR and FrodoPIR alike. The model above gives `b_max` of
99 and 59 and expansions of about 1.52 and 1.79 (the pins record the built values), inside the range 1.142 to 1.873 that
Hao et al. report over their value sizes and PIR constraints. The framework still does not reproduce that range by
itself: `mean_load` remains an input with no default (D49), and the paper must not present the range as a framework
output.

## Compositions

`generic(P, hashbins{..})` (Hao's row retrieval when the PIR holds one record per row), `onelane(hashbins)` on a
linear-answer PIR such as Frodo, `wholerows{shape=tight}(hashbins)` on the SimplePIR shape. The same adapter feeds
`Sigma_part` directly (d = 1).

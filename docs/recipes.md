# Recipes: schema and expression grammar

A recipe is a TOML file in `recipes/` that names one keyword PIR (a construction, an
index PIR and an adapter expression), a store scale, and the checks to run. It expands
into variants. The crate `keyword-pir-recipe` reads it; the typed dispatcher and the
bench consume the resolved form. Decisions: D35, D36, D45, D46, D50, D65, D66, D69,
D70, D74, D81, D83.

## Variant ids

`<base>@<value_bytes>[,d<arity>]`, for example `lanepir-s@256` and `kpir-kvs-f@1024,d4`.
A recipe has an `arity` axis only when its expression uses `${arity}`; then `,d<arity>`
is always part of the id. A sweep has the base id alone. A bare base id means the first
variant. Inside a CSV field the comma is written `;` (`kpir-kvs-f@1024;d4`, D81 (1)).

## File layout (`schema = "keyword-pir/recipe/v1"`)

```toml
schema = "keyword-pir/recipe/v1"
[recipe]
id = "kpir-kvs-f"                 # base id, kebab-case, equals the file name
title = "KPIR^KVS on FrodoPIR"
construction = "generic"          # generic | partite | homomorphic | linear (absent in sweeps)
tables = ["II"]                   # any of II, III, fig-expansion, setup; [] allowed
paper = "Table II, Sigma_gen"
tags = ["paper", "table2"]        # `paper` obliges a typed zoo arm
expect_failure = ""               # an error code (E-ALIGN) for a documented why-not recipe
[pir]
id = "frodo"                      # frodo | simple (mock for the insecure smoke recipes)
kappa = 9                         # 1..=16, always explicit (D50)
n = "auto"                        # a number, or "auto": 1275 simple, 1566 frodo
shape = "auto"                    # one_per_row | square | lanes(L) | auto
[adapter]
expr = "bff{arity=${arity},f=64}" # grammar below; ${..} comes from [variants]
[store]
m = 1_000_000
workload = "synthetic"            # or { file = "kv.bin" }
[variants]
value_bytes = [256, 1024]         # first value is the default
arity = [3, 4]                    # optional axis, only with ${arity}
exclude = []                      # e.g. [{ value_bytes = 1024 }] (D70)
[[variants.override]]             # optional, applied in file order
when = { value_bytes = 1024 }
set = { "pir.kappa" = 8 }         # dotted path into the recipe tables
[seeds]
master = "label:keyword-pir/kpir-kvs-f"   # or 0x + 64 hex digits
[profile]
name = "reference"                # reference | fast
[checks]
present = 16
absent = 16
delta_target = "none"             # "none" or a log2 value; only lanepir-* sets -40 (D69)
[expect."256,d3"]                 # regression pins, one table per variant (D74)
```

Unknown fields are errors. `label:<text>` derives the master seed from a fixed root;
a hex seed is used as it is.

## Resolution

`Recipe::resolve` selects the variant, applies the matching overrides, substitutes
`${value_bytes}` and `${arity}`, checks every field, fills the defaults of the adapter
parameters, resolves `auto`, and prints the expression in canonical form. The
`recipe_hash` is `sha256:<hex>` of a fixed-order text of the resolved fields. Title,
paper text, tags, tables and pins are not part of it, so comments, whitespace and
re-pinning leave the hash unchanged, and any parameter change alters it. The dev scale
override `with_store_m(m)` changes `store.m` only (and so the hash).

## Pins

`[expect."<value_bytes>[,d<arity>]"]` holds scalar pins (`rho = 15282`). The bench writes
them with a text-preserving edit: only the `name = value` lines of that block change;
comments, blank lines and all other tables stay byte for byte, and a missing block is
appended. The recipes of the AWS run (D115) carry their paper-scale pins; the others keep every block empty until their first paper-scale run.

## Sweeps

`recipe.kind = "sweep"` replaces `[pir]` and `construction` by a `[sweep]` table whose
`driver` selects a strict field set:

| driver | recipe | fields |
|---|---|---|
| `expand` | `expansion-figure` | `lanes`, `policies`, `eta`, `single_lanes`, `seeds`, `output`, `columns`, `gate_band`, `jobs` |
| `setup` | `setup-times` | `recipes`, `value_bytes`, `trials`, `setup_mode`, `phases`, `derived`, `check_digests_equal` |
| `appb` | `appb-servable` | `lanes`, `seeds`, `layout`, `count` |
| `plan` | `costs-table1` | `value_bytes`, `rows`, `columns` |

## Adapter expressions

```text
expr   := ident [ '{' params '}' ] [ '(' expr ')' ]
params := param { ',' param }          param := ident '=' value
value  := int | float | bool | string | ident | '?' | 'auto'
        | ident '(' [ value { ',' value } ] ')'
```

A leaf has no `( )`; a compiler needs one inner expression. Policy parameters go on the
compiler, structure parameters on the leaf; a misplaced one is answered with, for
example, "`eta` belongs to `anylane`". Whitespace is free, and the printed form is
canonical (`parse(print(e)) == e`). `?` is a hole (an error in `run`). `auto` is
resolved per PIR flavor: `simple` gives `rho=fit_square(0.99), l0=0`; `frodo` gives
`rho=target_load(0.99,0.0025,8), l0=4`.

| id | kind | parameters (default) |
|---|---|---|
| `bff` | leaf | `arity` 3 or 4 (3), `f` (64) |
| `ribbon` | leaf | `beta` 32, 64, 128 or 256 (128; 32 only under a lane compiler), `f` |
| `scf` | leaf | `arity` 2 to 8 (4), `bucket` 1 to 4 (1), `sizing` (required, D45), `f`, `grow` (off; printed only when `true`) |
| `pla` | leaf | `eps` 0 to 4096 (4), `f` |
| `hashbins` | leaf | `mean_load` (required), `f` |
| `mphf` | leaf | `algo` phast or fmph (phast), `f` |
| `toy-bff`, `toy-ribbon-lane` | leaf, mock recipes | as `bff`, `ribbon` |
| `interleave`, `stack`, `onelane`, `single` | compiler | none |
| `wholerows` | compiler | `shape` kpir or tight (required), `slack` -1 to 64 (1 for kpir, 0 for tight, D46; -1 means the same as omitted) |
| `anylane` | compiler | `eta` (4), `l0` (auto), `rho` (auto) |
| `hashlane` | compiler | `lanes` (required) |
| `firstfit` | compiler | `cap` 0 to 2^20 (none; 0 means the same as omitted) |

The grammar and the registry state one range per parameter (`crates/tools/catalogue/tests/ranges.rs`
checks that they agree), and `why-not` refuses what the build refuses.

Function values (D66): `fit_square(fill)`, `target_load(load, step, max_retries)`,
`explicit(rho)` for `rho`; `pow2_load(load)` and `from_num_items` for `sizing`.

## Result schema

`keyword_pir_recipe::result` defines the JSON sidecar (`keyword-pir/result/v1`) and the
CSV columns. `schema/{answer,setup,params,expansion}.v1.toml` list the columns of the
four bench CSVs; a test checks that they equal the Rust definitions. The `table` column
takes `t2`, `t3`, `setup`, `exp` or `dev`. The CLI `run` CSV adds `pred_X` and `drift_X`
beside each numeric cost column `X`.

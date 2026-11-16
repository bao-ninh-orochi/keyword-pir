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
paper = "Table II (tab:steps), Sigma_gen"
tags = ["paper", "table2"]        # `paper` obliges a typed zoo arm
expect_failure = ""               # an error code (E-ALIGN) for a documented why-not recipe
[pir]
id = "frodo"                      # frodo | simple (mock for the insecure smoke recipes)
kappa = 9                         # 1..=16, always explicit (D50)
n = "auto"                        # 1..=8192 (the LWE crate's limit), or "auto": 1275 simple, 1566 frodo
shape = "auto"                    # one_per_row | square | lanes(L) | auto
[adapter]
expr = "bff{arity=${arity},f=64}" # grammar below; ${..} comes from [variants]
[store]
m = 1_000_000
workload = "synthetic"            # the only workload; { file = ".." } is refused (no tool reads a file)
[variants]
value_bytes = [256, 1024]         # positive; the first value is the default
arity = [3, 4]                    # optional axis, only with ${arity}
exclude = []                      # e.g. [{ value_bytes = 1024 }] (D70)
[[variants.override]]             # optional, applied in file order
when = { value_bytes = 1024 }
set = { "pir.kappa" = 8 }         # dotted path into the recipe tables
[seeds]
master = "label:keyword-pir/kpir-kvs-f"   # or 0x + 64 hex digits
[profile]
name = "reference"                # reference | fast: recorded in the hash and the rows; it does not select the kernel
[checks]
present = 16                      # the bench self-check runs 16 and 16 (D40) and refuses a recipe that says otherwise
absent = 16                       # `keyword-pir run` takes --keys instead
delta_target = "none"             # "none" or a negative log2 (a probability below 1); the run recipes set -40 (D69)
[expect."256,d3"]                 # regression pins, one table per variant (D74)
```

Unknown fields are errors, and so are values out of range: `pir.kappa` outside 1..=16,
`pir.n` above 8192, `delta_target` of 0 or more, a value size of 0, a sweep `jobs` or
`trials` of 0. `label:<text>` derives the master seed from a fixed root; a hex seed is used
as it is. A recipe's `master = "label:keyword-pir/<id>"` is a **public label**: the LWE matrix `A`, the lane
free rows and the solver seed all derive from it and anyone can derive them. That is what reproducibility needs and
it is enough for an honest-but-curious server; a deployment must use a uniformly random, secret master seed
(`SECURITY.md`).

Tags: `paper` obliges a typed zoo arm and is the bench's default selection, so the
non-sweep recipes tagged `paper` are the 13 schemes of Table II of the final paper
(`tab:steps`); a recipe that is not a paper row says so in its `paper` text and carries
no `paper` tag (`chalamet-f`, `liang-mphf-*`, `hashlane-ribbon-*`). The `table2` and
`table3` tags still partition the bench's report into the draft's two tables. The `aws-run` tag names the
13 recipes of the AWS paper run (`results/aws-20261011`); `scripts/cloud/run-set.sh` takes its 26 answer variants
(and the 13 per size of the setup sets) from `keyword-pir zoo --tag aws-run --variants --arity 3` instead of a list
of its own, and a test ties that output to the archived `run-set.done` files. Tags are not hashed, so adding one
never changes a recipe hash.

## Resolution

`Recipe::resolve` selects the variant, applies the matching overrides, substitutes
`${value_bytes}` and `${arity}`, checks every field, fills the defaults of the adapter
parameters, resolves `auto`, and prints the expression in canonical form. The
`recipe_hash` is `sha256:<hex>` of a fixed-order text of the resolved fields. Title,
paper text, tags, tables and pins are not part of it, so comments, whitespace and
re-pinning leave the hash unchanged, and any parameter change alters it. A number has one
spelling in that text: a whole float prints as an integer (`mean_load=65.0` is
`mean_load=65`, `pow2_load(1.0)` is `pow2_load(1)`), so equal builds hash equal.
`ResolvedRecipe::hash()` is computed from the public fields on every call, so it cannot
disagree with them. The dev scale override `with_store_m(m)` changes `store.m` only (and so
the hash). The hash of every shipped variant is published provenance: the test
`shipped_recipe_hashes_are_frozen` fixes all of them.

## Pins

`[expect."<value_bytes>[,d<arity>]"]` holds scalar pins (`rho = 15282`). The bench writes
them with a text-preserving edit: only the `name = value` lines of that block change;
comments, blank lines and all other tables stay byte for byte, and a missing block is
appended. The recipes of the AWS run (D115) carry their paper-scale pins; the others keep every block empty until their first paper-scale run.

## Sweeps

`recipe.kind = "sweep"` replaces `[pir]` and `construction` by a `[sweep]` table whose
`driver` selects a strict field set:

| driver | recipe | fields the bench reads | informational fields |
|---|---|---|---|
| `expand` | `expansion-figure` | `lanes`, `eta`, `seeds`, `jobs`; `gate_band` (refused unless it equals the report's D70 band) | `policies`, `single_lanes` (a test checks the shipped values), `output`, `columns` |
| `setup` | `setup-times` | `recipes`, `value_bytes` | `trials` (a test checks it equals the `setup` default of 3), `setup_mode`, `phases`, `derived`, `check_digests_equal` |
| `appb` | `appb-servable` | `lanes`, `seeds` (and the recipe's `adapter.expr` arity) | `layout`, `count` |
| `plan` | `costs-table1` | none: no bench subcommand or report step runs this driver | `value_bytes`, `rows`, `columns` (all informational; the recipe is kept because every sweep field is hashed and the shipped hashes are frozen, D83) |

Every sweep field is hashed, so editing an informational field changes the recipe hash and
nothing else; the bench does not act on it. `[checks] present/absent` of a keyword recipe
are read the same way: the bench refuses a recipe whose counts are not the 16 and 16 of
its self-check (D40).

## Adapter expressions

```text
expr   := ident [ '{' [ params ] '}' ] [ '(' expr ')' ]
params := param { ',' param }          param := ident '=' value
value  := int | float | bool | string | ident | '?' | 'auto'
        | ident '(' [ value { ',' value } ] ')'
int    := [ '-' ] digit { [ '_' ] digit }
```

`bff{}` is `bff`. Digits may be separated by single underscores (`1_000`, as in TOML); the printed form never has
them.

A leaf has no `( )`; a compiler needs one inner expression. Policy parameters go on the
compiler, structure parameters on the leaf; a misplaced one is answered with, for
example, "`eta` belongs to `anylane`". Whitespace is free, and the printed form is
canonical (`parse(print(e)) == e` for every tree the parser produces, and for any hand-built tree whose
identifiers fit the grammar and whose floats are finite). `?` is a hole (an error in `run`). `auto` is
resolved per PIR flavor: `simple` gives `rho=fit_square(0.99), l0=0`; `frodo` gives
`rho=target_load(0.99,0.0025,8), l0=4`.

| id | kind | parameters (default) |
|---|---|---|
| `bff` | leaf | `arity` 3 or 4 (3), `f` 1 to 64 (64; the same range on every leaf) |
| `ribbon` | leaf | `beta` 32, 64, 128 or 256 (128; 32 only under a lane compiler), `f` |
| `scf` | leaf | `arity` 2 to 8 (4), `bucket` 1 to 4 (1), `sizing` (required, D45), `f`, `grow` (off; printed only when `true`) |
| `pla` | leaf | `eps` 0 to 4096 (4), `f` |
| `hashbins` | leaf | `mean_load` (required), `f` |
| `mphf` | leaf | `algo` phast or fmph (phast), `f` |
| `toy-bff`, `toy-ribbon-lane` | leaf, mock recipes | `toy-bff` as `bff`; `toy-ribbon-lane` takes `beta` 1 to 4096 (128) and ignores it, `f` |
| `interleave`, `stack`, `onelane`, `single` | compiler | none |
| `wholerows` | compiler | `shape` kpir or tight (required), `slack` -1 to 64 (1 for kpir, 0 for tight, D46; -1 means the same as omitted) |
| `anylane` | compiler | `eta` (4), `l0` (auto), `rho` (auto) |
| `hashlane` | compiler | `lanes` (required) |
| `firstfit` | compiler | `cap` 0 to 2^20 (none; 0 means the same as omitted) |

The grammar and the registry state one range per parameter (`crates/tools/catalogue/tests/ranges.rs`
checks that they agree, for the PIR parameters `kappa` and `n` too), and `why-not` refuses what
the build refuses.

Function values (D66): `fit_square(fill)`, `target_load(load, step, max_retries)`,
`explicit(rho)` for `rho`; `pow2_load(load)` and `from_num_items` for `sizing`. In the
canonical form a whole float prints as an integer, also inside a function value.

## Result schema

`keyword_pir_recipe::result` defines the JSON sidecar (`keyword-pir/result/v1`) and the
CSV columns. `schema/{answer,setup,params,expansion,appb}.v1.toml` list the columns of the
five bench CSVs (`appb` is the count of Appendix B, `result::appb_columns`). The files are
generated: `KWPIR_BLESS=1 cargo test -p keyword-pir-recipe --test result_schema` rewrites them,
and without it the test fails unless each file equals the generated text. The `table` column
takes `t2`, `t3`, `setup`, `exp` or `dev`, written by the bench as a string. The CLI `run`
writes the JSON sidecar only (`--out`), no CSV; its provenance block is filled from the
`KWPIR_*` variables the bench reads (`KWPIR_RUN_ID`, `KWPIR_GIT_COMMIT`, `KWPIR_MACHINE`,
`KWPIR_CPU`, `KWPIR_RUSTC`, `KWPIR_RUSTFLAGS`), `unknown` where one is unset, and the clock.

# keyword-pir-zoo

The typed visitor dispatcher: every recipe of `recipes/` becomes a monomorphic `KeywordPir` value, so the
paper's rows and the CLI zoo share machine code and the timed call is the typed `K::answer`.

- `recipes`: the `recipes/*.toml` files, embedded at compile time.
- `params`: recipe values mapped onto plugin constructors.
- `arms`: `dispatch`, the arm table, the `KeywordVisitor` and `BenchKeyword` traits.
- `workload`: the one synthetic store (`workload = "synthetic"`) of the bench and the CLI.
- `pins`: the pinned facts of a built shape and the one drift check of the bench and the CLI.

Feature `mock` adds the four MockPir arms of the `tiny-*` recipes; they are INSECURE and their rows carry
`insecure = 1`. See `docs/zoo.md` for the list of recipes. Provenance: `NOTICE.md`, `ported.lock`.

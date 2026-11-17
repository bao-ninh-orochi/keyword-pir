# NOTICE: keyword-pir-rms24

Files ported from another repository (Apache-2.0). Each file starts with a `PORTED-FROM` header whose `Changed:`
lines list every edit; `ported.lock` records the source commit and the body hash. No file is verbatim.

Source: `keewoolee/rms24-plinko-spec` (<https://github.com/keewoolee/rms24-plinko-spec>), directory `pir/rms24/`,
commit `864051e4ffa53b41d2988714829f703370722f92`, licence Apache-2.0. The repository's `LICENSE` is the unmodified
Apache-2.0 text, whose copyright line is still the template (`Copyright [yyyy] [name of copyright owner]`), and the
source files carry no copyright header: there is no upstream copyright line to reproduce. The repository's author
(git history) is Keewoo, `keewoolee`. The spec is a Python reference implementation of the scheme of Ren, Mughees and
Sun, "Simple and Practical Amortized Sublinear Private Information Retrieval using Dummy Subsets" (ACM CCS 2024,
ePrint 2023/1072). Its README states that the `pir/` core is human-reviewed and that `demo.py` and `tests/` are
AI-generated and unreviewed; only the core is ported and the tests are not.

| File | Source (`pir/rms24/`) | Changes |
|---|---|---|
| `src/params.rs` | `params.py` | typed `Error`s; checked `u64`/`u32` arithmetic; `block_size <= 2^16` (`u16` offsets); hint counts bounded; `padded_entries`; default backup hints `ceil(num_reg_hints / 2)` (the paper's, not the spec's `num_reg_hints`) |
| `src/utils.rs` | `utils.py` | PRF key drawn from the caller's `rng`, redacted `Debug`; `xor_bytes` in place; slices instead of lists; known-answer tests |
| `src/messages.rs` | `messages.py` | `Query` and `Response` implement `Wire` (`u16` offsets); `EntryUpdate` not ported |
| `src/server.rs` | `server.py` | flat packed database; one query per call; the query is validated before it indexes anything; `update_entries` not ported |
| `src/client.rs` | `client.py` | `rng`-driven randomness; hints with ids (a colliding hint is replaced, not left invalid); batch `query`/`extract`/`replenish_hints` become `query` and `recover`; `RuntimeError`s become typed errors; `update_hints` not ported |

Not ported: `utils.zero_entry` (a `vec![0; n]`), the `keyword_pir/` and `plinko/` directories of the spec, `demo.py`,
`tests/`. Written here, not ported: `src/pir.rs` (the `IndexPir` wrapper), `src/pack.rs` (bit packing of cells),
`src/protocol_tests.rs`, `tests/`. The authors' C++ implementation `renling/S3PIR` has no licence: it was read to
cross-check the algorithm, and nothing was copied from it.

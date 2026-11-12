# keyword-pir-template-pir

**Template, insecure, not for use.** A minimal index PIR to copy when you add a real one
(`CONTRIBUTING.md`, "How to add an index PIR").

`TemplatePir` implements `IndexPir` and nothing else. It is a plaintext PIR: the query
carries the index in the clear, the answer is the requested cell. It has the shape of a
real scheme (`Public`, `Query` and `Answer` implement `Wire`, `QueryState` stays on the client; `plan` and
`plan_for` agree; setup is a pure function of the seed) so that
`tests/conformance.rs` can run `index_pir_conformance!` on it.

This crate is deliberately **not** registered anywhere: it lives in a `_`-prefixed directory, which plugin discovery skips, and appears in no catalogue
and no zoo. Your copy needs a normal directory name and a `declare_index_pir!` line in the catalogue once it is real.

```
cargo test -p keyword-pir-template-pir
```

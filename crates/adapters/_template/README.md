# keyword-pir-template-adapter

**Template, not for use.** A minimal adapter to copy when you add a real one
(`CONTRIBUTING.md`, "How to add an adapter").

`TemplateAdapter` is a one-probe hash-to-bins adapter: one public hash sends a key to one of
`n_bins` bins, a bin is a cell of `capacity` payload slots, and an encode whose bins overflow
is retried under another derived seed. It implements `Adapter` and `PickDecode` (decode picks
the slot whose fingerprint matches) and nothing else, so `tests/conformance.rs` runs
`adapter_conformance!` and `pick_decode_conformance!`. For a production bins adapter see
`keyword-pir-bins`.

This crate is deliberately **not** registered anywhere: it lives in a `_`-prefixed directory, which plugin discovery skips, and appears in no catalogue
and no zoo. Your copy needs a normal directory name and a `declare_adapter!` line in the catalogue once it is real.

```
cargo test -p keyword-pir-template-adapter
```

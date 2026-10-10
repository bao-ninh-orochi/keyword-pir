# keyword-pir-template-adapter

**Template, not for use.** A minimal adapter to copy when you add a real one
(`CONTRIBUTING.md`, "How to add an adapter").

`TemplateAdapter` is a one-probe hash-to-bins adapter: one public hash sends a key to one of
`n_bins` bins, a bin is a cell of `capacity` payload slots, and an encode whose bins overflow
is retried under another derived seed. It implements `Adapter` and `PickDecode` (decode picks
the slot whose fingerprint matches) and nothing else, so `tests/conformance.rs` runs
`adapter_conformance!` and `pick_decode_conformance!`. For a production bins adapter see
`keyword-pir-bins`.

This crate is deliberately **not** registered anywhere: it carries no
`[package.metadata.keyword-pir] plugin = true`, appears in no catalogue and no zoo.
Your copy must add that metadata (and a `declare_adapter!` line) once it is real.

```
cargo test -p keyword-pir-template-adapter
```

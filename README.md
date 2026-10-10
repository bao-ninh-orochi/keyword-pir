# keyword-pir

A Rust framework in which a keyword PIR scheme is assembled from three parts:

> **keyword PIR = construction x index PIR x adapter**

- an **index PIR** (v1: FrodoPIR and SimplePIR over LWE),
- an **adapter** that turns a key-value store into a relaxed database an index PIR can
  serve (v1: binary fuse filters, the Ribbon family, d-ary segmented cuckoo filters,
  PLA, hash-to-bins, MPHF),
- one of the paper's four **generic constructions** (generic, partite, homomorphic,
  linear), whose type bounds are the paper's fit conditions.

It is the artifact of the CSF 2027 paper "Aligning Probes with Answers: Keyword PIR
at the Cost of Index PIR". Status: **scaffolding** (every crate is an empty
skeleton); see `docs/design.md` for the design and `docs/decisions.md` for the
binding decision log.

## Layout

```
crates/
  core/{hash,core}        leaf hashing; cell types, traits, errors
  pir/lwe                 FrodoPIR / SimplePIR
  adapters/{bff,ribbon,scf,pla,bins,mphf}
  compose/compose         compilers, the four reductions, bounds and costs
  dev/testkit             MockPir, toy adapters, conformance macros
  tools/{recipe,zoo,erased,registry,catalogue,cli}
  bench/bench             measurement contract and benchmarks
  facade/keyword-pir      prelude re-exports
docs/                     design, decision log, math pages, testing notes
scripts/                  CI checks and (later) reproduction scripts
```

## Build

The toolchain is pinned to Rust 1.85.0 in `rust-toolchain.toml`.

```
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --all-features
cargo deny check
```

## Reproducing the paper

`REPRODUCIBILITY.md` and `scripts/reproduce-paper.sh` arrive with the bench PRs.

## License

Apache-2.0 (see `LICENSE`). Provenance of ported code is in `NOTICE` and the
per-crate `NOTICE.md` files.

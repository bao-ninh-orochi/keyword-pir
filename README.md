# keyword-pir

A Rust framework in which a keyword PIR scheme is assembled from an **index PIR**, an
**adapter** and one of the paper's **generic constructions**. It is the artifact of the
CSF 2027 paper "Aligning Probes with Answers: Keyword PIR at the Cost of Index PIR": the
framework regenerates the paper's tables, and the same code runs typed (for the numbers) and
erased (for the command line).

## The triple model

> **keyword PIR = construction x index PIR x adapter**

- an **index PIR** serves one cell of an array by index (v1: FrodoPIR and SimplePIR over LWE);
- an **adapter** turns a key-value store into such an array and says which cells a key needs
  (v1: binary fuse filters, the Ribbon family, d-ary segmented cuckoo filters, PLA,
  hash-to-bins, MPHF);
- one of four **constructions** (generic, partite, homomorphic, linear) combines them; their
  type bounds are the paper's fit conditions, so an invalid combination is a compile error
  that names the fix.

Compilers (`Interleave`, `Stack`, `OneLane`, `WholeRows`, `LanePlacement`) lay one adapter out
for another construction. `docs/design.md` has the model, the data flow of one query and the
table from paper objects to code.

## Crate map

```
crates/
  core/{hash,core}        leaf hashing; cells, codec, Wire, traits, bounds, lane placement
  pir/lwe                 FrodoPIR and SimplePIR (verbatim kernel)
  pir/_template           insecure template index PIR to copy (registered nowhere)
  adapters/{bff,ribbon,scf,pla,bins,mphf}
  adapters/_template      template adapter to copy (registered nowhere)
  compose/compose         compilers, the four reductions, bounds and costs
  dev/testkit             MockPir, toy adapters, conformance macros, statistics
  tools/{recipe,zoo,erased,registry,catalogue,cli}
  bench/bench             measurement contract, benches, report
  facade/keyword-pir      facade: `keyword_pir::prelude`
recipes/                  the paper's variants as TOML
docs/                     design, decisions, math pages, parameters, testing, bench
scripts/                  CI checks, smoke test, paper reproduction
```

## Quick start

The toolchain is pinned to Rust 1.85.0 in `rust-toolchain.toml`.

```
cargo build --workspace
cargo test --workspace --all-features
cargo run -p keyword-pir-cli --release -- zoo
cargo run -p keyword-pir-cli --release -- run lanepir-s@256 --m 20000 --keys 32
```

`zoo` lists the named variants (`lanepir-s@256`, `kpir-kvs-f@1024,d4`, ...); `run` builds one at
the recipe's own scale unless `--m` is given (10^6 pairs for a paper recipe: minutes and
gigabytes, so pass a small `--m` as above for a quick check), checks present and absent keys and
the composition identities, and prints indicative timings (never contract numbers). `trace`
defaults to at most 20 000 pairs. Other commands: `list`, `show`, `matrix`, `why-not`,
`explain`, `explain-expr`, `estimate` (plan only), `trace`, `docs`. `expansion`, `bench` and
`reproduce` are not CLI commands: use `keyword-pir-bench` and `scripts/reproduce-paper.sh`.

The full local gate (what CI runs) is in `CONTRIBUTING.md`. Adding a PIR or an adapter starts
from the template crates and is described there too.

## Reproducing the paper

`REPRODUCIBILITY.md` describes the measurement contract, the machine, and
`scripts/reproduce-paper.sh` (`--dev` rehearses it in minutes). The ID-to-CSV map is
`docs/paper-numbers.md`; the claim-to-test map is `docs/math.md`.

## Status

Version 1 is complete: the two LWE index PIRs, six adapters, the four constructions with their
compilers, the recipes and typed zoo, the bench and report, the erased layer and registry,
the claim pages and the conformance suites. Deferred, with the reason each is non-breaking in
`implement-design/14-future-extensions.md`: Spiral and Respire, client-preprocessing PIRs
(Piano, Plinko), hintless PIRs, two-server PIRs, the shared-secret Sigma_hom, weighted queries,
updatable and batch keyword PIR, `HashedLanes` and `HashedSlots`, a RecSplit MPHF, Python and
WASM bindings.

This is research code. It has not been audited (see `SECURITY.md`), and the security smoke tests
are sanity checks, not proofs.

## License

Apache-2.0 (see `LICENSE`). Provenance of ported code is in `NOTICE` and the per-crate
`NOTICE.md` files.

# keyword-pir

A Rust framework in which a keyword PIR scheme is assembled from an **index PIR**, an
**adapter** and one of the paper's **generic constructions**. It is the artifact of the
CSF 2027 paper "Aligning Probes with Answers: Keyword PIR at the Cost of Index PIR": the
framework reproduces the paper's Tables II to V from the archived AWS run (`results/aws-20261011`,
`keyword-pir-bench report --verify`), and the same code runs typed (the zoo, used by the bench
and by `run` and `trace` where a typed arm exists) and erased (the registry and the rest of the
command line).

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
`reproduce` are not CLI commands: use `keyword-pir-bench`, `scripts/cloud/run-set.sh` and `scripts/reproduce-paper.sh`.

The full local gate (what CI runs) is in `CONTRIBUTING.md`. Adding a PIR or an adapter starts
from the template crates and is described there too.

## Reproducing the paper

`REPRODUCIBILITY.md` describes the measurement contract and the AWS run that produced the
paper's numbers (`scripts/cloud/run-set.sh`: one session of one instance type, the framework's
own implementations for every scheme). `keyword-pir-bench report` produces Tables II to V from
`results/aws-20261011`, and `docs/paper-numbers.md` maps every ID to its CSV column. The optional
two-session pipeline `scripts/reproduce-paper.sh` (`--dev` rehearses it in minutes) and the
authors' baselines are cross-checks, not part of that run. The claim-to-test map is `docs/math.md`.

## Status

Version 1 is complete: the two LWE index PIRs, six adapters, the four constructions with their
compilers, the recipes and typed zoo, the bench and report, the erased layer and registry,
the claim pages and the conformance suites. Deferred (the list is `docs/decisions.md`, Part 3; the
longer rationale lived in a design document that is not part of this repository): Spiral and Respire, client-preprocessing PIRs
(Piano, Plinko), hintless PIRs, two-server PIRs, the shared-secret Sigma_hom, weighted queries,
updatable and batch keyword PIR, `HashedLanes` and `HashedSlots`, a RecSplit MPHF, Python and
WASM bindings.

This is research code. It has not been audited (see `SECURITY.md`), and the security smoke tests
are sanity checks, not proofs.

## License

Apache-2.0 (see `LICENSE`). Provenance of ported code is in `NOTICE` and the per-crate
`NOTICE.md` files.

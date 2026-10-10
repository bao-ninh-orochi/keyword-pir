# Benchmark machine

Three blocks: the two **paper VMs** (the machine every contract-conforming
`answer`, `setup` and baseline number is measured on) and the **development
machine** (used for tests, pipeline rehearsals and day-to-day iteration; its
timings are never paper numbers). Each block is the output of
`scripts/machine-info.sh --markdown`, pasted verbatim. Every CSV row also names
its own `machine` and `target_features` column, so a number is never separated
from the hardware that produced it: this page is a convenience summary, not the
provenance record. See `docs/paper-numbers.md` section 1 for what
"contract-conforming" checks and `REPRODUCIBILITY.md` for how a block is
produced.

Each block records: OS and kernel; CPU model; cores; memory; L1d, L2 and L3
cache sizes; the DMI vendor and product name (on Google Compute Engine, `Google
Google Compute Engine`); the transparent-huge-pages mode; `rustc -V`, `cargo -V`,
the effective `RUSTFLAGS` (expected: none) and `target_features`; the capture
date and the repository's git commit.

## The paper machine

Project `risepir-poc`, zone `us-central1-c`, **two** `n2d-standard-8` VMs
(`kwpir-a` runs Table II, the expansion study and Appendix B; `kwpir-b` runs
Table III, the setup times and the authors' code), AMD EPYC 7B12, 8 vCPU, 31 GiB,
Ubuntu 24.04, 200 GB pd-ssd, deleted after use. Both run from the same git tag
(`paper-run-1`) with Rust 1.85.0 and empty `RUSTFLAGS`. The project VM
`risepir-c3d` is not part of this work and is never touched.

**Why the sessions differ.** Two VMs of one type are two samples of a shared
host: the same binary differs between them by a few percent on the square shape
(cache-resident) and by up to 20 percent on the tall one (memory-bound), as the
paper says. `lanepir-*` runs on both VMs (Table II on `kwpir-a`, Table III on
`kwpir-b`), so its two times differ by that much. A native row and the
authors'-code row it is compared with always run in one session (`kwpir-b`), so
the drift table has no such allowance.

### `kwpir-a` (Table II)

Not yet captured. Run `scripts/cloud/provision.sh --verify` on the VM, which
prints `scripts/machine-info.sh --markdown`, and paste it here.

### `kwpir-b` (Table III, setup, baselines)

Not yet captured. Same command.

## Development machine

- **OS and kernel**: macOS 27.0.1 (build 26A434), kernel 27.0.0
- **CPU model**: Apple M1
- **Cores (physical / logical)**: 4 Performance + 4 Efficiency physical / 8 logical
- **Memory**: 16 GiB
- **L1d cache**: 128 KiB (performance cores)
- **L2 cache**: 12288 KiB (performance cores)
- **L3 cache**: n/a (no discrete L3 on Apple Silicon; a shared system-level cache instead)
- **DMI product name / instance type**: n/a (Darwin has no DMI or instance-type concept)
- **Transparent huge pages**: n/a (Darwin has no configurable transparent-huge-pages mode)
- **rustc**: rustc 1.85.0 (4d91de4e4 2025-02-17)
- **cargo**: cargo 1.85.0 (d73d2caf9 2024-12-31)
- **RUSTFLAGS**: none
- **target_features**: neon
- **Captured (UTC)**: 2026-10-10T12:46:42Z
- **git commit**: 4542e4083896 (the commit of `main` the capture was made on)

On this machine the kernel's per-width dispatch (`R` of `block_pass::<R>`)
differs from x86_64, and its 128 KiB L1d changes which shapes stay cache
resident; the M1 numbers are therefore not comparable with the EPYC ones. They
are used for the same-session parity A/B against LanePIR at `13b6a5a`
(`REPRODUCIBILITY.md`, section 7) and for pipeline rehearsals only.

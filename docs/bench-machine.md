# Benchmark machine

Two blocks: the **paper machine** (the two AWS instances every contract-conforming `answer` and `setup` number of
the paper was measured on) and the **development machine** (used for tests, pipeline rehearsals and day-to-day
iteration; its timings are never paper numbers). The paper-machine blocks are the `machine.md` files the run
captured (`scripts/machine-info.sh --markdown`), pasted verbatim from `results/aws-20261011`; the development block
is the same command on that machine. Every CSV row also names its own `machine` and `target_features` column, so a
number is never separated from the hardware that produced it: this page is a convenience summary, not the provenance
record. See `docs/paper-numbers.md` section 1 for what "contract-conforming" checks and `REPRODUCIBILITY.md` for
how a block is produced.

Each block records: OS and kernel; CPU model; cores; memory; L1d, L2 and L3 cache sizes; the DMI vendor and product
name (on EC2, `Amazon EC2 r7a.xlarge`); the transparent-huge-pages mode; `rustc -V`, `cargo -V`, the effective
`RUSTFLAGS` (expected: none) and `target_features`; the capture date and the repository's git commit.

## The paper machine

Two AWS EC2 `r7a.xlarge` instances (AMD EPYC 9R14, 4 vCPU, 31 GiB usable, `us-east-1`), Ubuntu 24.04.5 LTS, both
run from the signed tag `aws-run-1` (commit `d431734d555b`) with Rust 1.85.0 and empty `RUSTFLAGS`. Instance A ran
the `answer` set and then the `setup-256` set; instance B ran the `setup-1024` set. All times of `Answer` therefore
come from one session on instance A, and the setup times at 256 B from a later session of the same instance, as the
paper says. Two instances of one type are two samples of a shared host, so the same binary can differ between them
by a few percent on the cache-resident shapes and by more on the memory-bound ones; a comparison never mixes rows of
two sessions.

### Instance A (`answer`, `setup-256`)

The block captured at the start of the `answer` set; the block of `setup-256` differs only in the capture time
(2026-10-11T09:34:42Z).

- **OS and kernel**: Ubuntu 24.04.5 LTS 7.0.0-1014-aws
- **CPU model**: AMD EPYC 9R14
- **Cores (physical / logical)**: 4 physical / 4 logical
- **Memory**: 31 GiB
- **L1d cache**: 128 KiB (4 instances)
- **L2 cache**: 4 MiB (4 instances)
- **L3 cache**: 16 MiB (1 instance)
- **DMI product name / instance type**: Amazon EC2 r7a.xlarge
- **Transparent huge pages**: madvise
- **rustc**: rustc 1.85.0 (4d91de4e4 2025-02-17)
- **cargo**: cargo 1.85.0 (d73d2caf9 2024-12-31)
- **RUSTFLAGS**: none
- **target_features**: sse2
- **Captured (UTC)**: 2026-10-11T08:31:55Z
- **git commit**: d431734d555b

Every CSV row names its own `machine` and `target_features` column.

### Instance B (`setup-1024`)

- **OS and kernel**: Ubuntu 24.04.5 LTS 7.0.0-1014-aws
- **CPU model**: AMD EPYC 9R14
- **Cores (physical / logical)**: 4 physical / 4 logical
- **Memory**: 31 GiB
- **L1d cache**: 128 KiB (4 instances)
- **L2 cache**: 4 MiB (4 instances)
- **L3 cache**: 16 MiB (1 instance)
- **DMI product name / instance type**: Amazon EC2 r7a.xlarge
- **Transparent huge pages**: madvise
- **rustc**: rustc 1.85.0 (4d91de4e4 2025-02-17)
- **cargo**: cargo 1.85.0 (d73d2caf9 2024-12-31)
- **RUSTFLAGS**: none
- **target_features**: sse2
- **Captured (UTC)**: 2026-10-11T08:32:01Z
- **git commit**: d431734d555b

Every CSV row names its own `machine` and `target_features` column.

### The earlier GCP plan

The plan before the AWS run used two GCP `n2d-standard-8` VMs (AMD EPYC 7B12). It was dropped for the paper run
(D115) and no block of it was ever captured; `scripts/cloud/provision.sh` still accepts that CPU without a warning.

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
(`REPRODUCIBILITY.md`, section 7), an optional author step, and for pipeline rehearsals only.

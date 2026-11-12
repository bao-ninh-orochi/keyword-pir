# aws-20261011: the AWS paper run

The measurements of the CSF 2027 paper, taken on 2026-10-11 on two AWS EC2 r7a.xlarge instances
(AMD EPYC 9R14, 4 vCPU, 31 GiB, Ubuntu 24.04, rustc 1.85.0, empty RUSTFLAGS), from the signed tag
`aws-run-1` (commit `d431734d555b`) with `scripts/cloud/run-set.sh` (D115). Archived as measured:
nothing in this directory is regenerated or edited, apart from the two derived files below.

| Directory | Set | VM | run_id |
|---|---|---|---|
| `kwpir-a/aws-answer` | `answer`, 26 variants, `answer.csv` | A | `20261011T083155Z-ip-172-31-38-195` |
| `kwpir-a/aws-setup-256` | `setup-256`, 13 variants, `setup.csv` | A | `20261011T093442Z-ip-172-31-38-195` |
| `kwpir-b/aws-setup-1024` | `setup-1024`, 13 variants, `setup.csv` | B | `20261011T083201Z-ip-172-31-32-138` |

The layout is the one the run produced: one directory per set, named after the instance
(`kwpir-a`, `kwpir-b`) and the set. `REPRODUCIBILITY.md` shows `results/aws-a` and `results/aws-b`
as the directories a new run would use. Each set directory holds the CSV, `machine.md`, `run.json`,
`toolchain.txt`, `run_id`, `run-set.log` and `run-set.done`.

Not archived: Criterion's own cache (`criterion/`, about 830 KB, git-ignored).

## Derived files

- `summary.md`: the CSVs as one table per value size, made by `scripts/summarize-run.py`.
- `SHA256SUMS`: sha256 of every file here except itself, one line per file.

Both are made by one command, and checked by another that changes nothing:

```
scripts/archive-run.sh results/aws-20261011           # rewrite summary.md and SHA256SUMS
scripts/archive-run.sh --check results/aws-20261011   # verify every file, the list, and summary.md
```

`shasum -a 256 -c SHA256SUMS` (run in this directory) verifies the files directly. The checksums of
the three CSVs are the ones the run's first `SHA256SUMS` recorded.

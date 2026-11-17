# Lattice-security estimates for keyword-pir (decision D145)

`estimate.py` re-computes the security of every lattice parameter set that keyword-pir ships, with the official
[malb/lattice-estimator](https://github.com/malb/lattice-estimator). `results.md` holds the numbers it produced
(and the threshold grids behind the chosen parameters) and `results.json` the raw data. The script needs Sage and
runs for tens of minutes: it is a record for readers, not part of the build, and CI does not run it. D145 in
`docs/decisions.md` makes this record the yardstick: `PirInfo.security` claims 128 bits only for parameters listed here.

## Yardstick (D145; decision P10, author, 2026-11-17)

- **"128-bit" = the FULL estimator**: the minimum over all attacks (usvp, bdd, bdd_hybrid, bdd_mitm_hybrid, dual,
  dual_hybrid, bkw, arora-gb) under the estimator's default cost model (`RC.MATZOV`, shape model GSA) is **>= 128**.
- **Margin rule (lead)**: pick the smallest grid value whose minimum is **>= 128.5** (absorbs estimator granularity and
  small version differences; the paper values of Spiral/Respire/YPIR came from older commits and sit at 128.0 +- 0.1).
- Core-SVP (`RC.ADPS16`, 0.292*beta, via `LWE.estimate.rough`) is printed next to the minimum for reference only; it is
  NOT the gate.
- Verdict printed per set: `PASS` (>= 128.5), `OK` (>= 128 but below the margin), `FAIL` (< 128).
- After choosing a parameter, re-check correctness (failure probability delta <= 2^-40) separately: this script
  does not model noise.

## Reference versions

| item | value |
|---|---|
| lattice-estimator | commit `7d59f866655362ea8eab803dbc833710c2bc362a` (2026-11-09, merge of PR #245); the script warns if the checkout differs |
| SageMath | 10.7 (conda-forge `sage` 10.7, `sagelib` 10.7) |
| Python | 3.11.18 |
| fpylll | 0.6.4, numpy 2.4.6, libcxx 21.1.8 |
| machine | Apple M1, macOS (arm64); the numbers are machine independent |
| sanity check | `LWE.estimate.rough(schemes.Kyber512)`: usvp 2^118.6 (the estimator's own doctest value) |

## Install (no system Sage needed)

```sh
brew install micromamba                                   # Homebrew-core formula (micromamba 2.10.0 used)
export MAMBA_ROOT_PREFIX=$PWD/mamba-root
micromamba create  -y -p $PWD/env -c conda-forge sage python=3.11
micromamba install -y -p $PWD/env -c conda-forge "libcxx<22"   # the solver may pick libcxx 23, with which libntl fails to load
git clone https://github.com/malb/lattice-estimator lattice-estimator
git -C lattice-estimator checkout 7d59f866655362ea8eab803dbc833710c2bc362a
```
(The env is about 4.5 GB; keep it outside the repository. `passagemath` pip wheels were not needed.)

## Run

```sh
export PATH=$PWD/env/bin:$PATH                            # Sage needs Singular on PATH
export LATTICE_ESTIMATOR=$PWD/lattice-estimator
env/bin/python estimate.py                                # every shipped set (about 20-30 min on an M1, one at a time)
env/bin/python estimate.py --list                         # the sets and their sources
env/bin/python estimate.py --only doublepir_n1088,respire_ring1_std4.5 --skip-slow
env/bin/python estimate.py --json out.json                # machine-readable results
env/bin/python estimate.py --custom '{"name":"spiral_try","n":2048,"q":2251799271682049,
      "xs":{"t":"sparse","p":256,"m":256},"xe":{"t":"dg","std":2.553},"m":"oo"}' --no-shipped
```
Each attack runs in its own process with a timeout (`--timeout`, default 1200 s); `bkw` and `arora-gb` are capped at
`--slow-timeout` (default 60 s) because they are never competitive for these sets (2^275 and above; `TO` = cap hit).
Do not run other heavy jobs at the same time: the estimator is CPU bound.

## Sets that the repository ships (all in `SETS` at the top of `estimate.py`; change parameters only there)

| name | what | source | full estimator (min) | core-SVP |
|---|---|---|---|---|
| `frodopir_n1566` | LWE n=1566, q=2^32, ternary/ternary, m=2^20 | `crates/pir/lwe`, FrodoPIR default (D105); Arora-Ge limits m on one secret to <= 2^24 | 154.48 | 128.2 |
| `simplepir_n1275` | n=1275, q=2^32, error std 6.4, normal form, m=2^16 | `crates/pir/lwe`, SimplePIR default (D105); SimplePIR paper 4.2 | 153.05 | 128.2 |
| `doublepir_n1088` | n=1088, same LWE, m=2^17 (DoublePIR first level: >= 64 n columns) | `DoublePir::DEFAULT_LWE_DIM`, D145; the paper's n = 1024 gives 121.53 | 129.44 | 103.4 |
| `respire_ring1_std4.5` | RLWE d1=2048, q1=268369921*249561089, secret U[-7,7], error std 4.5 (width 11.28) | Respire error width (PR #347); Respire paper 4.1 has width 9.9 (std 3.95): 127.97, below the gate | 128.77 | 101.0 |
| `respire_vec_std4.5` | vectorisation key, secret and error DG std 4.5 | `presets.rs` ties the secret width to the error width (PR #347) | 128.88 | 101.0 |
| `respire_ring2_d512_std110.0` | d2=512, q2=16760833, secret and error DG std 110 (width 275.7) | Respire ring 2 (PR #347); the paper's width 253.6 (std 101.2): 127.89 | 129.65 | 105.4 |
| `respire_ring2_d2048_q249857` | d2=2048, q2=249857, width 2.001 (std 0.798) | batch set of the upstream harness | 355.26 | 336.1 |
| `spiral_d4096_sp256` | RLWE d=4096, q=268369921*249561089, error width 6.4 (std 2.553), sparse ternary secret 256/256 | Spiral ring (follow-up PR `feat/spiral-128`); S0 row `v_sp_ii_d4096_sp256`; at d = 2048 the same set gives 118.33 and the paper's Gaussian secret 124.90 | 244.81 | 221.1 |
| `ypir_sp` | RLWE d=2048, q=268369921*249561089, secret and error DG std 6.4 (width 16.042421) | YPIR+SP (P16): the reference constants with the paper's Gaussian secret instead of the code's sparse ternary one (121.35); `study/ypir` of the Y2a report | 131.50 | 104.0 |

RMS24 and Plinko are not lattice based and have no entry: the RMS24 PRF is SHAKE-256 with a 256-bit key and the
statistical failure probability is at most 2^-128 at lambda = 178.

The thresholds that the chosen widths sit above (Respire std 4.3 and 106, DoublePIR n = 1088 as the smallest multiple of
64) are kept in the grid tables of `results.md`, section 2. The Spiral d = 4096 row was run with `--skip-slow`
(`bkw` and `arora-gb` are never competitive for these sets, 2^275 and above elsewhere in this record).

The existing FrodoPIR and SimplePIR claims (D105, core-SVP 128.2 bits at n = 1566 and n = 1275) also pass the full
estimator, at 154.5 and 153.1 bits: this is evidence for issue #161, which stays the author's to close.

## Conventions (easy to get wrong)

- A discrete Gaussian of **width** w (Spiral, Respire and YPIR papers: weight exp(-pi x^2 / w^2)) has **standard
  deviation w / sqrt(2 pi)**; the estimator takes the standard deviation. SimplePIR's "6.4" and keyword-pir's sampler are
  already standard deviations.
- Ring-LWE sets are estimated as plain LWE of dimension d (the estimator uses no ring structure), with m = oo samples
  unless stated; for every set here m between 4096 and oo changes nothing except Arora-Ge on bounded noise.
- A secret uniform mod q (SimplePIR) is estimated in normal form (secret ~ error). For Respire ring 1 the estimator itself
  applies the normal form (secret std 4.32 > error std), so U[-7,7] and the code's U[-7,6] give the same number.
- Spiral's secret is sparse ternary: 256 coefficients +1 and 256 coefficients -1 per polynomial (`SP(256, 256)`). YPIR+SP's
  secret is the paper's discrete Gaussian of the error's width (std 6.4), not the reference code's sparse ternary one.
- Not modelled: circular / key-dependent-message assumptions, noise (correctness), side channels.

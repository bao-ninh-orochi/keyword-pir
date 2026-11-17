# results.md -- numbers behind `estimate.py`

Estimator: malb/lattice-estimator `7d59f866655362ea8eab803dbc833710c2bc362a`, default cost model RC.MATZOV (GSA); sage 10.7, python 3.11.18.
rop = log2 of the attack cost; **min** = minimum over all attacks (the P10 gate: >= 128; margin rule: choose >= 128.5).
`TO` = bkw / arora-gb capped at 60 s (never competitive; they finished at 2^275 and above elsewhere); `oo` = no such attack.
"Core-SVP" = `LWE.estimate.rough` (RC.ADPS16, 0.292*beta), shown for reference only.

## 1. The shipped sets (output of `python estimate.py --json results.json`, raw data in `results.json`)

| set | n | q | m | usvp | bdd | bdd_hyb | bdd_mitm_hyb | dual | dual_hyb | bkw | arora-gb | **min** | core-SVP (rough) | verdict |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| frodopir_n1566 | 1566 | 4294967296 | 1048576 | 157.29 | 155.76 | 155.77 | 228.42 | 160.59 | 154.48 | 307.99 | 304.29 | **154.48** | 128.2 | PASS |
| simplepir_n1275 | 1275 | 4294967296 | 65536 | 154.85 | 153.05 | 153.06 | 313.41 | 158.06 | 158.25 | 371.26 | oo | **153.05** | 128.2 | PASS |
| doublepir_n1088 | 1088 | 4294967296 | 131072 | 131.05 | 129.44 | 129.46 | 246.31 | 133.88 | 134.37 | 338.66 | oo | **129.44** | 103.4 | PASS |
| respire_ring1_std4.5 | 2048 | 66974689739603969 | oo | 129.78 | 128.77 | 128.79 | 234.75 | 131.65 | 131.52 | n/r | n/r | **128.77** | 101.0 | PASS |
| respire_vec_std4.5 | 2048 | 66974689739603969 | oo | 129.80 | 128.88 | 128.90 | 237.97 | 131.65 | 131.61 | n/r | n/r | **128.88** | 101.0 | PASS |
| respire_ring2_d512_std110.0 | 512 | 16760833 | oo | 132.07 | 129.65 | 129.68 | 255.13 | 136.26 | 157.88 | n/r | n/r | **129.65** | 105.4 | PASS |
| respire_ring2_d2048_q249857 | 2048 | 249857 | oo | 372.92 | 369.44 | 369.45 | 999.25 | 386.02 | 355.26 | 449.25 | TO | **355.26** | 336.1 | PASS |
| spiral_d4096_sp256 | 4096 | 66974689739603969 | oo | 254.40 | 253.26 | 253.27 | 268.92 | 258.01 | 244.81 | n/r | n/r | **244.81** | 221.1 | PASS |
| ypir_sp | 2048 | 66974689739603969 | oo | 132.56 | 131.50 | 131.52 | 241.75 | 134.52 | 134.48 | n/r | n/r | **131.50** | 104.0 | PASS |

`n/r` = not run: the three re-run Respire rows (ring 1, vectorisation key, ring 2 at D2 = 512), the Spiral row and the YPIR+SP row were run
with `--skip-slow` (`bkw` and
`arora-gb` are never competitive for these sets: 2^275 and above wherever they finished). The first four rows and the
`respire_ring2_d2048_q249857` row come from the full run of the repository pack (all attacks, 60 s cap on `bkw` and
`arora-gb`); the rows of the changed sets were re-run with `estimate.py --only ... --skip-slow` on 2026-11-17 and agree with
the grid rows of section 2 and with the S0 row `v_sp_ii_d4096_sp256`. RMS24 is not lattice based: its PRF is SHAKE-256 with a
256-bit key and the statistical failure probability is at most 2^-128 at lambda = 178.

The `ypir_sp` row (YPIR+SP, P16: the reference constants with the paper's discrete Gaussian secret of std 6.4) was re-run on 2026-11-17 with `estimate.py --only ypir_sp --skip-slow` and reproduces the study's numbers (`agents/pir-zoo-1117/study/ypir/lattice/y2a-d2048_std6.4_Q1ref__*.json`, `reports/Y2a-ypir-params.md` section 2): the study's runs without the cap give `bkw` 2^524.1 (234 s) and `arora-gb` no finite cost (577 s) for the same set, and the finite `m = rho + 11 * 3 * 2048` of the workloads (86,016 to 401,408) gives the same numbers to the digit. The reference *code's* sparse ternary secret (256/256) with the same `q` and error gives 121.35 (S0 section 3.5), the Gaussian secret of std 2.553 (width 6.4) 124.90.

Reference points kept out of the shipped list: the paper's Spiral set at d = 2048 (the shipped set of earlier code) gives
118.33 (FAIL: usvp 120.29, bdd 119.34, dual 121.87, dual_hybrid 118.33; core-SVP 89.6) and 124.90 with the paper's Gaussian
secret; DoublePIR at the paper's n = 1024 gives 121.53. Section 2.7 has the d = 4096 variants.

## 2. Threshold grids (m = oo unless stated; all attacks except bkw / arora-gb)

### 2.1 Respire ring 1 (d1 = 2048, q1 = 268369921*249561089, secret U[-7,7], error std e; width = std * sqrt(2 pi))

| set | m | usvp | bdd | bdd_hyb | bdd_mitm_hyb | dual | dual_hyb | **min** | >=128 | >=128.5 |
|---|---|---|---|---|---|---|---|---|---|---|
| f2_rs1_err4.3_moo | oo | 129.51 | 128.56 | 128.57 | 241.63 | 131.36 | 131.33 | **128.56** | YES | YES |
| f2_rs1_err4.4_moo | oo | 129.53 | 128.64 | 128.65 | 244.05 | 131.36 | 131.33 | **128.64** | YES | YES |
| f2_rs1_err4.5_moo | oo | 129.78 | 128.77 | 128.79 | 234.75 | 131.65 | 131.52 | **128.77** | YES | YES |

Earlier grid points (S0 report): std 3.95 (width 9.9): 127.97; 4.0: 128.02; 4.2: 128.37; so **std 4.3 (width 10.78) is the smallest value >= 128.5**; the shipped value is std 4.5 (width 11.28, 128.77; PR #347, the lead chose it on the coarser grid).

### 2.2 Respire vectorisation key (RLWE_{d1, n_vec t_vec, q1}; the code ties the secret width to the error width)

| set | m | usvp | bdd | bdd_hyb | bdd_mitm_hyb | dual | dual_hyb | **min** | >=128 | >=128.5 |
|---|---|---|---|---|---|---|---|---|---|---|
| f2_rs1vec_err4.3_moo | oo | 129.51 | 128.56 | 128.57 | 241.63 | 131.36 | 131.33 | **128.56** | YES | YES |
| f2_rs1vec_err4.4_moo | oo | 129.77 | 128.72 | 128.73 | 234.28 | 131.65 | 131.52 | **128.72** | YES | YES |
| f2_rs1vec_err4.5_moo | oo | 129.80 | 128.88 | 128.90 | 237.97 | 131.65 | 131.61 | **128.88** | YES | YES |
| f2_rs1vec_s3.95_err4.5_moo | oo | 129.27 | 128.44 | 128.45 | 238.69 | 131.36 | 131.04 | **128.44** | YES | NO |

Note the last row: if only the error is raised to 4.5 and the secret stays at width 9.9 (std 3.95), the result is 128.44, **below** the margin; the secret width must be raised together with the error.

### 2.3 Respire ring 2 (D2 = 512, q2 = 16760833, secret and error DG std e)

| set | m | usvp | bdd | bdd_hyb | bdd_mitm_hyb | dual | dual_hyb | **min** | >=128 | >=128.5 |
|---|---|---|---|---|---|---|---|---|---|---|
| f2_rs2_512_err106.0_moo | oo | 131.25 | 128.83 | 128.85 | 251.57 | 135.40 | 156.16 | **128.83** | YES | YES |
| f2_rs2_512_err108.0_moo | oo | 131.76 | 129.23 | 129.23 | 251.83 | 135.69 | 157.02 | **129.23** | YES | YES |
| f2_rs2_512_err110.0_moo | oo | 132.07 | 129.65 | 129.68 | 255.13 | 136.26 | 157.88 | **129.65** | YES | YES |

Earlier: std 101.17 (width 253.6): 127.89; 105: 128.65. **std 106 (width 265.7) is the smallest grid value >= 128.5**; the shipped value is std 110 (129.65; PR #347).

### 2.4 SimplePIR / DoublePIR LWE (q = 2^32, std 6.4, normal form), m = 2^16 and 2^17

| set | m | usvp | bdd | bdd_hyb | bdd_mitm_hyb | dual | dual_hyb | **min** | >=128 | >=128.5 |
|---|---|---|---|---|---|---|---|---|---|---|
| f2_simple_n1088_m131072 | 131072 | 131.05 | 129.44 | 129.46 | 246.31 | 133.88 | 134.37 | **129.44** | YES | YES |
| f2_simple_n1088_m65536 | 65536 | 131.05 | 129.44 | 129.46 | 246.31 | 133.88 | 134.37 | **129.44** | YES | YES |
| f2_simple_n1152_m131072 | 131072 | 139.16 | 137.46 | 137.48 | 270.06 | 141.94 | 142.73 | **137.46** | YES | YES |
| f2_simple_n1152_m65536 | 65536 | 139.16 | 137.46 | 137.48 | 270.06 | 141.94 | 142.73 | **137.46** | YES | YES |
| f2_simple_n1216_m131072 | 131072 | 147.28 | 145.56 | 145.58 | 289.33 | 150.28 | 150.78 | **145.56** | YES | YES |
| f2_simple_n1216_m65536 | 65536 | 147.28 | 145.56 | 145.58 | 289.33 | 150.28 | 150.78 | **145.56** | YES | YES |

No dependence on m (the attacks use about 1.1-1.2 n samples). **n = 1088 is the smallest multiple of 64 >= 128.5 (129.44)**; n = 1024 gives 121.53.

### 2.5 Spiral / YPIR ring (d = 2048): modulus grid (error std 2.553; q a product of two NTT-friendly primes, p = 1 mod 4096)

`sp` = sparse ternary secret 256/256, `ga` = Gaussian secret (std 2.553). Found by `scripts/primes_search.py` (Sage `is_prime`): for each target
2^b the pair of distinct primes p1, p2 = 1 mod 4096, each within +-0.35 bit of 2^(b/2), with the largest product <= 2^b:

| target log2 q | q = p1 * p2 | p1 | p2 | log2 q | slack below 2^b (bits) |
|---|---|---|---|---|---|
| 50 | 1125899554521089 | 33533953 | 33574913 | 50.000000 | 4.5e-07 |
| 50.5 | 1592259682680833 | 36446209 | 43687937 | 50.499997 | 2.9e-06 |
| 51 | 2251799271682049 | 42311681 | 53219329 | 51.000000 | 3.5e-07 |
| 51.5 | 3184519922483201 | 51142657 | 62267393 | 51.499997 | 2.7e-06 |

(470-742 candidate primes per target; pairs with product within 3e-6 bit of 2^b exist for all four values; the estimates below use the
actual product q.)

| set | m | usvp | bdd | bdd_hyb | bdd_mitm_hyb | dual | dual_hyb | **min** | >=128 | >=128.5 |
|---|---|---|---|---|---|---|---|---|---|---|
| f2_ring_ga_log2q50.5_moo | oo | 140.58 | 139.57 | 139.58 | 273.00 | 142.80 | 142.21 | **139.57** | YES | YES |
| f2_ring_ga_log2q50_moo | oo | 142.23 | 141.08 | 141.10 | 275.26 | 144.37 | 143.78 | **141.08** | YES | YES |
| f2_ring_ga_log2q51.5_moo | oo | 137.54 | 136.57 | 136.58 | 260.04 | 139.65 | 139.21 | **136.57** | YES | YES |
| f2_ring_ga_log2q51_moo | oo | 139.18 | 138.03 | 138.05 | 260.88 | 141.08 | 140.49 | **138.03** | YES | YES |
| f2_ring_sp_log2q50.5_moo | oo | 133.59 | 132.62 | 132.63 | 160.55 | 135.75 | 131.01 | **131.01** | YES | YES |
| f2_ring_sp_log2q50_moo | oo | 134.98 | 134.00 | 134.02 | 162.62 | 137.18 | 132.28 | **132.28** | YES | YES |
| f2_ring_sp_log2q51.5_moo | oo | 130.84 | 129.91 | 129.92 | 157.41 | 133.03 | 128.60 | **128.60** | YES | YES |
| f2_ring_sp_log2q51_moo | oo | 132.21 | 131.25 | 131.27 | 159.36 | 134.47 | 129.76 | **129.76** | YES | YES |

At the sparse secret: log2 q = 51.5 gives 128.60 (>= 128.5), 51 gives 129.76; the previous grid had 52 at 127.25, so **the largest q meeting the
margin is about 2^51.5** (q = 51142657 * 62267393 = 3184519922483201).

### 2.6 Spiral / YPIR ring at q = 268369921*249561089 (about 2^55.9), error std in {40, 48, 56, 64}

| set | m | usvp | bdd | bdd_hyb | bdd_mitm_hyb | dual | dual_hyb | **min** | >=128 | >=128.5 |
|---|---|---|---|---|---|---|---|---|---|---|
| f2_ring_ga_q1_err40.0_moo | oo | 136.41 | 135.35 | 135.36 | 254.09 | 138.36 | 137.77 | **135.35** | YES | YES |
| f2_ring_ga_q1_err48.0_moo | oo | 137.23 | 136.09 | 136.11 | 260.25 | 139.23 | 138.63 | **136.09** | YES | YES |
| f2_ring_ga_q1_err56.0_moo | oo | 137.80 | 136.74 | 136.75 | 263.99 | 139.94 | 139.21 | **136.74** | YES | YES |
| f2_ring_ga_q1_err64.0_moo | oo | 138.36 | 137.34 | 137.36 | 265.90 | 140.51 | 139.91 | **137.34** | YES | YES |
| f2_ring_sp_q1_err40.0_moo | oo | 129.73 | 128.80 | 128.81 | 156.09 | 131.89 | 127.45 | **127.45** | NO | NO |
| f2_ring_sp_q1_err48.0_moo | oo | 130.52 | 129.53 | 129.54 | 157.09 | 132.46 | 128.07 | **128.07** | YES | NO |
| f2_ring_sp_q1_err56.0_moo | oo | 131.08 | 130.11 | 130.12 | 157.83 | 133.03 | 128.63 | **128.63** | YES | YES |
| f2_ring_sp_q1_err64.0_moo | oo | 131.63 | 130.63 | 130.65 | 158.39 | 133.61 | 129.19 | **129.19** | YES | YES |

Sparse secret: 40: 127.45 (fail); 48: 128.07 (>= 128 but below the margin); **56: 128.63 (smallest grid value >= 128.5)**; 64: 129.19.
Gaussian secret kept at std 2.553 (so the secret is smaller than the error; no normal form): >= 135 already at std 40.

### 2.7 Spiral ring: d = 2048 against d = 4096 (q = 268369921*249561089, error width 6.4 = std 2.553; S0 rows)

| set | m | usvp | bdd | bdd_hyb | bdd_mitm_hyb | dual | dual_hyb | **min** | >=128 | >=128.5 |
|---|---|---|---|---|---|---|---|---|---|---|
| d = 2048, sparse 256/256 (earlier shipped set) | oo | 120.29 | 119.34 | 119.35 | 144.46 | 121.87 | 118.33 | **118.33** | NO | NO |
| d = 2048, Gaussian secret (the paper's; S0 `spiral_paper_gauss_m4096`) | 4096 | 125.88 | 124.90 | 124.91 | 224.30 | 127.77 | 127.18 | **124.90** | NO | NO |
| v_sp_ii_d4096_sp256 (**shipped**) | oo | 254.40 | 253.26 | 253.27 | 268.92 | 258.01 | 244.81 | **244.81** | YES | YES |
| v_sp_ii_d4096_sp512 | oo | 257.20 | 255.97 | 255.98 | 303.46 | 260.74 | 249.29 | **249.29** | YES | YES |
| v_sp_ii_d4096_gauss | oo | 270.13 | 268.86 | 268.86 | 648.12 | 274.01 | 271.70 | **268.86** | YES | YES |

Raising the error or lowering q at d = 2048 reaches 128.5 only with std 56 or q <= 2^51.5 (sections 2.5 and 2.6); doubling the
ring dimension to 4096 gives 244.81 with the secret and error widths unchanged.

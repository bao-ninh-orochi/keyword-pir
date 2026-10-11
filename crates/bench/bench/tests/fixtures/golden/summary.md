# Report summary

## Sources

- Table II: `run-A`; run `20261012T080000Z-kwpir-a`, commit `abcdef012345`, machine `kwpir-a | AMD EPYC 7B12`
- Table III: `run-B`; run `20261013T080000Z-kwpir-b`, commit `abcdef012345`, machine `kwpir-b | AMD EPYC 7B12`
- results directory: `.`
- `params.csv`: `run-A`; `expansion.csv`, `appb.csv`: `run-A`; `setup.csv`, `baselines/`: `run-B`
- baselines: Both, session check: false

## Issues

None.

## Table II

| Row | Variant | work.q.a | cells (M) | query (kB) | answer (kB) | hint (MB) | time (ms) |
|---|---|---|---|---|---|---|---:|
| `T2-S-GEN` | `kpir-kvs-s@256,d3` | 3.3.3 | 3.39 | 196.6 | 194.6 | 82.7 | 148.8 |
| `T2-S-PART` | `ibff-s@256,d3` | 1.3.3 | 1.13 | 113.1 | 112.8 | 143.8 | 50.4 |
| `T2-S-LANE` | `lanepir-s@256` | 1.1.1 | 1.01 | 61.1 | 62.0 | 79.1 | 44.4 |
| `T2-F-GEN` | `kpir-kvs-f@256,d3` | 3.3.3 | 3.39 | 13566 | 2.82 | 1.47 | 223.4 |
| `T2-F-PART` | `ibff-f@256,d3` | 1.3.3 | 1.13 | 4522 | 2.82 | 4.42 | 71.1 |
| `T2-F-HOM` | `ibff-hom-f@256,d3` | 1.3.1 | 1.13 | 4522 | 0.94 | 4.42 | 71.1 |
| `T2-F-CHL` | `chalamet-layout-f@256` | 1.1.1 | 1.13 | 4522 | 0.94 | 1.47 | 74.1 |
| `T2-F-LANE` | `lanepir-f@256` | 1.1.1 | 1.01 | 1010 | 3.76 | 5.89 | 65.3 |

## Table III

| Row | Source | query (kB) | answer (kB) | hint (MB) | map (kB) | e | 256 B (ms) | 1 kB (ms) |
|---|---|---|---|---|---|---|---|---|
| `T3-KPI-S` | native | 61.3 | 72.4 | 92.3 | 311 | 1.180 | 49.9 | 253.9 |
| `T3-RISE-S` | native | 127.1 | 124.1 | 158.2 | 0 | 1.049 | 46.0 | 175.7 |
| `T3-LANE-S` | native | 61.1 | 62.0 | 79.1 | 0 | 1.009 | 42.9 | 165.0 |
| `T3-CHAL-F` | native | 4522 | 0.92 | 1.44 | 0 | 1.130 | 70.1 | 282.5 |
| `T3-RISE-F` | native | 4194 | 3.77 | 5.91 | 0 | 1.049 | 62.3 | 247.5 |
| `T3-LANE-F` | native | 1010 | 3.76 | 5.89 | 0 | 1.010 | 57.8 | 230.7 |

## Setup

| Variant | Trials | fit | place | solve | hint | total |
|---|---|---|---|---|---|---|
| `lanepir-f@1024` | 3 | about 20 s | about 36 s | about 54 s | 2 min | 4 min |
| `lanepir-f@256` | 3 | about 15 s | about 24 s | about 14 s | about 66 s | about 119 s |
| `lanepir-s@1024` | 3 | about 20 s | about 30 s | about 100 s | 5 min | 7 min |
| `lanepir-s@256` | 3 | about 25 s | about 33 s | about 20 s | 2 min | 3 min |

## Expansion

| Variant | L | seeds | e_min | e_mean | e_max |
|---|---|---|---|---|---|
| any-lane | 1 | 5 | 1.025612 | 1.036543 | 1.046405 |
| any-lane | 2 | 5 | 1.014976 | 1.017116 | 1.021508 |
| any-lane | 4 | 5 | 1.007820 | 1.012792 | 1.018416 |
| any-lane | 8 | 5 | 1.008928 | 1.010474 | 1.012792 |
| any-lane | 16 | 5 | 1.006592 | 1.009475 | 1.012288 |
| any-lane | 33 | 5 | 1.008018 | 1.009087 | 1.010394 |
| any-lane | 66 | 5 | 1.008216 | 1.008876 | 1.009404 |
| any-lane | 128 | 5 | 1.008512 | 1.009357 | 1.009792 |
| hash-lane | 1 | 5 | 1.025612 | 1.036543 | 1.046405 |
| hash-lane | 2 | 5 | 1.023226 | 1.029776 | 1.036468 |
| hash-lane | 4 | 5 | 1.025488 | 1.036686 | 1.056056 |
| hash-lane | 8 | 5 | 1.028544 | 1.032446 | 1.037432 |
| hash-lane | 16 | 5 | 1.028704 | 1.035322 | 1.041520 |
| hash-lane | 33 | 5 | 1.034418 | 1.038543 | 1.051281 |
| hash-lane | 66 | 5 | 1.032240 | 1.042589 | 1.053030 |
| hash-lane | 128 | 5 | 1.043840 | 1.050445 | 1.058688 |
| single | 1 | 5 | 1.025612 | 1.036543 | 1.046405 |

## Drift

See `drift.md`.

- KPI-S: OK
- RISE-S: OK
- RISE-F: OK
- CHAL-F: EXPLAINED

## Rows left out of the tables

None.

## Prose claims

PASS: 224   DIFFERS: 0   PROSE: 16   NEW: 59   NOT RUN: 6   

| ID | Computed | Paper today | Result | main.tex |
|---|---|---|---|---|
| `S-M` | 10^6 | 10^6 | PASS | 291, 1755, 1988, 2304, 2344 |
| `S-VAL` | 256, 1024 | 256, 1024 | PASS | 1755 |
| `S-N-SQ` | 1275 | 1275 | PASS | 1765, 1814, 1912 |
| `S-N-TALL` | 1566 | 1566 | PASS | 1765-1766, 1821, 1918 |
| `S-Q` | 2^32 | 2^32 | PASS | 1757, 2273 |
| `S-P` | 2^9 | 2^9 | PASS | 1757 |
| `S-P-KPI-1K` | 2^8 | 2^8 | PASS | 1757-1758, 1934 |
| `S-KAPPA` | 9 (8 for KPIR-index at 1 kB) | 9 (8 for KPIR-index at 1 kB) | PASS | 1757-1758 |
| `S-SIGMA` | 6.4 | 6.4 | PASS | 1760 |
| `S-BETA` | 128 | 128 | PASS | 1771, 1989 |
| `S-ETA` | 4 | 4 | PASS | 1771, 1989 |
| `S-F` | 64 (32 Chalamet) | 64 (32 Chalamet) | PASS | 1771, 1766, 1839, 1841, 1948 |
| `S-L0` | 0 (S), 4 (F) | 0 (S), 4 (F) | PASS | 1775-1778 |
| `S-W-256` | 235 | 235 | PASS | 1772 |
| `S-W-1K` | 918 | 918 | PASS | 1772, 1933 |
| `S-L-S256` | 66 | 66 | PASS | 1773, 2008, 2376 |
| `S-L-S1K` | 33 | 33 | PASS | 1773 |
| `S-L-F` | 4 | 4 | PASS | 1702, 1774, 1874, 1947, 2008 |
| `S-DLIN` | below 2^-40 | below 2^-40 | PASS | 1779 |
| `S-FPTERM` | below 2^-57 | below 2^-57 | PASS | 1780 |
| `S-E-BFF` | 1.13, N = 1130496 | 1.13, N = 1130496 | PASS | 259, 1713, 1768-1769, 2001, 2303 |
| `S-RHO-S256` | 15282 | about 15 000 rows | PROSE | 2376 |
| `S-RHO-S1K` | 30550 | none | NEW | - |
| `S-RHO-F` | 252526 | none | NEW | - |
| `S-PPR` | 52 B | two seeds and six integers | PROSE | 1587, 1938-1939 |
| `S-NRUNS` | 100 | 100 | PASS | 1784 |
| `S-CHECK` | 16 | 16 | PASS | 1782-1783 |
| `S-BYTES` | 4 | 4 | PASS | 1785 |
| `T2-S-GEN-WORK` | 3 | 3 | PASS | 1815 |
| `T2-S-GEN-Q` | 3 | 3 | PASS | 1815 |
| `T2-S-GEN-A` | 3 | 3 | PASS | 1815 |
| `T2-S-GEN-CELLS` | 3.39 | 3.39 | PASS | 1815 |
| `T2-S-GEN-QRY` | 196.6 | 196.6 | PASS | 1815 |
| `T2-S-GEN-ANS` | 194.6 | 194.6 | PASS | 1815 |
| `T2-S-GEN-HINT` | 82.7 | 82.7 | PASS | 1815 |
| `T2-S-GEN-TIME` | 148.8 | 148.8 | PASS | 1815 |
| `T2-S-PART-WORK` | 1 | 1 | PASS | 1816-1817 |
| `T2-S-PART-Q` | 3 | 3 | PASS | 1816-1817 |
| `T2-S-PART-A` | 3 | 3 | PASS | 1816-1817 |
| `T2-S-PART-CELLS` | 1.13 | 1.13 | PASS | 1816-1817 |
| `T2-S-PART-QRY` | 113.1 | 113.1 | PASS | 1816-1817 |
| `T2-S-PART-ANS` | 112.8 | 112.8 | PASS | 1816-1817 |
| `T2-S-PART-HINT` | 143.8 | 143.8 | PASS | 1816-1817 |
| `T2-S-PART-TIME` | 50.4 | 50.4 | PASS | 1816-1817 |
| `T2-S-LANE-WORK` | 1 | 1 | PASS | 1818-1819 |
| `T2-S-LANE-Q` | 1 | 1 | PASS | 1818-1819 |
| `T2-S-LANE-A` | 1 | 1 | PASS | 1818-1819 |
| `T2-S-LANE-CELLS` | 1.01 | 1.01 | PASS | 1818-1819 |
| `T2-S-LANE-QRY` | 61.1 | 61.1 | PASS | 1818-1819 |
| `T2-S-LANE-ANS` | 62.0 | 62.0 | PASS | 1818-1819 |
| `T2-S-LANE-HINT` | 79.1 | 79.1 | PASS | 1818-1819 |
| `T2-S-LANE-TIME` | 44.4 | 44.4 | PASS | 1818-1819 |
| `T2-F-GEN-WORK` | 3 | 3 | PASS | 1822-1823 |
| `T2-F-GEN-Q` | 3 | 3 | PASS | 1822-1823 |
| `T2-F-GEN-A` | 3 | 3 | PASS | 1822-1823 |
| `T2-F-GEN-CELLS` | 3.39 | 3.39 | PASS | 1822-1823 |
| `T2-F-GEN-QRY` | 13566 | 13566 | PASS | 1822-1823 |
| `T2-F-GEN-ANS` | 2.82 | 2.82 | PASS | 1822-1823 |
| `T2-F-GEN-HINT` | 1.47 | 1.47 | PASS | 1822-1823 |
| `T2-F-GEN-TIME` | 223.4 | 223.4 | PASS | 1822-1823 |
| `T2-F-PART-WORK` | 1 | 1 | PASS | 1824-1825 |
| `T2-F-PART-Q` | 3 | 3 | PASS | 1824-1825 |
| `T2-F-PART-A` | 3 | 3 | PASS | 1824-1825 |
| `T2-F-PART-CELLS` | 1.13 | 1.13 | PASS | 1824-1825 |
| `T2-F-PART-QRY` | 4522 | 4522 | PASS | 1824-1825 |
| `T2-F-PART-ANS` | 2.82 | 2.82 | PASS | 1824-1825 |
| `T2-F-PART-HINT` | 4.42 | 4.42 | PASS | 1824-1825 |
| `T2-F-PART-TIME` | 71.1 | 71.1 | PASS | 1824-1825 |
| `T2-F-HOM-WORK` | 1 | 1 | PASS | 1826-1827 |
| `T2-F-HOM-Q` | 3 | 3 | PASS | 1826-1827 |
| `T2-F-HOM-A` | 1 | 1 | PASS | 1826-1827 |
| `T2-F-HOM-CELLS` | 1.13 | 1.13 | PASS | 1826-1827 |
| `T2-F-HOM-QRY` | 4522 | 4522 | PASS | 1826-1827 |
| `T2-F-HOM-ANS` | 0.94 | 0.94 | PASS | 1826-1827 |
| `T2-F-HOM-HINT` | 4.42 | 4.42 | PASS | 1826-1827 |
| `T2-F-HOM-TIME` | 71.1 | 71.1 | PASS | 1826-1827 |
| `T2-F-CHL-WORK` | 1 | 1 | PASS | 1828-1829 |
| `T2-F-CHL-Q` | 1 | 1 | PASS | 1828-1829 |
| `T2-F-CHL-A` | 1 | 1 | PASS | 1828-1829 |
| `T2-F-CHL-CELLS` | 1.13 | 1.13 | PASS | 1828-1829 |
| `T2-F-CHL-QRY` | 4522 | 4522 | PASS | 1828-1829 |
| `T2-F-CHL-ANS` | 0.94 | 0.94 | PASS | 1828-1829 |
| `T2-F-CHL-HINT` | 1.47 | 1.47 | PASS | 1828-1829 |
| `T2-F-CHL-TIME` | 74.1 | 74.1 | PASS | 1828-1829 |
| `T2-F-LANE-WORK` | 1 | 1 | PASS | 1830-1831 |
| `T2-F-LANE-Q` | 1 | 1 | PASS | 1830-1831 |
| `T2-F-LANE-A` | 1 | 1 | PASS | 1830-1831 |
| `T2-F-LANE-CELLS` | 1.01 | 1.01 | PASS | 1830-1831 |
| `T2-F-LANE-QRY` | 1010 | 1010 | PASS | 1830-1831 |
| `T2-F-LANE-ANS` | 3.76 | 3.76 | PASS | 1830-1831 |
| `T2-F-LANE-HINT` | 5.89 | 5.89 | PASS | 1830-1831 |
| `T2-F-LANE-TIME` | 65.3 | 65.3 | PASS | 1830-1831 |
| `T2-F-HOM-AGG` | 2.50 us | none | NEW | 1836-1837, 1860 |
| `T2-F-HOM-VS-PART` | 1.00 | equal to the Sigma_part time (dagger) | PROSE | 1827, 1836-1837 |
| `T3-KPI-S-QRY` | 61.3 | 61.3 | PASS | 1913 |
| `T3-KPI-S-ANS` | 72.4 | 72.4 | PASS | 1913 |
| `T3-KPI-S-HINT` | 92.3 | 92.3 | PASS | 1913 |
| `T3-KPI-S-MAP` | 311 | 311 | PASS | 1913 |
| `T3-KPI-S-E` | 1.180 | 1.180 | PASS | 1913 |
| `T3-KPI-S-T256` | 49.9 | 49.9 | PASS | 1913 |
| `T3-KPI-S-T1K` | 253.9 | 253.9 | PASS | 1913 |
| `T3-RISE-S-QRY` | 127.1 | 127.1 | PASS | 1914 |
| `T3-RISE-S-ANS` | 124.1 | 124.1 | PASS | 1914 |
| `T3-RISE-S-HINT` | 158.2 | 158.2 | PASS | 1914 |
| `T3-RISE-S-MAP` | 0 | 0 | PASS | 1914 |
| `T3-RISE-S-E` | 1.049 | 1.049 | PASS | 1914 |
| `T3-RISE-S-T256` | 46.0 | 46.0 | PASS | 1914 |
| `T3-RISE-S-T1K` | 175.7 | 175.7 | PASS | 1914 |
| `T3-LANE-S-QRY` | 61.1 | 61.1 | PASS | 1915-1916 |
| `T3-LANE-S-ANS` | 62.0 | 62.0 | PASS | 1915-1916 |
| `T3-LANE-S-HINT` | 79.1 | 79.1 | PASS | 1915-1916 |
| `T3-LANE-S-MAP` | 0 | 0 | PASS | 1915-1916 |
| `T3-LANE-S-E` | 1.009 | 1.009 | PASS | 1915-1916 |
| `T3-LANE-S-T256` | 42.9 | 42.9 | PASS | 1915-1916 |
| `T3-LANE-S-T1K` | 165.0 | 165.0 | PASS | 1915-1916 |
| `T3-CHAL-F-QRY` | 4522 | 4522 | PASS | 1919-1920 |
| `T3-CHAL-F-ANS` | 0.92 | 0.92 | PASS | 1919-1920 |
| `T3-CHAL-F-HINT` | 1.44 | 1.44 | PASS | 1919-1920 |
| `T3-CHAL-F-MAP` | 0 | 0 | PASS | 1919-1920 |
| `T3-CHAL-F-E` | 1.130 | 1.130 | PASS | 1919-1920 |
| `T3-CHAL-F-T256` | 70.1 | 70.1 | PASS | 1919-1920 |
| `T3-CHAL-F-T1K` | 282.5 | 282.5 | PASS | 1919-1920 |
| `T3-RISE-F-QRY` | 4194 | 4194 | PASS | 1921 |
| `T3-RISE-F-ANS` | 3.77 | 3.77 | PASS | 1921 |
| `T3-RISE-F-HINT` | 5.91 | 5.91 | PASS | 1921 |
| `T3-RISE-F-MAP` | 0 | 0 | PASS | 1921 |
| `T3-RISE-F-E` | 1.049 | 1.049 | PASS | 1921 |
| `T3-RISE-F-T256` | 62.3 | 62.3 | PASS | 1921 |
| `T3-RISE-F-T1K` | 247.5 | 247.5 | PASS | 1921 |
| `T3-LANE-F-QRY` | 1010 | 1010 | PASS | 1922-1923 |
| `T3-LANE-F-ANS` | 3.76 | 3.76 | PASS | 1922-1923 |
| `T3-LANE-F-HINT` | 5.89 | 5.89 | PASS | 1922-1923 |
| `T3-LANE-F-MAP` | 0 | 0 | PASS | 1922-1923 |
| `T3-LANE-F-E` | 1.010 | 1.010 | PASS | 1922-1923 |
| `T3-LANE-F-T256` | 57.8 | 57.8 | PASS | 1922-1923 |
| `T3-LANE-F-T1K` | 230.7 | 230.7 | PASS | 1922-1923 |
| `T3-SESSION-VAR` | 12.2 percent | none | NEW | 1794-1796, 1949-1950 |
| `GEN-OVER-PART` | 2.94–4.11 | 2.94–4.11 | PASS | 293, 1851 |
| `WITHIN5` | yes | yes | PASS | 293, 1852 |
| `QSHRINK-S` | 1.74 | 1.74 | PASS | 1853 |
| `QSHRINK-F` | 3 | 3 | PASS | 1853 |
| `HINT-S` | 143.8 | 143.8 | PASS | 1855 |
| `HINT-F` | 4.42 | 4.42 | PASS | 1855 |
| `HOM-ANS` | 0.94 against 2.82 | 0.94 against 2.82 | PASS | 1859 |
| `CHL-VS-PART` | 74.1, within 5 percent | 74.1, within 5 percent | PASS | 1861-1862 |
| `CHL-HINT` | 1.47 | 1.47 | PASS | 1841, 1864 |
| `LANE-S-TIME` | 70 | 70 | PASS | 1871 |
| `LANE-S-COMM` | 0.31, 0.32 | a third | PROSE | 1871 |
| `LANE-F-QRY` | 4.5 | 4.5 | PASS | 296, 1872 |
| `LANE-F-QRY-SPLIT` | 4, 1.12 | 4, 1.12 | PASS | 1873-1874 |
| `LANE-F-ANS-HINT` | 4.0, 4.0 | four times | PROSE | 297, 1875 |
| `LANE-F-FASTER` | 1.01, 1.13 | 1.01, 1.13 | PASS | 1876-1877 |
| `1K-LANE-S-TIME` | 172.1 | 172.1 | PASS | 1879 |
| `1K-KVS-S-TIME` | 583.4 | 583.4 | PASS | 1880 |
| `1K-PART-S-TIME` | 194.1 | 194.1 | PASS | 1880 |
| `1K-COMM` | 3.2 | 3.2 | PASS | 1880-1881 |
| `BFF-NO-SIMPLE` | 0.020 percent of the keys | almost none of its keys | PROSE | 1882-1884, 2306 |
| `S-TIME-256` | 14 | 14 | PASS | 294, 1275, 1929 |
| `S-TIME-1K` | 35 | 35 | PASS | 294, 1275, 1929 |
| `S-HINT-256` | 14 | 14 | PASS | 1930 |
| `S-HINT-1K` | 32 | 32 | PASS | 1930 |
| `E-KPI` | 1.180 / 1.381 against 1.009 / 1.008 | 1.180 / 1.381 against 1.009 / 1.008 | PASS | 1913, 1916, 1931-1932, 2330 |
| `W-KPI` | 918 against 1032 | 918 against 1032 | PASS | 1933 |
| `MAP-KPI` | 311 | 311 | PASS | 1913, 1935, 2328 |
| `RISE-COMM` | 0.49 | half | PROSE | 1940 |
| `RISE-HINT` | 0.50 | half | PROSE | 1940 |
| `RISE-TIME` | 6–7 | 6–7 | PASS | 1942 |
| `F-CHAL-TIME` | 18 | 18 | PASS | 1275, 1945 |
| `F-CHAL-QRY` | 4.5 | 4.5 | PASS | 296, 1946 |
| `F-LANE-ANSHINT` | 4.1, 4.1, 4 lanes | about four times | PROSE | 297, 1947 |
| `F-RISE-QRY` | 4.2 | 4.2 | PASS | 1952-1953 |
| `F-RISE-ANSHINT` | 1.0, 1.0 | about the same | PROSE | 1952 |
| `EXP-ANY-L1-MEAN` | 1.036543 | 1.036543 | PASS | 1970, 1975, 1988-1993 |
| `EXP-ANY-L1-MIN` | 1.025612 | 1.025612 | PASS | 1970, 1975, 1988-1993 |
| `EXP-ANY-L1-MAX` | 1.046405 | 1.046405 | PASS | 1970, 1975, 1988-1993 |
| `EXP-ANY-L2-MEAN` | 1.017116 | 1.017116 | PASS | 1970, 1975 |
| `EXP-ANY-L2-MIN` | 1.014976 | 1.014976 | PASS | 1970, 1975 |
| `EXP-ANY-L2-MAX` | 1.021508 | 1.021508 | PASS | 1970, 1975 |
| `EXP-ANY-L4-MEAN` | 1.012792 | 1.012792 | PASS | 1970, 1975 |
| `EXP-ANY-L4-MIN` | 1.007820 | 1.007820 | PASS | 1970, 1975 |
| `EXP-ANY-L4-MAX` | 1.018416 | 1.018416 | PASS | 1970, 1975 |
| `EXP-ANY-L8-MEAN` | 1.010474 | 1.010474 | PASS | 1970, 1975 |
| `EXP-ANY-L8-MIN` | 1.008928 | 1.008928 | PASS | 1970, 1975 |
| `EXP-ANY-L8-MAX` | 1.012792 | 1.012792 | PASS | 1970, 1975 |
| `EXP-ANY-L16-MEAN` | 1.009475 | 1.009475 | PASS | 1970, 1975 |
| `EXP-ANY-L16-MIN` | 1.006592 | 1.006592 | PASS | 1970, 1975 |
| `EXP-ANY-L16-MAX` | 1.012288 | 1.012288 | PASS | 1970, 1975 |
| `EXP-ANY-L33-MEAN` | 1.009087 | 1.009087 | PASS | 1970, 1975 |
| `EXP-ANY-L33-MIN` | 1.008018 | 1.008018 | PASS | 1970, 1975 |
| `EXP-ANY-L33-MAX` | 1.010394 | 1.010394 | PASS | 1970, 1975 |
| `EXP-ANY-L66-MEAN` | 1.008876 | 1.008876 | PASS | 1970, 1975 |
| `EXP-ANY-L66-MIN` | 1.008216 | 1.008216 | PASS | 1970, 1975 |
| `EXP-ANY-L66-MAX` | 1.009404 | 1.009404 | PASS | 1970, 1975 |
| `EXP-ANY-L128-MEAN` | 1.009357 | 1.009357 | PASS | 1970, 1975 |
| `EXP-ANY-L128-MIN` | 1.008512 | 1.008512 | PASS | 1970, 1975 |
| `EXP-ANY-L128-MAX` | 1.009792 | 1.009792 | PASS | 1970, 1975 |
| `EXP-HASH-L1-MEAN` | 1.036543 | 1.036543 | PASS | 1970, 1975 |
| `EXP-HASH-L1-MIN` | 1.025612 | 1.025612 | PASS | 1970, 1975 |
| `EXP-HASH-L1-MAX` | 1.046405 | 1.046405 | PASS | 1970, 1975 |
| `EXP-HASH-L2-MEAN` | 1.029776 | 1.029776 | PASS | 1970, 1975 |
| `EXP-HASH-L2-MIN` | 1.023226 | 1.023226 | PASS | 1970, 1975 |
| `EXP-HASH-L2-MAX` | 1.036468 | 1.036468 | PASS | 1970, 1975 |
| `EXP-HASH-L4-MEAN` | 1.036686 | 1.036686 | PASS | 1970, 1975 |
| `EXP-HASH-L4-MIN` | 1.025488 | 1.025488 | PASS | 1970, 1975 |
| `EXP-HASH-L4-MAX` | 1.056056 | 1.056056 | PASS | 1970, 1975 |
| `EXP-HASH-L8-MEAN` | 1.032446 | 1.032446 | PASS | 1970, 1975 |
| `EXP-HASH-L8-MIN` | 1.028544 | 1.028544 | PASS | 1970, 1975 |
| `EXP-HASH-L8-MAX` | 1.037432 | 1.037432 | PASS | 1970, 1975 |
| `EXP-HASH-L16-MEAN` | 1.035322 | 1.035322 | PASS | 1970, 1975 |
| `EXP-HASH-L16-MIN` | 1.028704 | 1.028704 | PASS | 1970, 1975 |
| `EXP-HASH-L16-MAX` | 1.041520 | 1.041520 | PASS | 1970, 1975 |
| `EXP-HASH-L33-MEAN` | 1.038543 | 1.038543 | PASS | 1970, 1975 |
| `EXP-HASH-L33-MIN` | 1.034418 | 1.034418 | PASS | 1970, 1975 |
| `EXP-HASH-L33-MAX` | 1.051281 | 1.051281 | PASS | 1970, 1975 |
| `EXP-HASH-L66-MEAN` | 1.042589 | 1.042589 | PASS | 1970, 1975 |
| `EXP-HASH-L66-MIN` | 1.032240 | 1.032240 | PASS | 1970, 1975 |
| `EXP-HASH-L66-MAX` | 1.053030 | 1.053030 | PASS | 1970, 1975 |
| `EXP-HASH-L128-MEAN` | 1.050445 | 1.050445 | PASS | 1970, 1975 |
| `EXP-HASH-L128-MIN` | 1.043840 | 1.043840 | PASS | 1970, 1975 |
| `EXP-HASH-L128-MAX` | 1.058688 | 1.058688 | PASS | 1970, 1975 |
| `EXP-SINGLE-L1-MEAN` | 1.036543 | 1.036543 | PASS | 1970, 1975 |
| `EXP-SINGLE-L1-MIN` | 1.025612 | 1.025612 | PASS | 1970, 1975 |
| `EXP-SINGLE-L1-MAX` | 1.046405 | 1.046405 | PASS | 1970, 1975 |
| `ONE-RIBBON` | 1.037 | 1.037 | PASS | 1591, 1985, 2000 |
| `ANY-RANGE` | 1.009–1.013 | 1.009–1.013 | PASS | 288, 729, 745, 1586, 1592, 1698, 1714, 1744, 1991, 2002-2003, 2345 |
| `HASH-RANGE` | 1.03–1.05 | 1.03–1.05 | PASS | 1592, 1992, 2004, 2345 |
| `HASH-128` | 1.05 | 1.05 | PASS | 2004 |
| `HASH-ANALYTIC` | 1.02–1.04 | 1.02–1.04 | PASS | 2344 |
| `BFF-E-RANGE` | 1.125–1.156 | 1.125–1.156 | PASS | 192, 714, 739, 743, 1006 |
| `BFF-E-LINE` | 1.13 | 1.13 | PASS | 259, 1713, 1769, 1977-1979, 2001 |
| `ANYLANE-FULL` | 99.2 | over 99 percent | PROSE | 2361 |
| `PLA-E-RANGE` | 1.18–1.38 | 1.18–1.38 | PASS | 744, 2330 |
| `BFF-3E` | 3.4 | 3.4 | PASS | 718 |
| `RISE-E-APPROX` | 1.05 | 1.05 | PASS | 742 |
| `KPIR-HASH-E` |  | 1.142 to 1.873 | PROSE | 709, 738 |
| `MPHF-BITS` |  | 1.44 bits; 1.56 to 1.8; 0.2 MB | PROSE | 722-724, 740 |
| `BFF-SEGMENT` |  | 4.8 m^0.58 cells | PROSE | 893 |
| `APPB-COUNT` | 178–219 | 178–219 | PASS | 2303-2305, 1882-1884 |
| `APPB-LANES` | 69 | 69 | PASS | 2303 |
| `APPB-EXPECT` | 210 | 210 | PASS | 2304 |
| `SETUP-RANGE` | 119–449 | 119–449 | PASS | 2012-2013 |
| `SETUP-S-256-FIT` | about 25 s | none | NEW | - |
| `SETUP-S-256-PLACE` | about 33 s | none | NEW | - |
| `SETUP-S-256-SOLVE` | about 20 s | none | NEW | - |
| `SETUP-S-256-HINT` | 2 min | none | NEW | - |
| `SETUP-S-256-TOTAL` | 3 min | none | NEW | - |
| `SETUP-S-1K-FIT` | about 20 s | none | NEW | - |
| `SETUP-S-1K-PLACE` | about 30 s | none | NEW | - |
| `SETUP-S-1K-SOLVE` | about 100 s | none | NEW | - |
| `SETUP-S-1K-HINT` | 5 min | none | NEW | - |
| `SETUP-S-1K-TOTAL` | 7 min | none | NEW | - |
| `SETUP-F-256-FIT` | about 15 s | none | NEW | - |
| `SETUP-F-256-PLACE` | about 24 s | none | NEW | - |
| `SETUP-F-256-SOLVE` | about 14 s | none | NEW | - |
| `SETUP-F-256-HINT` | about 66 s | none | NEW | - |
| `SETUP-F-256-TOTAL` | about 119 s | none | NEW | - |
| `SETUP-F-1K-FIT` | about 20 s | none | NEW | - |
| `SETUP-F-1K-PLACE` | about 36 s | none | NEW | - |
| `SETUP-F-1K-SOLVE` | about 54 s | none | NEW | - |
| `SETUP-F-1K-HINT` | 2 min | none | NEW | - |
| `SETUP-F-1K-TOTAL` | 4 min | none | NEW | - |
| `SETUP-HINT-SHARE` | 0.55–0.67 | half of it or more | PROSE | 2014-2015 |
| `SETUP-SOLVE-OVER-HINT` | 0.16–0.36 | 0.16–0.36 | PASS | 2016 |
| `SETUP-PLACE-SHARE` | 0.11–0.33 | up to a third (LanePIR-F at 256 B) | PROSE | 2017-2018 |
| `SETUP-DET` | digests equal across the trials in all 4 variants | none | NEW | - |
| `D-KPI-S-256-TIME` | 0.994 | none | NEW | - |
| `D-KPI-S-256-QRY` | +0.00 % | none | NEW | - |
| `D-KPI-S-256-ANS` | +0.00 % | none | NEW | - |
| `D-KPI-S-256-HINT` | +0.00 % | none | NEW | - |
| `D-KPI-S-256-E` | +0.00 % | none | NEW | - |
| `D-KPI-S-1K-TIME` | 0.996 | none | NEW | - |
| `D-KPI-S-1K-QRY` | +0.00 % | none | NEW | - |
| `D-KPI-S-1K-ANS` | +0.00 % | none | NEW | - |
| `D-KPI-S-1K-HINT` | +0.00 % | none | NEW | - |
| `D-KPI-S-1K-E` | +0.00 % | none | NEW | - |
| `D-RISE-S-256-TIME` | 0.991 | none | NEW | - |
| `D-RISE-S-256-QRY` | +0.00 % | none | NEW | - |
| `D-RISE-S-256-ANS` | +0.00 % | none | NEW | - |
| `D-RISE-S-256-E` | +0.00 % | none | NEW | - |
| `D-RISE-S-1K-TIME` | 0.993 | none | NEW | - |
| `D-RISE-S-1K-QRY` | +0.00 % | none | NEW | - |
| `D-RISE-S-1K-ANS` | +0.00 % | none | NEW | - |
| `D-RISE-S-1K-E` | +0.00 % | none | NEW | - |
| `D-RISE-F-256-TIME` | 0.989 | none | NEW | - |
| `D-RISE-F-256-QRY` | +0.00 % | none | NEW | - |
| `D-RISE-F-256-ANS` | +0.00 % | none | NEW | - |
| `D-RISE-F-256-E` | +0.00 % | none | NEW | - |
| `D-RISE-F-1K-TIME` | 0.986 | none | NEW | - |
| `D-RISE-F-1K-QRY` | +0.00 % | none | NEW | - |
| `D-RISE-F-1K-ANS` | +0.00 % | none | NEW | - |
| `D-RISE-F-1K-E` | +0.00 % | none | NEW | - |
| `D-CHAL-F-256-TIME` | 0.987 | none | NEW | - |
| `D-CHAL-F-256-QRY` | +0.00 % | none | NEW | - |
| `D-CHAL-F-256-ANS` | -0.86 % | none | NEW | - |
| `D-CHAL-F-256-E` | +0.00 % | none | NEW | - |
| `D-CHAL-F-1K-TIME` | 0.981 | none | NEW | - |
| `D-CHAL-F-1K-QRY` | +0.00 % | none | NEW | - |
| `D-CHAL-F-1K-ANS` | -0.22 % | none | NEW | - |
| `D-CHAL-F-1K-E` | +0.00 % | none | NEW | - |

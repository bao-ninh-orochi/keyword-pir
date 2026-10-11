# Drift: native Table III rows against the authors' code

Tolerances: analytic bytes 0.1 percent (Chalamet bincode adds 8 B per `Vec`; IKPIR adds a 12 B header per query and answer), expansion 0.5 percent, time within 5 percent (WARN above 5, FAIL above 10). Time rows show native / external; the others show (native - external) / external.

| ID | Native | External | Measure | Status | Note |
|---|---:|---:|---:|---|---|
| `D-KPI-S-256-TIME` | 49.9000 | 50.2000 | 0.994 | OK | within 5 percent |
| `D-KPI-S-256-QRY` | 61.3000 | 61.3000 | +0.000 % | OK | 0.1 percent |
| `D-KPI-S-256-ANS` | 72.4000 | 72.4000 | +0.000 % | OK | 0.1 percent |
| `D-KPI-S-256-HINT` | 92.3000 | 92.3000 | +0.000 % | OK | 0.1 percent |
| `D-KPI-S-256-E` | 1.1800 | 1.1800 | +0.000 % | OK | 0.5 percent |
| `D-KPI-S-1K-TIME` | 253.9000 | 255.0000 | 0.996 | OK | within 5 percent |
| `D-KPI-S-1K-QRY` | 128.5000 | 128.5000 | +0.000 % | OK | 0.1 percent |
| `D-KPI-S-1K-ANS` | 177.5000 | 177.5000 | +0.000 % | OK | 0.1 percent |
| `D-KPI-S-1K-HINT` | 226.3000 | 226.3000 | +0.000 % | OK | 0.1 percent |
| `D-KPI-S-1K-E` | 1.3810 | 1.3810 | +0.000 % | OK | 0.5 percent |
| `D-RISE-S-256-TIME` | 46.0000 | 46.4000 | 0.991 | OK | within 5 percent |
| `D-RISE-S-256-QRY` | 127.1000 | 127.1000 | +0.000 % | OK | 0.1 percent |
| `D-RISE-S-256-ANS` | 124.1000 | 124.1000 | +0.000 % | OK | 0.1 percent |
| `D-RISE-S-256-HINT` | 158.2000 | n/a | n/a | SKIP | no external value |
| `D-RISE-S-256-E` | 1.0490 | 1.0490 | +0.000 % | OK | 0.5 percent |
| `D-RISE-S-1K-TIME` | 175.7000 | 177.0000 | 0.993 | OK | within 5 percent |
| `D-RISE-S-1K-QRY` | 246.7000 | 246.7000 | +0.000 % | OK | 0.1 percent |
| `D-RISE-S-1K-ANS` | 249.7000 | 249.7000 | +0.000 % | OK | 0.1 percent |
| `D-RISE-S-1K-HINT` | 318.4000 | n/a | n/a | SKIP | no external value |
| `D-RISE-S-1K-E` | 1.0490 | 1.0490 | +0.000 % | OK | 0.5 percent |
| `D-RISE-F-256-TIME` | 62.3000 | 63.0000 | 0.989 | OK | within 5 percent |
| `D-RISE-F-256-QRY` | 4194.3040 | 4194.3040 | +0.000 % | OK | 0.1 percent |
| `D-RISE-F-256-ANS` | 3.7700 | 3.7700 | +0.000 % | OK | 0.1 percent |
| `D-RISE-F-256-HINT` | 5.9100 | n/a | n/a | SKIP | no external value |
| `D-RISE-F-256-E` | 1.0490 | 1.0490 | +0.000 % | OK | 0.5 percent |
| `D-RISE-F-1K-TIME` | 247.5000 | 251.0000 | 0.986 | OK | within 5 percent |
| `D-RISE-F-1K-QRY` | 4194.3040 | 4194.3040 | +0.000 % | OK | 0.1 percent |
| `D-RISE-F-1K-ANS` | 14.7000 | 14.7000 | +0.000 % | OK | 0.1 percent |
| `D-RISE-F-1K-HINT` | 23.0000 | n/a | n/a | SKIP | no external value |
| `D-RISE-F-1K-E` | 1.0490 | 1.0490 | +0.000 % | OK | 0.5 percent |
| `D-CHAL-F-256-TIME` | 70.1000 | 71.0000 | 0.987 | OK | within 5 percent |
| `D-CHAL-F-256-QRY` | 4521.9840 | 4521.9840 | +0.000 % | OK | 0.1 percent |
| `D-CHAL-F-256-ANS` | 0.9200 | 0.9280 | -0.862 % | EXPLAINED | Chalamet bincode adds 8 B per Vec |
| `D-CHAL-F-256-HINT` | 1.4400 | n/a | n/a | SKIP | no external value |
| `D-CHAL-F-256-E` | 1.1300 | 1.1300 | +0.000 % | OK | 0.5 percent |
| `D-CHAL-F-1K-TIME` | 282.5000 | 288.0000 | 0.981 | OK | within 5 percent |
| `D-CHAL-F-1K-QRY` | 4521.9840 | 4521.9840 | +0.000 % | OK | 0.1 percent |
| `D-CHAL-F-1K-ANS` | 3.6500 | 3.6580 | -0.219 % | EXPLAINED | Chalamet bincode adds 8 B per Vec |
| `D-CHAL-F-1K-HINT` | 5.7200 | n/a | n/a | SKIP | no external value |
| `D-CHAL-F-1K-E` | 1.1300 | 1.1300 | +0.000 % | OK | 0.5 percent |

## Pairs

| Pair | Worst | Table III rule |
|---|---|---|
| KPI-S | OK | native, external run cited as validation |
| RISE-S | OK | native, external run cited as validation |
| RISE-F | OK | native, external run cited as validation |
| CHAL-F | EXPLAINED | native, external run cited as validation |

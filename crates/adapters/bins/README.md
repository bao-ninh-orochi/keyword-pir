# keyword-pir-bins

`HashBins`, the hash-to-bins adapter (Hao et al.'s `KPIR^hash` layout) of the keyword-PIR framework: one hash to a
bin, every bin padded to the maximum load `b_max`, `d = 1`, cell width `b_max * w`.

```rust
use keyword_pir_bins::HashBins;
use keyword_pir_core::Adapter;

let adapter = HashBins::new(8.0, 64).unwrap(); // mean load 8 keys per bin, 64-bit fingerprints
assert_eq!(adapter.name(), "hashbins{mean_load=8,f=64}");
assert_eq!(adapter.probes(), 1);
```

Capabilities: `Adapter`, `Partite`, `Windowed`, `UnitWindowed`, `PickDecode`, `SumDecode`, `Mergeable`. `mean_load` is
a parameter without a default; the paper recipes follow Hao et al.'s `sqrt(m w)` bins (65 at 256 B, 33 at 1 kB, D112). See
[`docs/adapters/bins.md`](../../../docs/adapters/bins.md).

# keyword-pir-mphf

`Mphf`, the minimal-perfect-hash adapter (Liang et al.'s layout) of the keyword-PIR framework: a MPHF over 64-bit key
digests (`ph` 0.11.0: PHast by default, FMPHGO as an option) gives each key its own cell, expansion exactly 1,
`d = 1`. The serialized function travels in `Public` (about 2.12 bits per key with PHast).

```rust
use keyword_pir_core::Adapter;
use keyword_pir_mphf::{Mphf, MphfAlgo};

let adapter = Mphf::new(MphfAlgo::Phast, 64).unwrap();
assert_eq!(adapter.name(), "mphf{algo=phast,f=64}");
assert_eq!(adapter.probes(), 1);
```

Capabilities: `Adapter`, `Partite`, `Windowed`, `UnitWindowed`, `PickDecode`, `SumDecode`, `Mergeable`. The build is
single-threaded, and a corrupt `Public` is validated before `ph` reads it. See
[`docs/adapters/mphf.md`](../../../docs/adapters/mphf.md).

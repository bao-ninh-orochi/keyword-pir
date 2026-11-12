# keyword-pir

The facade crate: one dependency and one `use` for the user-facing API of the framework.

```text
use keyword_pir::prelude::*;
```

The prelude re-exports the core types and traits (including the types their signatures name, such as `Probe`,
`Geometry`, `QueryVector`, `DbShape`, `PirInfo` and `Caps`), the compilers and the four reductions of
`keyword-pir-compose`, the lane policies (`RhoPolicy`, `LaneStructure`), the two LWE index PIRs with `Centering`
and `KernelProfile`, the six adapters and the recipe parser. `keyword_pir::rand_core` is the `rand_core` of the
framework, at the crate root and not in the prelude. Feature `testkit` adds `keyword_pir::testkit`.

The crate documentation holds two doc tests that build a tiny scheme end to end: the generic reduction over
hash-to-bins, and LanePIR (any-lane Ribbon under the linear reduction), both using only `keyword_pir` imports.

**The generator that `query` takes must be fresh and secret.** It supplies the client's LWE secrets, so a
constant seed lets the server recompute them and read the queried index. The doc tests use a fixed seed only to
stay reproducible; real code seeds a cryptographic generator from the operating system. `Seed` is for the
reproducible public part of `Setup` only.

See `docs/design.md` for the crate graph.

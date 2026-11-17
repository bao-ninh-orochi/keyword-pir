//! The testkit's `IndexPir` laws on `SpiralPir::tiny()`, including the keyed variants of the laws S1 and S2 and
//! `upload_matches_caps` (the PIR declares `Caps::CLIENT_KEYS`, D144). `tiny()` is the set of `n = 1`,
//! `kappa = 8` whose paper-conservative failure bound is below `2^-100` at every shape these suites use.
use keyword_pir_spiral::SpiralPir;
use keyword_pir_testkit::*;

index_pir_conformance!(spiral, SpiralPir::tiny());

//! The testkit's `IndexPir` laws on `YpirSp::tiny()`: `kappa = 9` on a ring of degree 128, so that the conformance
//! suite costs a few seconds. The PIR is stateless (P9: `Caps::HINTLESS` only, a fresh secret and fresh keys in every
//! query), so the non-keyed variants of the purity laws apply (`client_secrets_from_rng_only`: the query is a function
//! of the public parameters, the index and the query rng alone) and `upload_matches_caps` requires `upload = 0`.
use keyword_pir_spiral::YpirSp;
use keyword_pir_testkit::*;

index_pir_conformance!(ypir_tiny, YpirSp::tiny());

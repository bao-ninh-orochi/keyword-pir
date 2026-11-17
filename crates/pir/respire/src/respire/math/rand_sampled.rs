// PORTED-FROM: interleaved-bff-pir crates/ibff-respire/src/respire/math/rand_sampled.rs @ 7e440a716e416635608548d506045081bfbf953b (MIT, Copyright 2024 Alexander Burton and others)
// Changed: `use rand::Rng` becomes `use keyword_pir_core::rand_core::Rng` (rand_core 0.10; `rand` is not a normal dependency of this repository).
// PORTED-FROM: AMACB/respire src/math/rand_sampled.rs @ fd20d38 (MIT, Copyright 2024 Alexander Burton and others)
// Changed:
//  - (none besides the header: the sampling traits take `T: Rng`, unchanged under rand 0.9.)
//  - rustfmt (the workspace configuration, edition 2024 style): layout and import order only.

//! Traits for randomly sampling from types (esp. rings).
use keyword_pir_core::rand_core::Rng;

// TODO: test randomness (especially discrete gaussian)

/// Used for sampling elements uniformly.
pub trait RandUniformSampled {
    /// Sample an element uniformly.
    fn rand_uniform<T: Rng>(rng: &mut T) -> Self;
}

/// Used for sampling elements uniformly from `{0, 1}`.
pub trait RandZeroOneSampled {
    /// Sample an element uniformly from `{0, 1}`.
    fn rand_zero_one<T: Rng>(rng: &mut T) -> Self;
}

/// Used for sampling elements with the discrete gaussian distribution.
pub trait RandDiscreteGaussianSampled {
    /// Sample an element with the discrete gaussian distribution.
    fn rand_discrete_gaussian<T: Rng, const NOISE_WIDTH_MILLIONTHS: u64>(rng: &mut T) -> Self;
}

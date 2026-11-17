// PORTED-FROM: interleaved-bff-pir crates/ibff-respire/src/respire/math/mod.rs @ 7e440a716e416635608548d506045081bfbf953b (MIT, Copyright 2024 Alexander Burton and others)
// Changed: `pub mod uniform;` added (the bounded-integer draw that replaces `rand`'s `random_range`; a file of this crate, not ported).
// PORTED-FROM: AMACB/respire src/math/mod.rs @ fd20d38 (MIT, Copyright 2024 Alexander Burton and others)
// Changed:
//  - `crate::math` becomes `crate::respire::math`; `pub mod simd_utils` stays (reduced to `Aligned32`).
//  - rustfmt (the workspace configuration, edition 2024 style): layout and import order only.

//! Math-related constructs.
pub mod discrete_gaussian;
pub mod gadget;
pub mod int_mod;
pub mod int_mod_crt;
pub mod int_mod_cyclo;
pub mod int_mod_cyclo_crt;
pub mod int_mod_cyclo_crt_eval;
pub mod int_mod_cyclo_eval;
pub mod int_mod_poly;
pub mod matrix;
pub mod ntt;
pub mod number_theory;
pub mod rand_sampled;
pub mod ring_elem;
pub mod uniform;
pub mod utils;

pub mod simd_utils;

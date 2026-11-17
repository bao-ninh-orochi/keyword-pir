// PORTED-FROM: interleaved-bff-pir crates/ibff-respire/src/respire/math/simd_utils.rs @ 7e440a716e416635608548d506045081bfbf953b (MIT, Copyright 2024 Alexander Burton and others)
// Changed: none (the body is byte-identical to the source).
// PORTED-FROM: AMACB/respire src/math/simd_utils.rs @ fd20d38 (MIT, Copyright 2024 Alexander Burton and others)
// Changed:
//  - Scalar only: every AVX2 item (`SIMD_LANES`/`SimdVec` for AVX2, `_mm256_ptr_add_eq_mul32`,
//    `_mm256_mod_mul32`, `_mm256_reduce_half`, the `core::arch` import and their `cfg` gates) is
//    removed. Only the 32-byte-aligned wrapper `Aligned32` stays, because the NTT entry points take
//    it by `&mut`; the scalar `SimdVec`/`SIMD_LANES` aliases are gone too (the database is a
//    plain `Vec<u64>`).
//  - rustfmt (the workspace configuration, edition 2024 style): layout and import order only.

#[repr(C, align(32))]
#[derive(Clone)]
///
/// Wrapper type that has the same repr as `T`, except with a 32-byte alignment.
///
pub struct Aligned32<T>(pub T);

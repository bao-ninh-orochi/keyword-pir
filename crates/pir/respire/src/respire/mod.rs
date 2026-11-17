// PORTED-FROM: interleaved-bff-pir crates/ibff-respire/src/respire/mod.rs @ 7e440a716e416635608548d506045081bfbf953b (MIT, Copyright 2024 Alexander Burton and others)
// Changed: The vendored subtree also allows `missing_debug_implementations` and the workspace's curated pedantic lints
//   `cast_lossless`, `explicit_iter_loop`, `redundant_closure_for_method_calls`, `return_self_not_must_use`
//   and `semicolon_if_nothing_returned` (upstream style; the diff against upstream stays readable).
// PORTED-FROM: AMACB/respire src/lib.rs, src/pir/mod.rs @ fd20d38 (MIT, Copyright 2024 Alexander Burton and others)
// Changed:
//  - The module list: `math` (the arithmetic) and `scheme` (upstream `pir/respire.rs`) only.
//    `pir/cuckoo_respire.rs`, `pir/respire_harness.rs`, `pir/pir.rs` (byte-level `PIR` trait and
//    timing `Stats`) and `pir/noise.rs` (unused) are not vendored.
//  - Clippy style/complexity lints, `clippy::todo` and `clippy::dbg_macro` are allowed for the
//    vendored modules (justification in the file); `missing_docs` is allowed because upstream is
//    undocumented.

//! The vendored Respire implementation (`AMACB/respire` @ `fd20d38`), revised.

// Vendored code keeps upstream's style so that the diff against upstream stays
// readable. Only clippy *style / complexity* lints (and the workspace's curated pedantic ones:
// `cast_lossless`, `explicit_iter_loop`, `redundant_closure_for_method_calls`,
// `return_self_not_must_use`, `semicolon_if_nothing_returned`) are allowed here; the correctness
// and suspicious groups stay on.
//
// `clippy::todo` and `clippy::dbg_macro` (workspace lints) are allowed for the same reason:
// upstream marks three operators as unimplemented (`MulAssign` of coefficient-form ring
// elements, `Sub` of `IntModPoly`: `todo!()`; never reached by the scheme, which multiplies in
// evaluation form only) and one test prints with `dbg!` on failure.
#![allow(missing_docs)]
// Upstream types do not derive `Debug`; the workspace lint `missing_debug_implementations` is allowed
// for the vendored subtree for the same reason (the diff against upstream stays readable).
#![allow(missing_debug_implementations)]
#![allow(
    clippy::cast_lossless,
    clippy::dbg_macro,
    clippy::empty_line_after_doc_comments,
    clippy::explicit_iter_loop,
    clippy::manual_div_ceil,
    clippy::needless_borrow,
    clippy::needless_range_loop,
    clippy::redundant_closure_for_method_calls,
    clippy::return_self_not_must_use,
    clippy::semicolon_if_nothing_returned,
    clippy::todo,
    clippy::upper_case_acronyms
)]

pub mod math;
pub mod scheme;

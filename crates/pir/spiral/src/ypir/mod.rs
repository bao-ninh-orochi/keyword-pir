//! YPIR+SP (YPIR with a SimplePIR first pass), phase 1: a scalar port of the reference at the reference
//! parameters. No `IndexPir` yet; the wrapper is phase 2.
//!
//! The scheme is the "SimplePIR variant" of Section 4.3 of Menon and Wu, "YPIR: High-Throughput Single-Server PIR
//! with Silent Preprocessing" (USENIX Security 2024). The server precomputes `H = A^T DB` and the CDKS packing
//! tables once (`server`), the client sends a fresh RLWE selection query and fresh packing keys per query
//! (`client`, P9: the matrix `A` is the fixed public one, so a reused secret would leak), the server computes the
//! first pass (`firstpass`), packs the `d` LWE ciphertexts of an instance into one RLWE ciphertext with the
//! precomputed tables (`packing`), and switches the modulus (`modswitch`). The ring degree, the moduli and every
//! constant are in `params`; `ring` holds the helper functions of the reference and the five functions of its
//! `spiral-rs` fork that the vendored `spiral` module lacks.
//!
//! Nothing here is part of the public API: the module is `#[doc(hidden)]` and its users are the tests and,
//! later, the phase-2 wrapper.

// phase 1: the IndexPir wrapper (phase 2) is the user of these
#![allow(dead_code)]
#![allow(missing_docs)]
#![allow(missing_debug_implementations)]
#![allow(
    clippy::assign_op_pattern,
    clippy::cast_lossless,
    clippy::explicit_auto_deref,
    clippy::explicit_iter_loop,
    clippy::manual_div_ceil,
    clippy::manual_memcpy,
    clippy::needless_borrow,
    clippy::needless_pass_by_value,
    clippy::needless_range_loop,
    clippy::ptr_arg,
    clippy::return_self_not_must_use,
    clippy::semicolon_if_nothing_returned,
    clippy::too_many_arguments,
    clippy::type_complexity,
    clippy::uninlined_format_args,
    clippy::unnecessary_cast
)]

pub mod client;
pub mod firstpass;
pub mod layout;
pub mod modswitch;
pub mod noise;
pub mod packing;
#[cfg(test)]
mod packing_ref;
pub mod params;
pub mod pir;
pub mod ring;
pub mod server;
pub mod wire;

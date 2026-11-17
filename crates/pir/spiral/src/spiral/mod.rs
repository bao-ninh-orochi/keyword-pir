// PORTED-FROM: interleaved-bff-pir crates/ibff-spiral/src/spiral/mod.rs @ 7e440a716e416635608548d506045081bfbf953b (MIT, Copyright (c) 2023, Blyss Inc.)
// Changed: `pub mod shuffle;` is added (the `rand` shuffle, see `shuffle.rs`) and `#![allow(missing_debug_implementations)]`
// (the workspace lint; `Client` holds the secret key, so no derived `Debug`). The `ibff_spiral` paths of the
// kept header below are `keyword_pir_spiral` here.
// PORTED-FROM: blyssprivacy/sdk lib/spiral-rs/src/lib.rs @ fdb7206 (MIT, Copyright (c) 2023, Blyss Inc.)
// Changed:
//  - `crate::` paths become `crate::spiral::` (the vendored modules live under
//    `ibff_spiral::spiral`); rustfmt line wrapping only.
//  - Not vendored: `key_value.rs` (sha2-based key-value service layer) and
//    `aligned_memory.rs` (unsafe aligned allocation); the `server` module is no longer behind the
//    rayon feature gate.
//  - Clippy style/complexity lints are allowed for the vendored modules (justification in the
//    file); `missing_docs` is allowed because upstream is undocumented.

// Vendored code keeps upstream's style so that the diff against upstream stays
// readable. Only clippy *style / complexity* lints are allowed here; the
// correctness and suspicious groups stay on.

#![allow(missing_docs)]
// `Client` holds the secret key (no derived `Debug`, which would print it) and the matrices are large;
// the phase-2 wrapper types carry redacted `Debug` impls.
#![allow(missing_debug_implementations)]
#![allow(
    clippy::assign_op_pattern,
    clippy::cast_lossless,
    clippy::empty_line_after_doc_comments,
    clippy::explicit_auto_deref,
    clippy::explicit_iter_loop,
    clippy::let_and_return,
    clippy::manual_div_ceil,
    clippy::manual_memcpy,
    clippy::map_flatten,
    clippy::needless_borrow,
    clippy::needless_pass_by_value,
    clippy::needless_late_init,
    clippy::needless_range_loop,
    clippy::needless_return,
    clippy::ptr_arg,
    clippy::redundant_closure,
    clippy::return_self_not_must_use,
    clippy::semicolon_if_nothing_returned,
    clippy::too_many_arguments,
    clippy::uninlined_format_args,
    clippy::unnecessary_cast,
    clippy::useless_vec
)]

pub mod arith;
pub mod discrete_gaussian;
pub mod noise_estimate;
pub mod number_theory;
pub mod shuffle;
pub mod util;

pub mod gadget;
pub mod ntt;
pub mod params;
pub mod poly;

pub mod client;

pub mod server;

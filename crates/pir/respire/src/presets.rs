// PORTED-FROM: interleaved-bff-pir crates/ibff-respire/src/presets.rs @ 7e440a716e416635608548d506045081bfbf953b (Apache-2.0)
// Changed: Only the parameters and the shape types are kept (lines 62-75 and `SharedSet` 94-157, the five shared sets
//   at 323-344, 431-452, 539-560, 647-668 and 755-776, and the `shapes` module 861-900). Not ported: the keyword
//   modes (`PresetMode`), `StudyMode`/`ModeShape`/`RespirePreset` (the study's numbers), the registry and
//   `ShapeVisitor`. The shape types are named by the cell size and `d` of the study and by the `full` shape of
//   each set (the whole array, one database); the keyword modes `merge` and `partite` are not an index PIR's
//   business. `DevShape` is the dev set at the shape the study calls its `merge`/`partite` shape (64, 4); `ToyShape` (8, 1) is
//   new, for the conformance suites.
//   `Limits` is `keyword_pir_core::Limits`. PROVISIONAL (lead ruling P10: the lattice estimator, see below): every
//   number below. P10 change: the ring-1 error width 9.9 becomes 11.279828 (std 4.5) and the ring-2 secret and
//   error width of the `D2 = 512` sets 253.6 becomes 275.73 (std 110); the sets with `D2 = 2048` are unchanged.

//! The Respire parameter sets and shape types the `IndexPir` wrapper is built for.
//!
//! # Provisional
//!
//! Every number here is the parameter study's choice for the keyword-PIR experiments, copied from
//! `interleaved-bff-pir` (`presets.rs` @ 7e440a7), not a security-reviewed set. Lines cited below are that file's.
//! They are kept in this one module so that a ruling on the security instance changes only this file.
//!
//! - Ring `D1 = 2048`, `Q1 = Q1A * Q1B = 268369921 * 249561089` (about 2^55.9), error width 11.279828 (std 4.5; the
//!   study and the paper have 9.9), RLWE/GSW secret uniform over `[-7, 7]` (`SECRET_BOUND = 7`): lines 62-75; paper
//!   Sec. 4.1, Table 3. The `D2 = 512` sets have a ring-2 secret and error of width 275.73 (std 110; the study and
//!   the paper have 253.6). Both are P10: the lattice estimator's full cost (`reports/S0-security.md` section 5.2)
//!   gives 128.77 and 129.65 bits (the study's widths 127.97 and 127.89).
//! - Gadget lengths `T_PROJ_SHORT = 5`, `T_PROJ_LONG = 26`, `T_RLWE_TO_GSW = 3`, `T_VECTORIZE = 2` (the study's
//!   re-tuning; the paper's Table 5 has 4, 20, 4 and `T_GSW = 8` for `p = 16`), `p = 32`.
//! - Per set `T_GSW`, `D3 = D2`, `Q2`, `Q3` and the compression width: the `SharedSet` literals below.
//! - The `full` shapes `(DIM1, nu2)`: lines 403-404, 511-512, 619-620, 727-728. `DevShape`: 783-784.

use crate::respire;
use crate::respire::scheme::{RespireParams, RespireParamsExpanded};
use keyword_pir_core::Limits;

/// Allocation ceiling for the paper-scale databases, in `u32` words (the largest, [`L1024D3Full`], is about
/// 17.25 GiB): use it with `RespirePir::with_limits`.
pub const PRESET_LIMITS: Limits = Limits {
    max_buffer_words: 1 << 35,
};

/// First CRT prime of `Q1 = Q1A * Q1B` (line 67).
pub const Q1A: u64 = 268369921;
/// Second CRT prime of `Q1` (line 69).
pub const Q1B: u64 = 249561089;
/// Ring dimension `D1` of `R_{Q1}` (line 71).
pub const D1: usize = 2048;
/// Error width of the encodings (ring 1) and of the vectorisation key, in millionths: 11.279828 = 4.5 * sqrt(2 pi),
/// i.e. standard deviation 4.5. P10: the full lattice estimator (commit 7d59f86, MATZOV) gives 128.77 bits for it
/// (`reports/S0-security.md` section 5.2, row `v_rs1_err4.5`); the study's 9.9 (std 3.95) gives 127.97. The
/// vectorisation key's secret and error use the same width (set 2a' of the same report).
pub const ERROR_WIDTH_MILLIONTHS: u64 = 11_279_828;
/// Bound `B` of the RLWE/GSW secret, uniform over `[-B, B]` (line 75; P7).
pub const SECRET_BOUND: u64 = 7;

/// The parameter set of a study configuration: everything but the database shape.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SharedSet {
    /// Gadget length of the GSW encodings (`T_GSW`).
    pub t_gsw: usize,
    /// Gadget length of the short automorphism keys (`T_PROJ_SHORT`).
    pub t_proj_short: usize,
    /// Gadget length of the long automorphism keys (`T_PROJ_LONG`).
    pub t_proj_long: usize,
    /// Gadget length of the RLWE-to-GSW key (`T_RLWE_TO_GSW`).
    pub t_rlwe_to_gsw: usize,
    /// Gadget length of the vectorisation key (`T_VECTORIZE`).
    pub t_vectorize: usize,
    /// Plaintext modulus `p`.
    pub p: u64,
    /// Coefficients per record `D3`.
    pub d3: usize,
    /// Dimension `D2` of the compression target.
    pub d2: usize,
    /// Compression modulus `Q2`.
    pub q2: u64,
    /// Final modulus `Q3`.
    pub q3: u64,
    /// Error width of the compression key, in millionths (`D2 = 512`: 275.73 = 110 * sqrt(2 pi), std 110, P10).
    pub error_width_compress_millionths: u64,
    /// Width of the compression target secret, in millionths (as the error width).
    pub secret_width_compress_millionths: u64,
}

impl SharedSet {
    /// The expanded parameter set at the shape `(dim1, nu2)`.
    pub const fn params(&self, dim1: usize, nu2: usize) -> RespireParamsExpanded {
        RespireParams {
            Q1A,
            Q1B,
            D1,
            T_GSW: self.t_gsw,
            T_PROJ_SHORT: self.t_proj_short,
            T_PROJ_LONG: self.t_proj_long,
            T_RLWE_TO_GSW: self.t_rlwe_to_gsw,
            T_VECTORIZE: self.t_vectorize,
            BATCH_SIZE: 1,
            N_VEC: 1,
            ERROR_WIDTH_MILLIONTHS,
            ERROR_WIDTH_VEC_MILLIONTHS: ERROR_WIDTH_MILLIONTHS,
            ERROR_WIDTH_COMPRESS_MILLIONTHS: self.error_width_compress_millionths,
            SECRET_BOUND,
            SECRET_WIDTH_VEC_MILLIONTHS: ERROR_WIDTH_MILLIONTHS,
            SECRET_WIDTH_COMPRESS_MILLIONTHS: self.secret_width_compress_millionths,
            P: self.p,
            D3: self.d3,
            DIM1: dim1,
            NU2: nu2,
            Q3: self.q3,
            Q2: self.q2,
            D2: self.d2,
        }
        .expand()
    }
}

/// `respire-l256-d3`: 256-byte values, `d = 3` (lines 332-345).
pub const L256_D3: SharedSet = SharedSet {
    t_gsw: 9,
    t_proj_short: 5,
    t_proj_long: 26,
    t_rlwe_to_gsw: 3,
    t_vectorize: 2,
    p: 32,
    d3: 512,
    d2: 512,
    q2: 16760833,
    q3: 512,
    // P10: ring 2 (`D2 = 512`, `Q2 = 16760833`), secret and error discrete Gaussian of std 110 = width 275.73: 129.65
    // bits (`reports/S0-security.md` section 5.2, row `v_rs2_512_err110.0`); the study's width 253.6 (std 101.17)
    // gives 127.89.
    error_width_compress_millionths: 275_730_000,
    secret_width_compress_millionths: 275_730_000,
};

/// `respire-l256-d4`: 256-byte values, `d = 4` (lines 440-453).
pub const L256_D4: SharedSet = SharedSet {
    q3: 1024,
    ..L256_D3
};

/// `respire-l1024-d3`: 1024-byte values, `d = 3` (lines 548-561).
pub const L1024_D3: SharedSet = SharedSet {
    d3: 2048,
    d2: 2048,
    q2: 249857,
    error_width_compress_millionths: 2001000,
    secret_width_compress_millionths: 2001000,
    ..L256_D3
};

/// `respire-l1024-d4`: 1024-byte values, `d = 4` (lines 656-669); the same ring set as [`L1024_D3`].
pub const L1024_D4: SharedSet = L1024_D3;

/// `dev-respire-l256-d3`: the development set, not paper parameters (lines 764-777).
pub const DEV: SharedSet = SharedSet {
    t_gsw: 8,
    q3: 1024,
    ..L256_D3
};

/// Parameters of [`L256D3Full`]: `(DIM1, nu2) = (552, 9)`.
pub const L256_D3_FULL: RespireParamsExpanded = L256_D3.params(552, 9);
/// Parameters of [`L256D4Full`]: `(526, 9)`.
pub const L256_D4_FULL: RespireParamsExpanded = L256_D4.params(526, 9);
/// Parameters of [`L1024D3Full`]: `(1104, 10)`.
pub const L1024_D3_FULL: RespireParamsExpanded = L1024_D3.params(1104, 10);
/// Parameters of [`L1024D4Full`]: `(1052, 10)`.
pub const L1024_D4_FULL: RespireParamsExpanded = L1024_D4.params(1052, 10);
/// Parameters of [`DevShape`]: `(64, 4)`.
pub const DEV_SHAPE: RespireParamsExpanded = DEV.params(64, 4);
/// Parameters of [`ToyShape`]: `(8, 1)`.
pub const TOY_SHAPE: RespireParamsExpanded = DEV.params(8, 1);

/// 256-byte values (cells of up to `D3 = 512` elements of `Z_32`), `d = 3`, the whole array: 1130496 records.
pub type L256D3Full = respire!(L256_D3_FULL);
/// 256-byte values, `d = 4`, the whole array: 1077248 records.
pub type L256D4Full = respire!(L256_D4_FULL);
/// 1024-byte values (cells of up to `D3 = 2048` elements), `d = 3`, the whole array: 1130496 records.
pub type L1024D3Full = respire!(L1024_D3_FULL);
/// 1024-byte values, `d = 4`, the whole array: 1077248 records.
pub type L1024D4Full = respire!(L1024_D4_FULL);
/// The development shape (not paper parameters): 4096 records of up to 512 elements. Small enough for tests.
pub type DevShape = respire!(DEV_SHAPE);
/// The smallest shape of the conformance suites (not from the study): the development set at `(DIM1, nu2) = (8, 1)`,
/// 64 records of up to 512 elements. One run of `Answer` takes about a quarter of the time of [`DevShape`], which
/// matters for the suites that run it a hundred times.
pub type ToyShape = respire!(TOY_SHAPE);

//! Parameter sets shared by the integration tests.
//!
//! The sets are the five of the parameter study, exactly as `interleaved-bff-pir`
//! `crates/ibff-respire/src/presets.rs` @ 7e440a7 lists them (`SharedSet` fields; the lines are
//! cited per set). The shared part of every set, `Q1A`, `Q1B`, `D1`, the error width and the
//! secret bound, is `presets.rs` lines 62-71. This crate has no presets module in phase 1, so the
//! tests build their shapes from these values.
#![allow(dead_code)]

use keyword_pir_respire::respire::scheme::{RespireParams, RespireParamsExpanded};

/// First CRT prime of `Q1 = Q1A * Q1B` (presets.rs:67).
pub const Q1A: u64 = 268369921;
/// Second CRT prime of `Q1` (presets.rs:69).
pub const Q1B: u64 = 249561089;
/// Ring dimension `D1` (presets.rs:71).
pub const D1: usize = 2048;
/// Error width in millionths, 9.9 (presets.rs:73).
pub const ERROR_WIDTH_MILLIONTHS: u64 = 9_900_000;
/// The secret bound `B` (presets.rs:75): the secret is uniform over `[-B, B]` (the paper's U[-7, 7]).
pub const SECRET_BOUND: u64 = 7;

/// The parameters that vary between the study's sets.
#[derive(Clone, Copy)]
pub struct Set {
    pub t_gsw: usize,
    pub d3: usize,
    pub d2: usize,
    pub q2: u64,
    pub q3: u64,
    pub error_width_compress_millionths: u64,
}

impl Set {
    /// The expanded parameters at the shape `(dim1, nu2)`. `T_PROJ_SHORT = 5`, `T_PROJ_LONG = 26`,
    /// `T_RLWE_TO_GSW = 3`, `T_VECTORIZE = 2`, `P = 32` and the compression secret width equal to
    /// the compression error width hold for all five sets.
    pub const fn params(&self, dim1: usize, nu2: usize) -> RespireParamsExpanded {
        self.base(dim1, nu2).expand()
    }

    /// The unexpanded parameters of [`Set::params`].
    pub const fn base(&self, dim1: usize, nu2: usize) -> RespireParams {
        RespireParams {
            Q1A,
            Q1B,
            D1,
            T_GSW: self.t_gsw,
            T_PROJ_SHORT: 5,
            T_PROJ_LONG: 26,
            T_RLWE_TO_GSW: 3,
            T_VECTORIZE: 2,
            BATCH_SIZE: 1,
            N_VEC: 1,
            ERROR_WIDTH_MILLIONTHS,
            ERROR_WIDTH_VEC_MILLIONTHS: ERROR_WIDTH_MILLIONTHS,
            ERROR_WIDTH_COMPRESS_MILLIONTHS: self.error_width_compress_millionths,
            SECRET_BOUND,
            SECRET_WIDTH_VEC_MILLIONTHS: ERROR_WIDTH_MILLIONTHS,
            SECRET_WIDTH_COMPRESS_MILLIONTHS: self.error_width_compress_millionths,
            P: 32,
            D3: self.d3,
            DIM1: dim1,
            NU2: nu2,
            Q3: self.q3,
            Q2: self.q2,
            D2: self.d2,
        }
    }
}

/// `respire-l256-d3` (presets.rs:333-344).
pub const L256_D3: Set = Set {
    t_gsw: 9,
    d3: 512,
    d2: 512,
    q2: 16760833,
    q3: 512,
    error_width_compress_millionths: 253_600_000,
};
/// `respire-l256-d4` (presets.rs:441-452).
pub const L256_D4: Set = Set {
    t_gsw: 9,
    d3: 512,
    d2: 512,
    q2: 16760833,
    q3: 1024,
    error_width_compress_millionths: 253_600_000,
};
/// `respire-l1024-d3` (presets.rs:549-560).
pub const L1024_D3: Set = Set {
    t_gsw: 9,
    d3: 2048,
    d2: 2048,
    q2: 249857,
    q3: 512,
    error_width_compress_millionths: 2_001_000,
};
/// `respire-l1024-d4` (presets.rs:657-668).
pub const L1024_D4: Set = Set {
    t_gsw: 9,
    d3: 2048,
    d2: 2048,
    q2: 249857,
    q3: 512,
    error_width_compress_millionths: 2_001_000,
};
/// `dev-respire-l256-d3` (presets.rs:765-776): the development set, not paper parameters.
pub const DEV: Set = Set {
    t_gsw: 8,
    d3: 512,
    d2: 512,
    q2: 16760833,
    q3: 1024,
    error_width_compress_millionths: 253_600_000,
};

/// The development set at its `merge`/`partite` shape: `DIM1 = 64`, `nu2 = 4` (presets.rs:782-784).
pub const DEV_PART: RespireParamsExpanded = DEV.params(64, 4);

/// A uniform value below `n`, for test data (the crate's own sampler).
pub fn below<R: keyword_pir_core::rand_core::Rng + ?Sized>(rng: &mut R, n: u64) -> u64 {
    keyword_pir_respire::respire::math::uniform::uniform_below(rng, n)
}

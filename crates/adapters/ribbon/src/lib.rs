//! # keyword-pir-ribbon
//!
//! The Ribbon adapter family: band words ([`word`]), bands ([`band`]), the elimination lane
//! ([`lane`]) and the `Z_{2^kappa}` solver ([`solve`]), the lane structure [`RibbonLanes`] that
//! core's placer and compose's `LanePlacement` run on, and the plain adapter [`Ribbon`].
//!
//! Placement and rho fitting live in `keyword_pir_core::lane` (D61); this crate supplies only what
//! is Ribbon specific.
//!
//! Hash labels (protocol constants, D77): [`BAND_LABEL`], [`PUBLIC_LANE_LABEL`],
//! [`FREE_ROWS_LABEL`], [`FINGERPRINT_LABEL`], [`ATTEMPT_LABEL`], [`SOLVE_LABEL`].

pub mod adapter;
pub mod band;
pub mod error;
pub mod lane;
pub mod lanes;
pub mod solve;
// Verbatim port (`ported.lock`): `word.rs` is not edited, so the two lints it trips are allowed here.
#[allow(clippy::return_self_not_must_use, clippy::explicit_iter_loop)]
pub mod word;

pub use adapter::{
    ATTEMPT_LABEL, DEFAULT_LOAD, FINGERPRINT_LABEL, Ribbon, RibbonPublic, SOLVE_LABEL,
};
pub use band::Band;
pub use error::RibbonError;
pub use lane::Lane;
pub use lanes::{BAND_LABEL, FREE_ROWS_LABEL, PUBLIC_LANE_LABEL, RibbonLanes, RibbonLanesPublic};
pub use solve::{FreeRows, LaneSolution, SliceRecords, SolveStats, solve_lane, verify_lane};
pub use word::{BandWord, U256};

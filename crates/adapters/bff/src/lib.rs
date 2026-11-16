//! # keyword-pir-bff
//!
//! The binary fuse filter adapter [`Bff`] (arity 3 or 4): windowed, decoded by a sum with every
//! coefficient 1, hence mergeable (`Sigma_hom`, `Interleave`). The geometry ([`BffGeometry`]),
//! the key-to-slot map ([`positions()`]) and the peeling construction are ported from LanePIR's
//! `lanepir-bff`; the adapter glue is new.
//!
//! Hash labels (protocol constants, D77): [`POSITIONS_LABEL`], [`FINGERPRINT_LABEL`],
//! [`ATTEMPT_LABEL`].
#![warn(missing_debug_implementations)]

pub mod adapter;
pub mod error;
pub mod geometry;
mod peel;
pub mod positions;

pub use adapter::{ATTEMPT_LABEL, Bff, BffPublic, DEFAULT_MAX_ATTEMPTS, FINGERPRINT_LABEL};
pub use error::BffError;
pub use geometry::BffGeometry;
pub use positions::{BffPositions, POSITIONS_LABEL, positions};

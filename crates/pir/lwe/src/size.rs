// PORTED-FROM: LanePIR crates/lanepir-lwe/src/size.rs @ 13b6a5a4cc3f17970893baf998638be9bd0509ad (Apache-2.0)
// Changed: adds `HEADER_BYTES`, `SEED_BYTES`, `public_bytes` and `client_resident_bytes` (design
// 04 10.1) and one test for them. The four original functions are unchanged.

//! Analytic byte sizes of queries, answers, hints, and databases.
//!
//! # Purpose
//!
//! Every LA-PIR object in this crate is a flat `Vec<u32>`, so its wire or
//! resident size is exactly its element count times 4 bytes — no framing,
//! no compression. These four functions are that arithmetic, kept in one
//! place so a size report (the bench crate's job to format) never
//! recomputes it by hand.
//!
//! # Design / architecture
//!
//! Every return type is `u64`: `ρ`, `ω`, and `n` are each `u32`, but a
//! product of two `u32`s (times 4) can exceed `u32::MAX` well within this
//! workspace's paper-scale shapes (e.g. `n · ω` at F-1024), so every
//! computation here widens before multiplying.
//!
//! # Related files
//!
//! `params.rs` (`Shape`), `matrix.rs` (`PublicMatrix`/`Database`/`Hint`,
//! whose actual buffer lengths these formulas describe), the bench
//! crate's size report (decimal-unit formatting is its job, not this
//! module's).

use crate::params::Shape;

/// Bytes per stored element (`u32`, native `q = 2^32` wraparound).
pub const BYTES_PER_ELEMENT: u64 = 4;

/// Wire size of a dense query vector: `4ρ` bytes.
pub fn query_bytes(shape: Shape) -> u64 {
    u64::from(shape.rows()) * BYTES_PER_ELEMENT
}

/// Wire size of an answer vector: `4ω` bytes.
pub fn answer_bytes(shape: Shape) -> u64 {
    u64::from(shape.cols()) * BYTES_PER_ELEMENT
}

/// Wire size of the hint `H`: `4nω` bytes.
pub fn hint_bytes(lwe_dim: u32, shape: Shape) -> u64 {
    u64::from(lwe_dim) * u64::from(shape.cols()) * BYTES_PER_ELEMENT
}

/// Resident size of the database `D`: `4ρω` bytes.
pub fn database_bytes(shape: Shape) -> u64 {
    shape.cells() * BYTES_PER_ELEMENT
}

/// Bytes of the fixed header of a serialized public object (flavor, `κ`, centering, pad, then
/// `n`, `ρ`, `L`, `w`).
pub const HEADER_BYTES: u64 = 20;

/// Bytes of the public-matrix seed carried by a public object.
pub const SEED_BYTES: u64 = 32;

/// Payload bytes of a public object: header, matrix seed and hint, `4nω + 52` (design 04 10.1).
pub fn public_bytes(lwe_dim: u32, shape: Shape) -> u64 {
    HEADER_BYTES + SEED_BYTES + hint_bytes(lwe_dim, shape)
}

/// Bytes a client holds while `A` is resident: `4ρn` for `Aᵀ` plus the hint, `4ρn + 4nω`.
pub fn client_resident_bytes(lwe_dim: u32, shape: Shape) -> u64 {
    u64::from(shape.rows()) * u64::from(lwe_dim) * BYTES_PER_ELEMENT + hint_bytes(lwe_dim, shape)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_match_element_count_times_four() {
        let shape = Shape::new(300, 5000).unwrap();
        assert_eq!(query_bytes(shape), 300 * 4);
        assert_eq!(answer_bytes(shape), 5000 * 4);
        assert_eq!(hint_bytes(1566, shape), 1566u64 * 5000 * 4);
        assert_eq!(database_bytes(shape), 300u64 * 5000 * 4);
    }

    /// `n · ω · 4` for a large synthetic shape overflows what a `u32`
    /// could hold, but must not overflow the `u64` these functions
    /// return (every real product is computed after widening to `u64`,
    /// not multiplied in `u32` and then widened).
    #[test]
    fn hint_bytes_does_not_overflow_u32() {
        let shape = Shape::new(100_000, 200_000).unwrap();
        let bytes = hint_bytes(8192, shape);
        assert_eq!(bytes, 8192u64 * 200_000 * 4);
        assert!(bytes > u64::from(u32::MAX));
    }

    #[test]
    fn public_and_client_bytes_follow_the_design_formulas() {
        let shape = Shape::new(300, 64).unwrap();
        assert_eq!(public_bytes(1566, shape), 52 + 4 * 1566u64 * 64);
        assert_eq!(
            client_resident_bytes(1566, shape),
            4 * 300u64 * 1566 + 4 * 1566u64 * 64
        );
    }

    #[test]
    fn database_bytes_does_not_overflow_u32() {
        let shape = Shape::new(100_000, 100_000).unwrap();
        let bytes = database_bytes(shape);
        assert_eq!(bytes, 100_000u64 * 100_000 * 4);
        assert!(bytes > u64::from(u32::MAX));
    }
}

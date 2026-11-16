// PORTED-FROM: LanePIR crates/lanepir-lwe/src/scheme.rs @ 13b6a5a4cc3f17970893baf998638be9bd0509ad (Apache-2.0)
// Changed: `rand::CryptoRng` becomes `rand_core::CryptoRng` (rand_core 0.10) in the trait, both
// impls and their docs; the tests import `rand_core::SeedableRng`. One behavioural edit (D116):
// `Frodo::DEFAULT_CENTERING` is `Centered` (LanePIR: `Canonical`), so FrodoPIR stores its cells
// in `[-p/2, p/2)` as SimplePIR does; the module and item docs and `frodo_constants_match_appendix_c`
// say so.
// Review round 2026-11-12: adds `LweScheme::WIRE_ID` (Frodo 1, Simple 2; the two ids are reserved
// to those types by `lwe.rs`), the wire id no longer follows from `NAME`.

// PORTED-FROM: IKPIR crates/ikpir-common/src/backend/frodo/params.rs @ fcfb2b5 (Apache-2.0)
// PORTED-FROM: IKPIR crates/ikpir-common/src/backend/simple/params.rs @ fcfb2b5 (Apache-2.0)
// Changed: `FrodoParams`/`SimpleParams`'s `DEFAULT_LWE_DIM`/`DEFAULT_SIGMA` become associated
// constants (`LweScheme::DEFAULT_LWE_DIM`, `Simple::SIGMA`) on the two zero-sized marker types
// `Simple`/`Frodo`, instead of fields on a runtime-constructed params value; adds
// `DEFAULT_CENTERING` (new, not in IKPIR: SimplePIR's Appendix C centering split). The `FrodoConfig`/
// `SimpleConfig` user-facing-knob split, and the runtime `seed`/`plaintext_bits` fields IKPIR's
// `FrodoParams`/`SimpleParams` carried, are dropped: seed and shape live in this crate's
// `PublicParams`/`Database`, not in the scheme marker.

//! The `LweScheme` trait and its two instantiations, SimplePIR and
//! FrodoPIR (paper: the two LA-PIR shapes of the LWE index PIR, Fig. `fig:lwe`
//! of the CSF paper).
//!
//! # Purpose
//!
//! `keyword-pir-lwe`'s engine (`engine.rs`) is written once, generic over `S:
//! LweScheme`; this module is the two-line specialization that picks a
//! secret/error distribution and a default `(n, centering)` per shape.
//! Selecting the scheme at a type parameter (rather than a runtime enum)
//! keeps the hot paths free of dynamic dispatch (workspace convention,
//! `CLAUDE.md` "Engineering conventions").
//!
//! # Design / architecture
//!
//! - **SimplePIR** (`Simple`): uniform secret over `Z_q`, discrete
//!   Gaussian error of width `σ = 6.4`, `n = 1275`, centered database
//!   cells (SimplePIR's Appendix C — the tighter tail its own analysis
//!   assumes).
//! - **FrodoPIR** (`Frodo`): ternary secret and error, `n = 1566`,
//!   centered database cells too (D116; LanePIR stored them canonical).
//!   Centering halves the largest cell magnitude, `‖col‖² ≤ ρ(p/2)²`
//!   instead of `ρp²`, which multiplies the tail exponent by 4. Decoding is
//!   unchanged (`p | q`, so `Δ·(v − p) ≡ Δ·v mod q`), and so are the
//!   query, the LWE instance, the sizes and the Answer kernel.
//! - Both marker types are zero-sized; every behavioural difference lives
//!   in the trait's associated constants and the two `sample_*` methods,
//!   which forward to `sampler.rs`.
//!
//! # Related files
//!
//! `sampler.rs` (the actual sampling primitives), `params.rs`
//! (`LweParams::for_scheme`, `Centering`), `engine.rs` (every `query`/
//! `prepare` call site is generic over `S: LweScheme`).

use crate::params::Centering;
use crate::sampler;

/// The error (and, for FrodoPIR, secret) distribution a scheme samples
/// from.
///
/// # Purpose
///
/// The runtime counterpart of `LweScheme::ERROR`: `bounds.rs`'s tail
/// formulas branch on it, and it is `Copy` so a caller can read
/// `S::ERROR` once and pass it around without touching `S` again.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ErrorDist {
    /// A discrete Gaussian of standard deviation `sigma` (SimplePIR,
    /// Fig. `fig:lwe` of the CSF paper).
    Gaussian {
        /// Standard deviation `σ`.
        sigma: f64,
    },
    /// Uniform over `{−1, 0, +1}` (FrodoPIR).
    Ternary,
}

/// The per-scheme specialization the LA-PIR engine (`engine.rs`) is generic
/// over.
///
/// # Purpose
///
/// Bundles everything that differs between SimplePIR and FrodoPIR: the
/// secret and error distributions (`prop:lin`'s `χ`), the default LWE
/// dimension `n` (the LanePIR paper's parameter appendix), the default `Centering`, and
/// a human-readable name.
///
/// # Constraints
///
/// `sample_secret`/`sample_error` must draw from a cryptographically
/// secure source (`R: rand_core::CryptoRng`) — the query's indistinguishability
/// (Fig. `fig:lwe` of the CSF paper) reduces to LWE only when the
/// secret and error are drawn from the scheme's stated distribution using
/// fresh, unpredictable randomness.
pub trait LweScheme: Copy + Default + Send + Sync + core::fmt::Debug + 'static {
    /// Human-readable scheme name (`"simple"` or `"frodo"`).
    const NAME: &'static str;
    /// Default LWE dimension `n` (the LanePIR paper's parameter appendix: `1275` for SimplePIR,
    /// `1566` for FrodoPIR).
    const DEFAULT_LWE_DIM: u32;
    /// Default database cell representation (`Centered` for both flavors since D116;
    /// the LanePIR paper's parameter appendix kept FrodoPIR canonical).
    const DEFAULT_CENTERING: Centering;
    /// The scheme's error distribution (and, for FrodoPIR, its secret
    /// distribution too).
    const ERROR: ErrorDist;
    /// The flavor id written to the header of a `Public` (byte 0) and checked by every client.
    ///
    /// `1` is [`Frodo`] and `2` is [`Simple`]; **both are reserved** to those two types, and
    /// `LwePir` refuses any other scheme that claims them (`Unsupported`), so a scheme of
    /// your own can neither pose as FrodoPIR or SimplePIR nor inherit their 128-bit security claim
    /// by choosing the name `"frodo"`. Pick another id (for example `0x80` and up). The wire
    /// decoder accepts only the two reserved ids, so the `Public` of another scheme works in
    /// process but does not round-trip through bytes.
    const WIRE_ID: u8;

    /// Fill `out` with a fresh LWE secret of length `out.len()` (uniform
    /// over `Z_q` for SimplePIR, uniform ternary for FrodoPIR).
    fn sample_secret<R: rand_core::CryptoRng + ?Sized>(rng: &mut R, out: &mut [u32]);

    /// Fill `out` with fresh LWE error terms of length `out.len()`
    /// (discrete Gaussian for SimplePIR, uniform ternary for FrodoPIR).
    fn sample_error<R: rand_core::CryptoRng + ?Sized>(rng: &mut R, out: &mut [u32]);
}

/// SimplePIR: uniform secret over `Z_q`, discrete-Gaussian error, `n =
/// 1275`, centered database cells.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Simple;

impl Simple {
    /// SimplePIR's error standard deviation (the discrete Gaussian of
    /// standard deviation σ = 6.4, Fig. `fig:lwe` of the CSF paper).
    pub const SIGMA: f64 = 6.4;
}

impl LweScheme for Simple {
    const NAME: &'static str = "simple";
    const DEFAULT_LWE_DIM: u32 = 1275;
    const DEFAULT_CENTERING: Centering = Centering::Centered;
    const ERROR: ErrorDist = ErrorDist::Gaussian {
        sigma: Simple::SIGMA,
    };
    const WIRE_ID: u8 = 2;

    fn sample_secret<R: rand_core::CryptoRng + ?Sized>(rng: &mut R, out: &mut [u32]) {
        sampler::sample_uniform_zq_into(rng, out);
    }

    fn sample_error<R: rand_core::CryptoRng + ?Sized>(rng: &mut R, out: &mut [u32]) {
        sampler::sample_discrete_gaussian_into(rng, Self::SIGMA, out);
    }
}

/// FrodoPIR: ternary secret and error, `n = 1566`, centered database
/// cells (D116).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Frodo;

impl LweScheme for Frodo {
    const NAME: &'static str = "frodo";
    const DEFAULT_LWE_DIM: u32 = 1566;
    const DEFAULT_CENTERING: Centering = Centering::Centered;
    const ERROR: ErrorDist = ErrorDist::Ternary;
    const WIRE_ID: u8 = 1;

    fn sample_secret<R: rand_core::CryptoRng + ?Sized>(rng: &mut R, out: &mut [u32]) {
        sampler::sample_ternary_into(rng, out);
    }

    fn sample_error<R: rand_core::CryptoRng + ?Sized>(rng: &mut R, out: &mut [u32]) {
        sampler::sample_ternary_into(rng, out);
    }
}

#[cfg(test)]
mod tests {
    //! Pins the per-scheme constants (the numbers the LanePIR paper's parameter appendix fixes) and
    //! that each scheme's samplers actually produce values of the
    //! claimed distribution's support.

    use super::*;

    #[test]
    fn simple_constants_match_appendix_c() {
        assert_eq!(Simple::NAME, "simple");
        assert_eq!(Simple::DEFAULT_LWE_DIM, 1275);
        assert_eq!(Simple::DEFAULT_CENTERING, Centering::Centered);
        assert_eq!(Simple::ERROR, ErrorDist::Gaussian { sigma: 6.4 });
        assert_eq!(Simple::WIRE_ID, 2);
    }

    #[test]
    fn frodo_constants_match_appendix_c() {
        assert_eq!(Frodo::NAME, "frodo");
        assert_eq!(Frodo::DEFAULT_LWE_DIM, 1566);
        // D116: centered as SimplePIR (LanePIR stored FrodoPIR cells canonical).
        assert_eq!(Frodo::DEFAULT_CENTERING, Centering::Centered);
        assert_eq!(Frodo::ERROR, ErrorDist::Ternary);
        assert_eq!(Frodo::WIRE_ID, 1);
    }

    #[test]
    fn frodo_sample_secret_is_ternary() {
        use rand_core::SeedableRng;
        let mut rng = rand_chacha::ChaCha20Rng::from_seed([7u8; 32]);
        let mut out = vec![0u32; 512];
        Frodo::sample_secret(&mut rng, &mut out);
        assert!(out.iter().all(|&v| v == 0 || v == 1 || v == u32::MAX));
        // reachability: every ternary value actually appears at this size.
        assert!(out.contains(&0));
        assert!(out.contains(&1));
        assert!(out.contains(&u32::MAX));
    }

    #[test]
    fn simple_sample_secret_is_not_trivially_ternary() {
        use rand_core::SeedableRng;
        let mut rng = rand_chacha::ChaCha20Rng::from_seed([7u8; 32]);
        let mut out = vec![0u32; 64];
        Simple::sample_secret(&mut rng, &mut out);
        // Uniform over Z_q: overwhelmingly likely to contain a value
        // outside {0, 1, u32::MAX} (reachability that the uniform sampler,
        // not a ternary one, is actually wired in).
        assert!(out.iter().any(|&v| v != 0 && v != 1 && v != u32::MAX));
    }
}

//! The small enums of the schema, and the recipe hash.

use crate::error::ValueError;
use crate::expr::Flavor;
use sha2::{Digest, Sha256};
use std::fmt;
use std::str::FromStr;

/// The four constructions (D65; never `gen`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Construction {
    /// `Sigma_gen`.
    Generic,
    /// `Sigma_part`.
    Partite,
    /// `Sigma_hom`.
    Homomorphic,
    /// `Sigma_lane`.
    Linear,
}

impl Construction {
    /// The id used in recipes and arm keys.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Construction::Generic => "generic",
            Construction::Partite => "partite",
            Construction::Homomorphic => "homomorphic",
            Construction::Linear => "linear",
        }
    }
}

impl Construction {
    /// The construction in the framework's terms: the one table of the four ids.
    #[must_use]
    pub fn kind(self) -> keyword_pir_core::ConstructionKind {
        use keyword_pir_core::ConstructionKind as K;
        match self {
            Construction::Generic => K::Generic,
            Construction::Partite => K::Partite,
            Construction::Homomorphic => K::Homomorphic,
            Construction::Linear => K::Linear,
        }
    }

    /// The recipe's name of a framework construction (`None` for a kind that no recipe can name).
    #[must_use]
    pub fn from_kind(k: keyword_pir_core::ConstructionKind) -> Option<Construction> {
        use keyword_pir_core::ConstructionKind as K;
        match k {
            K::Generic => Some(Construction::Generic),
            K::Partite => Some(Construction::Partite),
            K::Homomorphic => Some(Construction::Homomorphic),
            K::Linear => Some(Construction::Linear),
            _ => None,
        }
    }
}

impl FromStr for Construction {
    type Err = ValueError;

    fn from_str(s: &str) -> std::result::Result<Self, ValueError> {
        match s {
            "generic" => Ok(Construction::Generic),
            "partite" => Ok(Construction::Partite),
            "homomorphic" => Ok(Construction::Homomorphic),
            "linear" => Ok(Construction::Linear),
            _ => Err(ValueError::Construction { found: s.into() }),
        }
    }
}

/// The index-PIR catalogue id of a recipe.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PirKind {
    /// `FrodoPIR` (tall matrix).
    Frodo,
    /// `SimplePIR` (square matrix).
    Simple,
    /// `MockPir` (insecure; only the `mock` recipes).
    Mock,
}

impl PirKind {
    /// The catalogue id.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            PirKind::Frodo => "frodo",
            PirKind::Simple => "simple",
            PirKind::Mock => "mock",
        }
    }

    /// What `auto` means for this PIR.
    #[must_use]
    pub fn flavor(self) -> Flavor {
        match self {
            PirKind::Frodo => Flavor::Frodo,
            PirKind::Simple | PirKind::Mock => Flavor::Simple,
        }
    }

    /// The scheme default LWE dimension that `n = "auto"` resolves to (none for mock).
    #[must_use]
    pub fn default_n(self) -> Option<u32> {
        match self {
            PirKind::Frodo => Some(1566),
            PirKind::Simple => Some(1275),
            PirKind::Mock => None,
        }
    }
}

/// The matrix shape policy of the PIR (`pir.shape`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShapePolicy {
    /// The flavor's default (frodo one per row, simple square).
    Auto,
    /// One record per matrix row.
    OnePerRow,
    /// A square matrix.
    Square,
    /// `lanes(L)`: exactly `L` lanes.
    Lanes(u32),
}

impl fmt::Display for ShapePolicy {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ShapePolicy::Auto => f.write_str("auto"),
            ShapePolicy::OnePerRow => f.write_str("one_per_row"),
            ShapePolicy::Square => f.write_str("square"),
            ShapePolicy::Lanes(l) => write!(f, "lanes({l})"),
        }
    }
}

impl FromStr for ShapePolicy {
    type Err = ValueError;

    fn from_str(s: &str) -> std::result::Result<Self, ValueError> {
        match s {
            "auto" => Ok(ShapePolicy::Auto),
            "one_per_row" => Ok(ShapePolicy::OnePerRow),
            "square" => Ok(ShapePolicy::Square),
            _ => s
                .strip_prefix("lanes(")
                .and_then(|r| r.strip_suffix(')'))
                .and_then(|n| n.parse::<u32>().ok())
                .filter(|n| *n > 0)
                .map(ShapePolicy::Lanes)
                .ok_or_else(|| ValueError::Shape { found: s.into() }),
        }
    }
}

/// Where the keys and values come from. Only the synthetic store exists: a recipe that names a key-value file
/// is rejected when it is parsed, so no row can carry a recipe hash that claims data it did not measure.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Workload {
    /// Deterministic synthetic store (`keyword_pir_zoo::SyntheticKv`, keyed by the recipe seed).
    Synthetic,
}

/// The execution profile.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Profile {
    /// Single-threaded, no explicit SIMD.
    Reference,
    /// Threads only (D43); reported separately.
    Fast,
}

/// The refusal of `profile = "fast"`: no path maps a recipe's profile onto the LWE kernel, so such a recipe would run
/// the reference kernel and be labelled `fast` (D123). The zoo and the catalogue both refuse with this text.
pub const FAST_PROFILE_REFUSAL: &str = "profile fast (no path from a recipe to the fast kernel)";

impl Profile {
    /// `reference` or `fast`.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Profile::Reference => "reference",
            Profile::Fast => "fast",
        }
    }
}

/// The correctness target (D69).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeltaTarget {
    /// No gate: the bound is reported only.
    None,
    /// `2^log2` as the largest accepted failure probability.
    Log2(i32),
}

/// A recipe hash: `sha256:<hex>` of the canonical resolved form (D83).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct RecipeHash(pub(super) String);

impl RecipeHash {
    /// `sha256:<64 hex>`.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The first 12 hex digits (the `config` column of the CSV).
    #[must_use]
    pub fn short(&self) -> &str {
        let h = self.0.strip_prefix("sha256:").unwrap_or(&self.0);
        &h[..12.min(h.len())]
    }
}

impl fmt::Display for RecipeHash {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

pub(super) fn sha256_hex(text: &str) -> String {
    let d = Sha256::digest(text.as_bytes());
    let mut s = String::with_capacity(64);
    for b in &d {
        s.push_str(&format!("{b:02x}"));
    }
    s
}

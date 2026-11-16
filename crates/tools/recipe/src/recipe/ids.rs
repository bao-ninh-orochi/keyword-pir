//! Variant ids: `<base>@<value_bytes>[,d<arity>]`.

use crate::error::{RecipeError, Result};
use crate::pins;
use std::fmt;
use std::str::FromStr;

/// A variant id: `<base>@<value_bytes>[,d<arity>]`; a sweep has only the base.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct VariantId {
    /// Base id (kebab-case).
    pub base: String,
    /// Value size in bytes (`None` for sweeps).
    pub value_bytes: Option<u32>,
    /// BFF/SCF arity (`None` unless the recipe declares the `arity` axis).
    pub arity: Option<u32>,
}

/// A kebab-case base id: lowercase letters and digits joined by single dashes.
#[must_use]
pub fn valid_base_id(s: &str) -> bool {
    !s.is_empty()
        && s.split('-').all(|p| {
            !p.is_empty()
                && p.bytes()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        })
}

impl VariantId {
    /// The pin key `<value_bytes>[,d<arity>]` (`None` for a sweep).
    #[must_use]
    pub fn pin_key(&self) -> Option<String> {
        let vb = self.value_bytes?;
        Some(match self.arity {
            Some(a) => format!("{vb},d{a}"),
            None => vb.to_string(),
        })
    }

    /// The id as written inside a CSV field: `,` becomes `;` (D81 (1)).
    #[must_use]
    pub fn to_csv(&self) -> String {
        crate::result::csv_escape(&self.to_string())
    }

    /// Inverse of [`to_csv`](Self::to_csv).
    ///
    /// # Errors
    /// [`RecipeError::Variant`] when the text is not a variant id.
    pub fn from_csv(s: &str) -> Result<Self> {
        s.replace(';', ",").parse()
    }
}

impl fmt::Display for VariantId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.base)?;
        if let Some(k) = self.pin_key() {
            write!(f, "@{k}")?;
        }
        Ok(())
    }
}

impl FromStr for VariantId {
    type Err = RecipeError;

    fn from_str(s: &str) -> Result<Self> {
        let bad =
            || RecipeError::Variant(format!("`{s}` is not <base>[@<value_bytes>[,d<arity>]]"));
        let (base, rest) = match s.split_once('@') {
            Some((b, r)) => (b, Some(r)),
            None => (s, None),
        };
        if !valid_base_id(base) {
            return Err(bad());
        }
        let (value_bytes, arity) = match rest {
            None => (None, None),
            Some(r) => {
                if !pins::valid_pin_key(r) {
                    return Err(bad());
                }
                let (vb, ar) = match r.split_once(',') {
                    Some((a, b)) => (a, Some(b)),
                    None => (r, None),
                };
                let vb: u32 = vb.parse().map_err(|_| bad())?;
                let ar = match ar {
                    Some(a) => Some(a[1..].parse::<u32>().map_err(|_| bad())?),
                    None => None,
                };
                (Some(vb), ar)
            }
        };
        Ok(VariantId {
            base: base.to_string(),
            value_bytes,
            arity,
        })
    }
}

//! The error type of the recipe layer.
use crate::expr::ExprError;
use std::fmt;

/// Every failure of the recipe layer. Messages name the recipe and the field.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum RecipeError {
    /// The text is not valid TOML.
    Toml(String),
    /// Valid TOML that breaks the recipe schema (`keyword-pir/recipe/v1`).
    Schema(String),
    /// An adapter expression failed to parse or validate.
    Expr {
        /// Where the expression came from (for example the recipe id).
        context: String,
        /// The error, with its span in the expression text.
        error: ExprError,
    },
    /// A variant id is malformed, unknown or excluded.
    Variant(String),
    /// A pins table is malformed or could not be written.
    Pins(String),
    /// A CSV field cannot be written (D81 (1)).
    Csv(String),
}

impl fmt::Display for RecipeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RecipeError::Toml(m) => write!(f, "TOML error: {m}"),
            RecipeError::Schema(m) => write!(f, "recipe schema error: {m}"),
            RecipeError::Expr { context, error } => {
                write!(f, "adapter expression of {context}: {error}")
            }
            RecipeError::Variant(m) => write!(f, "variant error: {m}"),
            RecipeError::Pins(m) => write!(f, "pins error: {m}"),
            RecipeError::Csv(m) => write!(f, "CSV error: {m}"),
        }
    }
}

impl std::error::Error for RecipeError {}

/// Result alias of this crate.
pub type Result<T> = std::result::Result<T, RecipeError>;

/// A malformed value of one recipe field or one function-valued parameter: what `FromStr` for the policy types,
/// [`parse_master_seed`](crate::recipe::parse_master_seed), [`RhoPolicy::from_value`](crate::RhoPolicy::from_value) and
/// [`SegmentRule::from_value`](crate::SegmentRule::from_value) return. The `Display` text is the message the user
/// sees; a caller that wraps it adds the field or the recipe id.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum ValueError {
    /// `construction` is none of the four ids.
    Construction {
        /// The text that was given.
        found: String,
    },
    /// `pir.shape` is none of `one_per_row`, `square`, `lanes(L)` (`L > 0`) or `auto`.
    Shape {
        /// The text that was given.
        found: String,
    },
    /// `seeds.master` is neither `label:<text>` nor `0x` plus hex.
    SeedForm,
    /// `label:` with no text.
    SeedLabelEmpty,
    /// `0x` followed by something other than 64 hex digits.
    SeedHex,
    /// A number outside (0, 1] where a load or a fill is expected.
    NotUnitInterval {
        /// The argument, for example `fit_square fill`.
        what: &'static str,
    },
    /// A value that is not a non-negative integer below 2^32.
    NotSmallUint {
        /// The argument, for example `explicit rho`.
        what: &'static str,
    },
    /// `target_load` with a step that is not a positive number.
    StepNotPositive,
    /// `explicit(0)`.
    ExplicitZero,
    /// A rho policy called with the wrong number of arguments.
    Arity {
        /// The policy name.
        name: String,
    },
    /// A call that is not a rho policy.
    UnknownRhoPolicy {
        /// The called name.
        name: String,
    },
    /// A `rho=` value that is not a call.
    RhoForm,
    /// `pow2_load` with a number of arguments other than one.
    Pow2LoadArity,
    /// A `sizing=` value that is neither `pow2_load(..)` nor `from_num_items`.
    SizingForm,
}

impl fmt::Display for ValueError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ValueError::Construction { found } => write!(
                f,
                "construction must be generic, partite, homomorphic or linear, not `{found}`"
            ),
            ValueError::Shape { found } => write!(
                f,
                "shape must be one_per_row, square, lanes(L) or auto, not `{found}`"
            ),
            ValueError::SeedForm => {
                f.write_str("seeds.master must be `label:<text>` or `0x` + 64 hex digits")
            }
            ValueError::SeedLabelEmpty => f.write_str("seed label is empty"),
            ValueError::SeedHex => {
                f.write_str("a hex seed is 0x followed by 64 hex digits (32 bytes)")
            }
            ValueError::NotUnitInterval { what } => {
                write!(f, "{what} must be a number in (0, 1]")
            }
            ValueError::NotSmallUint { what } => {
                write!(f, "{what} must be a non-negative integer below 2^32")
            }
            ValueError::StepNotPositive => {
                f.write_str("target_load step must be a positive number")
            }
            ValueError::ExplicitZero => f.write_str("explicit rho must be positive"),
            ValueError::Arity { name } => write!(f, "wrong number of arguments for `{name}`"),
            ValueError::UnknownRhoPolicy { name } => write!(
                f,
                "unknown rho policy `{name}` (use fit_square, target_load or explicit)"
            ),
            ValueError::RhoForm => {
                f.write_str("rho must be fit_square(..), target_load(..), explicit(..) or auto")
            }
            ValueError::Pow2LoadArity => f.write_str("`pow2_load` takes one argument"),
            ValueError::SizingForm => f.write_str("sizing must be pow2_load(..) or from_num_items"),
        }
    }
}

impl std::error::Error for ValueError {}

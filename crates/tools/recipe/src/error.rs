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

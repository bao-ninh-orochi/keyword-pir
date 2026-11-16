//! The expression tree: spans, errors, values, parameters and the node type.

use std::fmt;

/// A byte range in the expression text.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Span {
    /// First byte.
    pub start: usize,
    /// One past the last byte.
    pub end: usize,
}

/// A parse or validation error with the span it refers to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExprError {
    /// What is wrong.
    pub message: String,
    /// Where it is wrong.
    pub span: Span,
}

impl ExprError {
    pub(super) fn new(message: impl Into<String>, span: Span) -> Self {
        ExprError {
            message: message.into(),
            span,
        }
    }

    /// The message, the source line and a caret line under the span.
    #[must_use]
    pub fn render(&self, src: &str) -> String {
        let start = self.span.start.min(src.len());
        // The caret sits under the line the span starts on, so a newline earlier in the text does not move it.
        let line_start = src
            .get(..start)
            .and_then(|s| s.rfind('\n'))
            .map_or(0, |i| i + 1);
        let line_end = src
            .get(start..)
            .and_then(|s| s.find('\n'))
            .map_or(src.len(), |i| start + i);
        let end = self.span.end.clamp(start, line_end);
        let pad = src.get(line_start..start).map_or(0, |s| s.chars().count());
        let width = src.get(start..end).map_or(1, |s| s.chars().count()).max(1);
        format!(
            "{}\n  {}\n  {}{}",
            self.message,
            src.get(line_start..line_end).unwrap_or(src),
            " ".repeat(pad),
            "^".repeat(width)
        )
    }
}

impl fmt::Display for ExprError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} (bytes {}..{})",
            self.message, self.span.start, self.span.end
        )
    }
}

impl std::error::Error for ExprError {}

/// A parameter value.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    /// An integer.
    Int(i64),
    /// A finite float (printed with a `.` so it never reads back as an int).
    Float(f64),
    /// `true` or `false`.
    Bool(bool),
    /// A double-quoted string.
    Str(String),
    /// A bare identifier (never `auto`, `true` or `false`).
    Ident(String),
    /// `?`: a hole, sweepable by `estimate`, an error in `run`.
    Hole,
    /// `auto`: resolved by the recipe layer per PIR flavor.
    Auto,
    /// A function value such as `fit_square(0.99)`.
    Call(String, Vec<Value>),
}

impl Value {
    /// The integer, if this is an `Int`.
    #[must_use]
    pub fn as_int(&self) -> Option<i64> {
        match self {
            Value::Int(i) => Some(*i),
            _ => None,
        }
    }

    /// The number as `f64`, if this is an `Int` or a `Float`.
    #[must_use]
    pub fn as_f64(&self) -> Option<f64> {
        match self {
            // Larger integers lose precision by design; only used for policy arguments which are validated to
            // small ranges.
            Value::Int(i) => Some(*i as f64),
            Value::Float(x) => Some(*x),
            _ => None,
        }
    }

    /// The identifier, if this is an `Ident`.
    #[must_use]
    pub fn as_ident(&self) -> Option<&str> {
        match self {
            Value::Ident(s) => Some(s),
            _ => None,
        }
    }
}

/// One `name=value` parameter with the span of the whole parameter.
#[derive(Clone, Debug)]
pub struct Param {
    /// Parameter name.
    pub name: String,
    /// Parameter value.
    pub value: Value,
    /// Span of `name=value` (ignored by equality).
    pub span: Span,
}

impl Param {
    /// A parameter with an empty span.
    pub fn new(name: impl Into<String>, value: Value) -> Self {
        Param {
            name: name.into(),
            value,
            span: Span::default(),
        }
    }
}

impl PartialEq for Param {
    fn eq(&self, other: &Self) -> bool {
        self.name == other.name && self.value == other.value
    }
}

/// The parameters of one node, in source order.
pub type ParamMap = Vec<Param>;

/// An adapter expression: a leaf adapter, or a compiler applied to an inner expression.
#[derive(Clone, Debug)]
pub enum AdapterExpr {
    /// `id{params}`: no inner expression.
    Leaf {
        /// Catalogue id.
        id: String,
        /// Parameters in source order.
        params: ParamMap,
        /// Span of the node.
        span: Span,
    },
    /// `id{params}(inner)`.
    Apply {
        /// Catalogue id.
        id: String,
        /// Parameters in source order.
        params: ParamMap,
        /// The wrapped expression.
        inner: Box<AdapterExpr>,
        /// Span of the node.
        span: Span,
    },
}

impl PartialEq for AdapterExpr {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (
                AdapterExpr::Leaf {
                    id: a, params: p, ..
                },
                AdapterExpr::Leaf {
                    id: b, params: q, ..
                },
            ) => a == b && p == q,
            (
                AdapterExpr::Apply {
                    id: a,
                    params: p,
                    inner: i,
                    ..
                },
                AdapterExpr::Apply {
                    id: b,
                    params: q,
                    inner: j,
                    ..
                },
            ) => a == b && p == q && i == j,
            _ => false,
        }
    }
}

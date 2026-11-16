//! The adapter-expression grammar (D35, D66).
//!
//! ```text
//! expr   := ident [ '{' [ params ] '}' ] [ '(' expr ')' ]
//! params := param { ',' param }
//! param  := ident '=' value
//! value  := int | float | bool | string | ident | '?' | 'auto'
//!         | ident '(' [ value { ',' value } ] ')'
//! int    := [ '-' ] digit { [ '_' ] digit }
//! ```
//!
//! `bff{}` is `bff`. Digits may be separated by single underscores (`1_000`, as in TOML); the printed form
//! never has them.
//!
//! [`parse`] is purely syntactic: it knows no catalogue id, so `parse(print(e)) == e` holds for every tree
//! the parser can produce, and for any tree built by hand whose identifiers match the grammar's `ident`
//! (and are not `true`, `false` or `auto`) and whose floats are finite. The public constructors do not check
//! this: a hand-built `Value::Ident("true")` or `Value::Float(f64::NAN)` prints text that does not read back.
//! [`AdapterExpr::validate`] checks
//! the tree against the static table of known ids ([`known_ids`]) and
//! [`AdapterExpr::resolve`] fills defaults and resolves `auto` per PIR flavor.
//! Equality of trees ignores spans.

use crate::error::ValueError;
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
    fn new(message: impl Into<String>, span: Span) -> Self {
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
            #[allow(clippy::cast_precision_loss)]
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

fn fmt_float(x: f64) -> String {
    let s = format!("{x}");
    if s.contains(['.', 'e', 'E']) || !x.is_finite() {
        s
    } else {
        format!("{s}.0")
    }
}

impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Value::Int(i) => write!(f, "{i}"),
            Value::Float(x) => f.write_str(&fmt_float(*x)),
            Value::Bool(b) => write!(f, "{b}"),
            Value::Str(s) => {
                f.write_str("\"")?;
                for c in s.chars() {
                    match c {
                        '"' => f.write_str("\\\"")?,
                        '\\' => f.write_str("\\\\")?,
                        '\n' => f.write_str("\\n")?,
                        '\t' => f.write_str("\\t")?,
                        '\r' => f.write_str("\\r")?,
                        c => write!(f, "{c}")?,
                    }
                }
                f.write_str("\"")
            }
            Value::Ident(s) => f.write_str(s),
            Value::Hole => f.write_str("?"),
            Value::Auto => f.write_str("auto"),
            Value::Call(name, args) => {
                write!(f, "{name}(")?;
                for (i, a) in args.iter().enumerate() {
                    if i > 0 {
                        f.write_str(",")?;
                    }
                    write!(f, "{a}")?;
                }
                f.write_str(")")
            }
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

impl fmt::Display for AdapterExpr {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fn head(f: &mut fmt::Formatter<'_>, id: &str, params: &[Param]) -> fmt::Result {
            f.write_str(id)?;
            if !params.is_empty() {
                f.write_str("{")?;
                for (i, p) in params.iter().enumerate() {
                    if i > 0 {
                        f.write_str(",")?;
                    }
                    write!(f, "{}={}", p.name, p.value)?;
                }
                f.write_str("}")?;
            }
            Ok(())
        }
        match self {
            AdapterExpr::Leaf { id, params, .. } => head(f, id, params),
            AdapterExpr::Apply {
                id, params, inner, ..
            } => {
                head(f, id, params)?;
                write!(f, "({inner})")
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Parser
// ---------------------------------------------------------------------------

const MAX_DEPTH: usize = 32;

/// Parse an expression. Syntax only: ids and parameters are not checked
/// (see [`AdapterExpr::validate`]). Nesting is limited to 32 levels.
///
/// # Errors
/// An [`ExprError`] with the span of the offending text.
pub fn parse(src: &str) -> Result<AdapterExpr, ExprError> {
    let mut p = Parser {
        src,
        pos: 0,
        depth: 0,
    };
    let e = p.expr()?;
    p.ws();
    if p.pos != src.len() {
        return Err(p.err_here("unexpected input after the expression"));
    }
    Ok(e)
}

struct Parser<'a> {
    src: &'a str,
    pos: usize,
    depth: usize,
}

fn is_ident_start(c: u8) -> bool {
    c.is_ascii_alphabetic() || c == b'_'
}

fn is_ident_cont(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_' || c == b'-'
}

impl Parser<'_> {
    fn bytes(&self) -> &[u8] {
        self.src.as_bytes()
    }

    fn peek(&self) -> Option<u8> {
        self.bytes().get(self.pos).copied()
    }

    fn ws(&mut self) {
        while self.peek().is_some_and(|c| c.is_ascii_whitespace()) {
            self.pos += 1;
        }
    }

    fn err_here(&self, msg: &str) -> ExprError {
        let end = self.src[self.pos..]
            .chars()
            .next()
            .map_or(self.pos, |c| self.pos + c.len_utf8());
        ExprError::new(
            msg,
            Span {
                start: self.pos,
                end,
            },
        )
    }

    fn expect(&mut self, c: u8, what: &str) -> Result<(), ExprError> {
        if self.peek() == Some(c) {
            self.pos += 1;
            Ok(())
        } else {
            Err(self.err_here(&format!("expected {what}")))
        }
    }

    fn enter(&mut self) -> Result<(), ExprError> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return Err(self.err_here("expression nested too deeply"));
        }
        Ok(())
    }

    fn ident(&mut self) -> Result<(String, Span), ExprError> {
        let start = self.pos;
        if !self.peek().is_some_and(is_ident_start) {
            return Err(self.err_here("expected an identifier"));
        }
        while self.peek().is_some_and(is_ident_cont) {
            self.pos += 1;
        }
        Ok((
            self.src[start..self.pos].to_string(),
            Span {
                start,
                end: self.pos,
            },
        ))
    }

    fn expr(&mut self) -> Result<AdapterExpr, ExprError> {
        self.enter()?;
        self.ws();
        let start = self.pos;
        let (id, _) = self.ident()?;
        let mut end = self.pos;
        self.ws();
        let mut params = Vec::new();
        if self.peek() == Some(b'{') {
            self.pos += 1;
            params = self.params()?;
            end = self.pos;
            self.ws();
        }
        let out = if self.peek() == Some(b'(') {
            self.pos += 1;
            let inner = self.expr()?;
            self.ws();
            self.expect(b')', "')' closing the inner expression")?;
            end = self.pos;
            AdapterExpr::Apply {
                id,
                params,
                inner: Box::new(inner),
                span: Span { start, end },
            }
        } else {
            AdapterExpr::Leaf {
                id,
                params,
                span: Span { start, end },
            }
        };
        self.depth -= 1;
        Ok(out)
    }

    fn params(&mut self) -> Result<ParamMap, ExprError> {
        let mut out: ParamMap = Vec::new();
        let mut seen = std::collections::BTreeSet::new();
        self.ws();
        if self.peek() == Some(b'}') {
            self.pos += 1;
            return Ok(out);
        }
        loop {
            self.ws();
            let start = self.pos;
            let (name, nspan) = self.ident()?;
            self.ws();
            self.expect(b'=', "'=' after the parameter name")?;
            self.ws();
            let value = self.value()?;
            let span = Span {
                start,
                end: self.pos,
            };
            if !seen.insert(name.clone()) {
                return Err(ExprError::new(
                    format!("parameter `{name}` given twice"),
                    nspan,
                ));
            }
            out.push(Param { name, value, span });
            self.ws();
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b'}') => {
                    self.pos += 1;
                    return Ok(out);
                }
                _ => return Err(self.err_here("expected ',' or '}'")),
            }
        }
    }

    fn value(&mut self) -> Result<Value, ExprError> {
        self.enter()?;
        let v = match self.peek() {
            Some(b'?') => {
                self.pos += 1;
                Value::Hole
            }
            Some(b'"') => self.string()?,
            Some(c) if c.is_ascii_digit() || c == b'-' => self.number()?,
            Some(c) if is_ident_start(c) => {
                let (name, _) = self.ident()?;
                let save = self.pos;
                self.ws();
                if self.peek() == Some(b'(') {
                    self.pos += 1;
                    let mut args = Vec::new();
                    self.ws();
                    if self.peek() == Some(b')') {
                        self.pos += 1;
                    } else {
                        loop {
                            self.ws();
                            args.push(self.value()?);
                            self.ws();
                            match self.peek() {
                                Some(b',') => self.pos += 1,
                                Some(b')') => {
                                    self.pos += 1;
                                    break;
                                }
                                _ => return Err(self.err_here("expected ',' or ')'")),
                            }
                        }
                    }
                    Value::Call(name, args)
                } else {
                    self.pos = save;
                    match name.as_str() {
                        "true" => Value::Bool(true),
                        "false" => Value::Bool(false),
                        "auto" => Value::Auto,
                        _ => Value::Ident(name),
                    }
                }
            }
            _ => return Err(self.err_here("expected a value")),
        };
        self.depth -= 1;
        Ok(v)
    }

    fn string(&mut self) -> Result<Value, ExprError> {
        let start = self.pos;
        self.pos += 1;
        let mut out = String::new();
        loop {
            let Some(c) = self.src[self.pos..].chars().next() else {
                return Err(ExprError::new(
                    "unterminated string",
                    Span {
                        start,
                        end: self.src.len(),
                    },
                ));
            };
            self.pos += c.len_utf8();
            match c {
                '"' => return Ok(Value::Str(out)),
                '\\' => {
                    let Some(e) = self.src[self.pos..].chars().next() else {
                        return Err(ExprError::new(
                            "unterminated string",
                            Span {
                                start,
                                end: self.src.len(),
                            },
                        ));
                    };
                    self.pos += e.len_utf8();
                    out.push(match e {
                        '"' => '"',
                        '\\' => '\\',
                        'n' => '\n',
                        't' => '\t',
                        'r' => '\r',
                        _ => {
                            return Err(ExprError::new(
                                "unknown escape in string",
                                Span {
                                    start: self.pos - 1 - e.len_utf8(),
                                    end: self.pos,
                                },
                            ));
                        }
                    });
                }
                c => out.push(c),
            }
        }
    }

    fn number(&mut self) -> Result<Value, ExprError> {
        let start = self.pos;
        if self.peek() == Some(b'-') {
            self.pos += 1;
        }
        // `[0-9]+` with single underscores between digits (TOML's `1_000`).
        let digits = |p: &mut Self| {
            let s = p.pos;
            loop {
                while p.peek().is_some_and(|c| c.is_ascii_digit()) {
                    p.pos += 1;
                }
                let more = p.peek() == Some(b'_')
                    && p.pos > s
                    && p.bytes().get(p.pos + 1).is_some_and(u8::is_ascii_digit);
                if !more {
                    break;
                }
                p.pos += 1;
            }
            p.pos > s
        };
        if !digits(self) {
            return Err(self.err_here("expected a digit"));
        }
        let mut float = false;
        if self.peek() == Some(b'.') {
            self.pos += 1;
            if !digits(self) {
                return Err(self.err_here("expected a digit after '.'"));
            }
            float = true;
        }
        if matches!(self.peek(), Some(b'e' | b'E')) {
            let save = self.pos;
            self.pos += 1;
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.pos += 1;
            }
            if digits(self) {
                float = true;
            } else {
                self.pos = save;
            }
        }
        if self.peek().is_some_and(is_ident_cont) {
            return Err(self.err_here("malformed number"));
        }
        let span = Span {
            start,
            end: self.pos,
        };
        let text = self.src[start..self.pos].replace('_', "");
        let text = text.as_str();
        if float {
            match text.parse::<f64>() {
                Ok(x) if x.is_finite() => Ok(Value::Float(x)),
                _ => Err(ExprError::new("float out of range", span)),
            }
        } else {
            text.parse::<i64>()
                .map(Value::Int)
                .map_err(|_| ExprError::new("integer out of range", span))
        }
    }
}

// ---------------------------------------------------------------------------
// Policy values (D66)
// ---------------------------------------------------------------------------

/// How rho is chosen (`rho=` of `anylane`). The zoo maps it to the core policy.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum RhoPolicy {
    /// `explicit(rho)`.
    Explicit(u32),
    /// `fit_square(fill)`.
    FitSquare {
        /// Target fill of the square matrix, in (0, 1].
        fill: f64,
    },
    /// `target_load(load, step, max_retries)`.
    TargetLoadNoBump {
        /// Target load, in (0, 1].
        load: f64,
        /// Growth step per retry, positive.
        step: f64,
        /// Maximum number of retries.
        max_retries: u32,
    },
}

/// How the SCF segment count is sized (`sizing=` of `scf`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SegmentRule {
    /// `pow2_load(load)`: a power of two with load at most `load`.
    Pow2AtMostLoad {
        /// The largest allowed load, in (0, 1].
        load: f64,
    },
    /// `from_num_items`: `RisePIR`'s default sizing (e = 2.10).
    FromNumItems,
}

impl From<RhoPolicy> for keyword_pir_core::lane::RhoPolicy {
    /// The core policy of an expression-level one: the one place that maps the grammar's `rho=` onto the plugin
    /// type (the typed zoo and the erased catalogue both use it).
    fn from(p: RhoPolicy) -> Self {
        match p {
            RhoPolicy::Explicit(r) => Self::Explicit(r),
            RhoPolicy::FitSquare { fill } => Self::FitSquare { fill },
            RhoPolicy::TargetLoadNoBump {
                load,
                step,
                max_retries,
            } => Self::TargetLoadNoBump {
                load,
                step,
                max_retries,
            },
        }
    }
}

/// The row policy of the hash-lane, first-fit (capped) and single-lane arms, which carry no `rho` parameter: the fit
/// starts at 95 percent load and grows by half a percent, up to 16 times, until no key is left unplaced (D98). The
/// typed zoo and the erased catalogue both take it from here.
pub const FIXED_LANE_RHO: keyword_pir_core::lane::RhoPolicy =
    keyword_pir_core::lane::RhoPolicy::TargetLoadNoBump {
        load: 0.95,
        step: 0.005,
        max_retries: 16,
    };

fn unit_interval(v: &Value, what: &'static str) -> Result<f64, ValueError> {
    match v.as_f64() {
        Some(x) if x > 0.0 && x <= 1.0 => Ok(x),
        _ => Err(ValueError::NotUnitInterval { what }),
    }
}

fn small_uint(v: &Value, what: &'static str) -> Result<u32, ValueError> {
    v.as_int()
        .and_then(|i| u32::try_from(i).ok())
        .ok_or(ValueError::NotSmallUint { what })
}

impl RhoPolicy {
    /// Read a `rho=` value (`fit_square(..)`, `target_load(..)`, `explicit(..)`).
    ///
    /// # Errors
    /// A [`ValueError`] when the value is not one of the three calls with valid arguments.
    pub fn from_value(v: &Value) -> Result<Self, ValueError> {
        match v {
            Value::Call(name, args) => match (name.as_str(), args.as_slice()) {
                ("fit_square", [fill]) => Ok(RhoPolicy::FitSquare {
                    fill: unit_interval(fill, "fit_square fill")?,
                }),
                ("target_load", [load, step, retries]) => {
                    let step = step
                        .as_f64()
                        .filter(|s| *s > 0.0 && s.is_finite())
                        .ok_or(ValueError::StepNotPositive)?;
                    Ok(RhoPolicy::TargetLoadNoBump {
                        load: unit_interval(load, "target_load load")?,
                        step,
                        max_retries: small_uint(retries, "target_load max_retries")?,
                    })
                }
                ("explicit", [rho]) => {
                    let r = small_uint(rho, "explicit rho")?;
                    if r == 0 {
                        return Err(ValueError::ExplicitZero);
                    }
                    Ok(RhoPolicy::Explicit(r))
                }
                ("fit_square" | "target_load" | "explicit", _) => {
                    Err(ValueError::Arity { name: name.clone() })
                }
                _ => Err(ValueError::UnknownRhoPolicy { name: name.clone() }),
            },
            _ => Err(ValueError::RhoForm),
        }
    }
}

impl SegmentRule {
    /// Read a `sizing=` value (`pow2_load(..)` or `from_num_items`).
    ///
    /// # Errors
    /// A [`ValueError`] when the value is not one of the two forms.
    pub fn from_value(v: &Value) -> Result<Self, ValueError> {
        match v {
            Value::Call(name, args) if name == "pow2_load" => match args.as_slice() {
                [load] => Ok(SegmentRule::Pow2AtMostLoad {
                    load: unit_interval(load, "pow2_load load")?,
                }),
                _ => Err(ValueError::Pow2LoadArity),
            },
            Value::Ident(s) if s == "from_num_items" => Ok(SegmentRule::FromNumItems),
            _ => Err(ValueError::SizingForm),
        }
    }
}

// ---------------------------------------------------------------------------
// The static table of known ids
// ---------------------------------------------------------------------------

/// Whether an id is a leaf adapter or a compiler.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IdKind {
    /// Takes structure parameters, no inner expression.
    LeafAdapter,
    /// Takes policy parameters and exactly one inner expression.
    Compiler,
}

/// The type a parameter must have.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ParamTy {
    /// An integer in `lo..=hi`.
    Int(i64, i64),
    /// An integer from a fixed set (sorted), such as the Ribbon band widths the build supports.
    OneOf(&'static [i64]),
    /// A positive int or float.
    Number,
    /// One of the listed identifiers (empty list: any identifier).
    Ident(&'static [&'static str]),
    /// A rho policy call.
    Rho,
    /// A segment-sizing value.
    Sizing,
    /// `true` or `false`.
    Bool,
}

/// What happens when a parameter is not written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ParamDefault {
    /// An error.
    Required,
    /// The parameter stays absent.
    Optional,
    /// An integer default.
    Int(i64),
    /// An identifier default.
    Ident(&'static str),
    /// `auto`: resolved per PIR flavor ([`Flavor`]); `auto` may also be written.
    Auto,
    /// `wholerows`: 1 for `shape=kpir`, 0 for `shape=tight` (D46). Writing `-1` (the registry's
    /// sentinel for this) means the same and resolves to that value.
    SlackFromShape,
    /// The parameter stays absent; writing the given integer (the registry's "off" value) is the
    /// same as omitting it, so `resolve` drops it (`firstfit{cap=0}` is `firstfit`).
    OptionalOff(i64),
}

impl ParamTy {
    /// The smallest and largest integer this type accepts; `None` for a non-integer type.
    #[must_use]
    pub fn int_range(&self) -> Option<(i64, i64)> {
        match *self {
            ParamTy::Int(lo, hi) => Some((lo, hi)),
            ParamTy::OneOf(set) => Some((*set.first()?, *set.last()?)),
            _ => None,
        }
    }
}

/// One parameter of a known id.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ParamDef {
    /// Name.
    pub name: &'static str,
    /// Type.
    pub ty: ParamTy,
    /// Default.
    pub default: ParamDefault,
}

/// A known id with its parameter set.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IdDef {
    /// Catalogue id.
    pub id: &'static str,
    /// Leaf or compiler.
    pub kind: IdKind,
    /// Parameters in canonical order.
    pub params: &'static [ParamDef],
}

const fn p(name: &'static str, ty: ParamTy, default: ParamDefault) -> ParamDef {
    ParamDef { name, ty, default }
}

const F: ParamDef = p("f", ParamTy::Int(1, 64), ParamDefault::Int(64));

/// The Ribbon band widths the build supports (`ribbon_build`). The toy lane structure ignores `beta` and keeps
/// the wide range.
const BETAS: &[i64] = &[32, 64, 128, 256];

static IDS: &[IdDef] = &[
    IdDef {
        id: "bff",
        kind: IdKind::LeafAdapter,
        params: &[p("arity", ParamTy::Int(3, 4), ParamDefault::Int(3)), F],
    },
    IdDef {
        id: "ribbon",
        kind: IdKind::LeafAdapter,
        params: &[p("beta", ParamTy::OneOf(BETAS), ParamDefault::Int(128)), F],
    },
    IdDef {
        id: "scf",
        kind: IdKind::LeafAdapter,
        params: &[
            p("arity", ParamTy::Int(2, 8), ParamDefault::Int(4)),
            p("bucket", ParamTy::Int(1, 4), ParamDefault::Int(1)),
            p("sizing", ParamTy::Sizing, ParamDefault::Required),
            F,
            // opt-in `grow_on_fail`: absent means off, and `grow=false` is dropped by `resolve`,
            // so the canonical form (and hash) of every recipe without growth is unchanged
            p("grow", ParamTy::Bool, ParamDefault::Optional),
        ],
    },
    IdDef {
        id: "pla",
        kind: IdKind::LeafAdapter,
        params: &[p("eps", ParamTy::Int(0, 4096), ParamDefault::Int(4)), F],
    },
    IdDef {
        id: "hashbins",
        kind: IdKind::LeafAdapter,
        params: &[p("mean_load", ParamTy::Number, ParamDefault::Required), F],
    },
    IdDef {
        id: "mphf",
        kind: IdKind::LeafAdapter,
        params: &[
            p(
                "algo",
                ParamTy::Ident(&["phast", "fmph"]),
                ParamDefault::Ident("phast"),
            ),
            F,
        ],
    },
    IdDef {
        id: "toy-bff",
        kind: IdKind::LeafAdapter,
        params: &[p("arity", ParamTy::Int(3, 4), ParamDefault::Int(3)), F],
    },
    IdDef {
        id: "toy-ribbon-lane",
        kind: IdKind::LeafAdapter,
        params: &[p("beta", ParamTy::Int(1, 4096), ParamDefault::Int(128)), F],
    },
    IdDef {
        id: "interleave",
        kind: IdKind::Compiler,
        params: &[],
    },
    IdDef {
        id: "stack",
        kind: IdKind::Compiler,
        params: &[],
    },
    IdDef {
        id: "onelane",
        kind: IdKind::Compiler,
        params: &[],
    },
    IdDef {
        id: "wholerows",
        kind: IdKind::Compiler,
        params: &[
            p(
                "shape",
                ParamTy::Ident(&["kpir", "tight"]),
                ParamDefault::Required,
            ),
            p("slack", ParamTy::Int(-1, 64), ParamDefault::SlackFromShape),
        ],
    },
    IdDef {
        id: "anylane",
        kind: IdKind::Compiler,
        params: &[
            p("eta", ParamTy::Int(1, 4096), ParamDefault::Int(4)),
            p("l0", ParamTy::Int(0, 4096), ParamDefault::Auto),
            p("rho", ParamTy::Rho, ParamDefault::Auto),
        ],
    },
    IdDef {
        id: "hashlane",
        kind: IdKind::Compiler,
        params: &[p("lanes", ParamTy::Int(1, 1 << 20), ParamDefault::Required)],
    },
    IdDef {
        id: "firstfit",
        kind: IdKind::Compiler,
        params: &[p(
            "cap",
            ParamTy::Int(0, 1 << 20),
            ParamDefault::OptionalOff(0),
        )],
    },
    IdDef {
        id: "single",
        kind: IdKind::Compiler,
        params: &[],
    },
];

/// Every known id and its parameter set (leaves first, then compilers).
#[must_use]
pub fn known_ids() -> &'static [IdDef] {
    IDS
}

/// Look an id up in the static table.
#[must_use]
pub fn lookup(id: &str) -> Option<&'static IdDef> {
    IDS.iter().find(|d| d.id == id)
}

/// The PIR flavor that decides what `auto` means (D24).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Flavor {
    /// `SimplePIR` (square matrix): `rho=fit_square(0.99), l0=0`. Also used for `mock`.
    Simple,
    /// `FrodoPIR` (tall matrix): `rho=target_load(0.99,0.0025,8), l0=4`.
    Frodo,
}

impl Flavor {
    /// The flavor of a PIR catalogue id (`frodo`, `simple`, `mock`).
    #[must_use]
    pub fn from_pir_id(id: &str) -> Option<Self> {
        match id {
            "frodo" => Some(Flavor::Frodo),
            "simple" | "mock" => Some(Flavor::Simple),
            _ => None,
        }
    }

    fn auto_value(self, param: &str) -> Option<Value> {
        match (self, param) {
            (Flavor::Simple, "l0") => Some(Value::Int(0)),
            (Flavor::Frodo, "l0") => Some(Value::Int(4)),
            (Flavor::Simple, "rho") => {
                Some(Value::Call("fit_square".into(), vec![Value::Float(0.99)]))
            }
            (Flavor::Frodo, "rho") => Some(Value::Call(
                "target_load".into(),
                vec![Value::Float(0.99), Value::Float(0.0025), Value::Int(8)],
            )),
            _ => None,
        }
    }
}

fn owners_of(param: &str) -> Vec<&'static IdDef> {
    IDS.iter()
        .filter(|d| d.params.iter().any(|q| q.name == param))
        .collect()
}

fn misplaced_message(id: &IdDef, param: &str) -> String {
    let owners = owners_of(param);
    if owners.is_empty() {
        let names: Vec<&str> = id.params.iter().map(|q| q.name).collect();
        let takes = if names.is_empty() {
            "takes no parameters".to_string()
        } else {
            format!("takes {}", names.join(", "))
        };
        return format!("`{param}` is not a parameter of `{}` (it {takes})", id.id);
    }
    let list = if owners.iter().all(|o| o.kind == IdKind::LeafAdapter) && owners.len() > 2 {
        "the leaf adapters".to_string()
    } else {
        owners
            .iter()
            .map(|o| format!("`{}`", o.id))
            .collect::<Vec<_>>()
            .join(", ")
    };
    let hint = match owners[0].kind {
        IdKind::Compiler => "put it on the compiler",
        IdKind::LeafAdapter => "put it on the leaf adapter",
    };
    format!(
        "`{param}` belongs to {list}, not to `{}`; {hint} (policy parameters go on the \
         compiler, structure parameters on the leaf)",
        id.id
    )
}

/// The compilers that place lane structures; only under one of them is the id of a leaf read as its lane twin.
const LANE_COMPILERS: &[&str] = &["anylane", "hashlane", "firstfit", "single"];

/// A value that is valid for the leaf only below some compilers. The plain Ribbon has no default load for a band
/// of 32 (D80 (3)); its lane structure has none to choose.
fn check_context(id: &str, parent: Option<&str>, pm: &Param) -> Result<(), ExprError> {
    if id == "ribbon"
        && pm.name == "beta"
        && pm.value.as_int() == Some(32)
        && !parent.is_some_and(|p| LANE_COMPILERS.contains(&p))
    {
        return Err(ExprError::new(
            format!(
                "`beta=32` of `ribbon` needs a lane compiler above it ({}); the plain Ribbon has no \
                 default load for a band of 32, so use 64, 128 or 256",
                LANE_COMPILERS.join(", ")
            ),
            pm.span,
        ));
    }
    Ok(())
}

fn check_param(id: &IdDef, def: &ParamDef, pm: &Param) -> Result<(), ExprError> {
    let err = |m: String| Err(ExprError::new(m, pm.span));
    let name = def.name;
    match &pm.value {
        Value::Hole => return Ok(()),
        Value::Auto => {
            if def.default == ParamDefault::Auto {
                return Ok(());
            }
            return err(format!("`{name}` of `{}` cannot be `auto`", id.id));
        }
        _ => {}
    }
    match def.ty {
        ParamTy::Int(lo, hi) => match pm.value.as_int() {
            Some(i) if (lo..=hi).contains(&i) => Ok(()),
            _ => err(format!(
                "`{name}` of `{}` must be an integer in {lo}..={hi}",
                id.id
            )),
        },
        ParamTy::OneOf(set) => match pm.value.as_int() {
            Some(i) if set.contains(&i) => Ok(()),
            _ => {
                let list: Vec<String> = set.iter().map(i64::to_string).collect();
                err(format!(
                    "`{name}` of `{}` must be one of {}",
                    id.id,
                    list.join(", ")
                ))
            }
        },
        ParamTy::Number => match pm.value.as_f64() {
            Some(x) if x > 0.0 && x.is_finite() => Ok(()),
            _ => err(format!("`{name}` of `{}` must be a positive number", id.id)),
        },
        ParamTy::Ident(allowed) => match pm.value.as_ident() {
            Some(s) if allowed.is_empty() || allowed.contains(&s) => Ok(()),
            _ => err(format!(
                "`{name}` of `{}` must be {}",
                id.id,
                if allowed.is_empty() {
                    "an identifier".to_string()
                } else {
                    format!("one of {}", allowed.join(", "))
                }
            )),
        },
        ParamTy::Rho => RhoPolicy::from_value(&pm.value)
            .map(|_| ())
            .or_else(|e| err(e.to_string())),
        ParamTy::Sizing => SegmentRule::from_value(&pm.value)
            .map(|_| ())
            .or_else(|e| err(e.to_string())),
        ParamTy::Bool => match pm.value {
            Value::Bool(_) => Ok(()),
            _ => err(format!("`{name}` of `{}` must be `true` or `false`", id.id)),
        },
    }
}

/// The one spelling of a number in a canonical expression: a float with no fractional part is written as an
/// integer (`mean_load=65.0` is `mean_load=65`, `pow2_load(1.0)` is `pow2_load(1)`), also inside function values.
/// Whole numbers written as integers by every shipped recipe keep their text, hence their recipe hash.
fn canonical_number(v: Value) -> Value {
    match v {
        // 2^53: every smaller whole float is an exact `i64`.
        #[allow(clippy::cast_possible_truncation)]
        Value::Float(x)
            if x.is_finite() && x.fract() == 0.0 && x.abs() < 9_007_199_254_740_992.0 =>
        {
            Value::Int(x as i64)
        }
        Value::Call(name, args) => {
            Value::Call(name, args.into_iter().map(canonical_number).collect())
        }
        v => v,
    }
}

impl AdapterExpr {
    /// Parse `src` (syntax only); see [`parse`].
    ///
    /// # Errors
    /// An [`ExprError`] with the offending span.
    pub fn parse(src: &str) -> Result<Self, ExprError> {
        parse(src)
    }

    /// The catalogue id of this node.
    #[must_use]
    pub fn id(&self) -> &str {
        match self {
            AdapterExpr::Leaf { id, .. } | AdapterExpr::Apply { id, .. } => id,
        }
    }

    /// The parameters of this node, in source order.
    #[must_use]
    pub fn params(&self) -> &[Param] {
        match self {
            AdapterExpr::Leaf { params, .. } | AdapterExpr::Apply { params, .. } => params,
        }
    }

    /// The value of parameter `name` on this node.
    #[must_use]
    pub fn param(&self, name: &str) -> Option<&Value> {
        self.params()
            .iter()
            .find(|q| q.name == name)
            .map(|q| &q.value)
    }

    /// The span of this node.
    #[must_use]
    pub fn span(&self) -> Span {
        match self {
            AdapterExpr::Leaf { span, .. } | AdapterExpr::Apply { span, .. } => *span,
        }
    }

    /// The wrapped expression of a compiler node.
    #[must_use]
    pub fn inner(&self) -> Option<&AdapterExpr> {
        match self {
            AdapterExpr::Apply { inner, .. } => Some(inner),
            AdapterExpr::Leaf { .. } => None,
        }
    }

    /// The nodes from the outermost compiler to the leaf.
    #[must_use]
    pub fn nodes(&self) -> Vec<&AdapterExpr> {
        let mut out = vec![self];
        let mut cur = self;
        while let Some(i) = cur.inner() {
            out.push(i);
            cur = i;
        }
        out
    }

    /// The ids from the outermost compiler to the leaf: the chain of a zoo arm key (D65).
    pub fn chain_ids(&self) -> Vec<&str> {
        self.nodes().into_iter().map(AdapterExpr::id).collect()
    }

    /// The `(id, parameter)` pairs written as `?`.
    #[must_use]
    pub fn holes(&self) -> Vec<(String, String)> {
        let mut out = Vec::new();
        for n in self.nodes() {
            for q in n.params() {
                if q.value == Value::Hole {
                    out.push((n.id().to_string(), q.name.clone()));
                }
            }
        }
        out
    }

    /// Check every node against the table of known ids.
    ///
    /// Unknown ids, a leaf with an inner expression, a compiler without one,
    /// unknown or misplaced parameters (message: "`eta` belongs to `anylane`"),
    /// wrong types and ranges, and missing required parameters (`scf` needs
    /// `sizing`, D45) are errors carrying a span.
    ///
    /// # Errors
    /// The first [`ExprError`] found, outermost node first.
    pub fn validate(&self) -> Result<(), ExprError> {
        let mut above: Option<&str> = None;
        for n in self.nodes() {
            let id = n.id();
            let parent = above.replace(id);
            let Some(def) = lookup(id) else {
                return Err(ExprError::new(
                    format!("unknown adapter or compiler id `{id}`"),
                    n.span(),
                ));
            };
            match (def.kind, n.inner().is_some()) {
                (IdKind::LeafAdapter, true) => {
                    return Err(ExprError::new(
                        format!("`{id}` is a leaf adapter and takes no inner expression"),
                        n.span(),
                    ));
                }
                (IdKind::Compiler, false) => {
                    return Err(ExprError::new(
                        format!("`{id}` is a compiler and needs an inner expression: `{id}(..)`"),
                        n.span(),
                    ));
                }
                _ => {}
            }
            for pm in n.params() {
                match def.params.iter().find(|q| q.name == pm.name) {
                    Some(pd) => {
                        check_param(def, pd, pm)?;
                        check_context(id, parent, pm)?;
                    }
                    None => return Err(ExprError::new(misplaced_message(def, &pm.name), pm.span)),
                }
            }
            for pd in def.params {
                if pd.default == ParamDefault::Required && n.param(pd.name).is_none() {
                    let why = if id == "scf" {
                        " (no default, so e = 2.10 can never appear silently)"
                    } else {
                        ""
                    };
                    return Err(ExprError::new(
                        format!("`{id}` requires the parameter `{}`{why}", pd.name),
                        n.span(),
                    ));
                }
            }
        }
        Ok(())
    }

    /// Validate, then return the canonical form for a PIR flavor: parameters in
    /// table order, defaults filled, `auto` replaced by the flavor's value.
    /// Holes (`?`) stay. Equal resolved expressions print equal text.
    ///
    /// # Errors
    /// Whatever [`validate`](Self::validate) reports.
    pub fn resolve(&self, flavor: Flavor) -> Result<AdapterExpr, ExprError> {
        self.validate()?;
        Ok(self.resolve_node(flavor))
    }

    fn resolve_node(&self, flavor: Flavor) -> AdapterExpr {
        let def = lookup(self.id()).expect("validated");
        let mut params = Vec::new();
        for pd in def.params {
            let given = self.params().iter().find(|q| q.name == pd.name);
            // a sentinel that means "as if omitted" (the registry's spelling of the default)
            let given = given.filter(|q| match (pd.default, &q.value) {
                (ParamDefault::SlackFromShape, Value::Int(-1)) => false,
                (ParamDefault::OptionalOff(off), Value::Int(i)) => *i != off,
                _ => true,
            });
            let (value, span) = match given {
                Some(q) => (Some(q.value.clone()), q.span),
                None => (None, self.span()),
            };
            let value = match (value, pd.default) {
                (Some(Value::Auto), _) | (None, ParamDefault::Auto) => flavor.auto_value(pd.name),
                (Some(v), _) => Some(v),
                (None, ParamDefault::Int(i)) => Some(Value::Int(i)),
                (None, ParamDefault::Ident(s)) => Some(Value::Ident(s.to_string())),
                (None, ParamDefault::SlackFromShape) => {
                    match self.param("shape").and_then(Value::as_ident) {
                        Some("kpir") => Some(Value::Int(1)),
                        Some("tight") => Some(Value::Int(0)),
                        _ => None,
                    }
                }
                (None, _) => None,
            };
            // an optional flag at its default is not part of the canonical form
            let value = match (pd.ty, pd.default, value) {
                (ParamTy::Bool, ParamDefault::Optional, Some(Value::Bool(false))) => None,
                (_, _, v) => v,
            };
            let value = match pd.ty {
                ParamTy::Number | ParamTy::Rho | ParamTy::Sizing => value.map(canonical_number),
                _ => value,
            };
            if let Some(value) = value {
                params.push(Param {
                    name: pd.name.to_string(),
                    value,
                    span,
                });
            }
        }
        match self {
            AdapterExpr::Leaf { id, span, .. } => AdapterExpr::Leaf {
                id: id.clone(),
                params,
                span: *span,
            },
            AdapterExpr::Apply {
                id, inner, span, ..
            } => AdapterExpr::Apply {
                id: id.clone(),
                params,
                inner: Box::new(inner.resolve_node(flavor)),
                span: *span,
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ok(s: &str) -> AdapterExpr {
        parse(s).unwrap_or_else(|e| panic!("{s}: {e}"))
    }

    #[test]
    fn grammar_examples_round_trip() {
        for s in [
            "interleave(bff{arity=3,f=64})",
            "anylane{eta=4,l0=0,rho=fit_square(0.99)}(ribbon{beta=128,f=64})",
            "wholerows{shape=kpir}(pla{eps=?,f=64})",
            "onelane(bff{arity=3,f=32})",
            "hashlane{lanes=66}(ribbon{beta=128,f=64})",
            "scf{arity=4,bucket=1,sizing=pow2_load(0.96),f=64}",
            "scf{sizing=from_num_items}",
            "anylane{eta=4,l0=auto,rho=explicit(15282)}(ribbon)",
            "hashbins{mean_load=256,f=64}",
            "mphf{algo=phast,f=64}",
        ] {
            let e = ok(s);
            assert_eq!(e.to_string(), s, "canonical print of {s}");
            assert_eq!(ok(&e.to_string()), e);
        }
    }

    #[test]
    fn an_empty_parameter_list_is_the_bare_id() {
        let e = ok("bff{}");
        assert_eq!(e, ok("bff"));
        assert_eq!(e.to_string(), "bff");
        assert_eq!(ok("interleave{}(bff{})").to_string(), "interleave(bff)");
    }

    #[test]
    fn digits_may_be_separated_by_single_underscores() {
        assert_eq!(
            ok("hashbins{mean_load=1_000}"),
            ok("hashbins{mean_load=1000}")
        );
        assert_eq!(
            ok("anylane{rho=explicit(15_282)}").to_string(),
            "anylane{rho=explicit(15282)}"
        );
        assert_eq!(ok("x{a=1_0.2_5}").to_string(), "x{a=10.25}");
        for bad in ["x{a=1__0}", "x{a=1_}", "x{a=-_1}", "x{a=1._5}", "x{a=1_.5}"] {
            assert!(parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn the_caret_sits_on_the_line_of_the_span() {
        let src = "interleave(\n  bff{arity=3,arity=4}\n)";
        let e = parse(src).unwrap_err();
        let text = e.render(src);
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines[1], "    bff{arity=3,arity=4}");
        let caret = lines[2].find('^').unwrap();
        assert_eq!(&lines[1][caret..caret + 5], "arity");
        assert!(lines.len() == 3, "{text}");
        // one line: unchanged
        let one = "bff{arity=3,arity=4}";
        let text = parse(one).unwrap_err().render(one);
        assert!(
            text.ends_with("  bff{arity=3,arity=4}\n              ^^^^^"),
            "{text}"
        );
    }

    #[test]
    fn many_distinct_parameters_still_parse_and_a_repeat_is_found() {
        let many = (0..500)
            .map(|i| format!("p{i}=1"))
            .collect::<Vec<_>>()
            .join(",")
            + ",";
        let src = format!("bff{{{many}p0=2}}");
        let e = parse(&src).unwrap_err();
        assert!(e.message.contains("`p0` given twice"), "{e}");
        assert!(parse(&format!("bff{{{}}}", many.trim_end_matches(','))).is_ok());
    }

    #[test]
    fn the_off_value_is_the_declared_one() {
        // `cap = 0` is the declared off value of `firstfit`, any other value stays.
        let off = ok("firstfit{cap=0}(ribbon)")
            .resolve(Flavor::Simple)
            .unwrap();
        assert_eq!(off.to_string(), "firstfit(ribbon{beta=128,f=64})");
        let on = ok("firstfit{cap=3}(ribbon)")
            .resolve(Flavor::Simple)
            .unwrap();
        assert!(on.to_string().starts_with("firstfit{cap=3}"), "{on}");
    }

    #[test]
    fn as_f64_reads_ints_and_floats() {
        assert_eq!(Value::Int(-3).as_f64(), Some(-3.0));
        assert_eq!(Value::Int(1 << 40).as_f64(), Some(1_099_511_627_776.0));
        assert_eq!(Value::Float(0.5).as_f64(), Some(0.5));
        assert_eq!(Value::Hole.as_f64(), None);
    }

    #[test]
    fn scf_grow_is_opt_in_and_off_is_canonical_absence() {
        let on = ok("scf{sizing=from_num_items,grow=true}");
        assert_eq!(
            on.resolve(Flavor::Simple).unwrap().to_string(),
            "scf{arity=4,bucket=1,sizing=from_num_items,f=64,grow=true}"
        );
        let plain = "scf{arity=4,bucket=1,sizing=from_num_items,f=64}";
        for src in [
            "scf{sizing=from_num_items}",
            "scf{sizing=from_num_items,grow=false}",
        ] {
            assert_eq!(ok(src).resolve(Flavor::Simple).unwrap().to_string(), plain);
        }
        assert!(ok("scf{sizing=from_num_items,grow=1}").validate().is_err());
    }

    #[test]
    fn ranges_follow_what_the_build_accepts() {
        let err = |src: &str| ok(src).validate().unwrap_err().message;
        let m = err("ribbon{beta=100}");
        assert!(m.contains("one of 32, 64, 128, 256"), "{m}");
        assert!(ok("ribbon{beta=256}").validate().is_ok());
        assert!(ok("anylane(ribbon{beta=32})").validate().is_ok());
        assert!(ok("hashlane{lanes=4}(ribbon{beta=32})").validate().is_ok());
        assert!(err("ribbon{beta=32}").contains("lane compiler"));
        assert!(err("interleave(ribbon{beta=32})").contains("lane compiler"));
        assert!(err("scf{sizing=from_num_items,bucket=5}").contains("1..=4"));
        assert!(ok("pla{eps=0}").validate().is_ok());
        assert!(ok("pla{eps=4096}").validate().is_ok());
        assert!(ok("pla{eps=4097}").validate().is_err());
        assert!(err("mphf{algo=chd}").contains("phast, fmph"));
    }

    #[test]
    fn registry_sentinels_resolve_to_the_omitted_form() {
        let r = |src: &str| ok(src).resolve(Flavor::Simple).unwrap().to_string();
        assert_eq!(
            r("wholerows{shape=kpir,slack=-1}(pla)"),
            r("wholerows{shape=kpir}(pla)")
        );
        assert_eq!(
            r("wholerows{shape=tight,slack=-1}(pla)"),
            r("wholerows{shape=tight}(pla)")
        );
        assert_eq!(r("firstfit{cap=0}(ribbon)"), r("firstfit(ribbon)"));
        assert_eq!(
            r("firstfit{cap=8}(ribbon)"),
            "firstfit{cap=8}(ribbon{beta=128,f=64})"
        );
    }

    #[test]
    fn whitespace_is_free_and_printing_is_canonical() {
        let a = ok(
            " anylane { eta = 4 , l0 = 0 ,\n rho = fit_square( 0.99 ) } ( ribbon { beta = 128 } ) ",
        );
        assert_eq!(
            a.to_string(),
            "anylane{eta=4,l0=0,rho=fit_square(0.99)}(ribbon{beta=128})"
        );
    }

    #[test]
    fn value_forms() {
        let e = ok(
            r#"x{a=1,b=-2,c=1.5,d=-0.25e2,e=true,f="q\"\\",g=id,h=?,i=auto,j=f(),k=g(h(1),2.0)}"#,
        );
        let v = |n: &str| e.param(n).cloned().expect(n);
        assert_eq!(v("a"), Value::Int(1));
        assert_eq!(v("b"), Value::Int(-2));
        assert_eq!(v("c"), Value::Float(1.5));
        assert_eq!(v("d"), Value::Float(-25.0));
        assert_eq!(v("e"), Value::Bool(true));
        assert_eq!(v("f"), Value::Str("q\"\\".into()));
        assert_eq!(v("g"), Value::Ident("id".into()));
        assert_eq!(v("h"), Value::Hole);
        assert_eq!(v("i"), Value::Auto);
        assert_eq!(v("j"), Value::Call("f".into(), vec![]));
        assert_eq!(e.holes(), vec![("x".to_string(), "h".to_string())]);
        // Floats keep a '.' so they never read back as ints.
        assert_eq!(Value::Float(8.0).to_string(), "8.0");
        assert_eq!(ok(&e.to_string()), e);
    }

    #[test]
    fn syntax_errors_carry_spans() {
        for bad in [
            "",
            "bff{",
            "bff{arity}",
            "bff{arity=}",
            "bff{a=1,}",
            "bff{a=1 b=2}",
            "bff(",
            "bff()",
            "bff{a=1,a=2}",
            "bff{a=1x}",
            "bff{a=\"x}",
            "bff{a=99999999999999999999}",
            "bff bff",
            "bff{a=1.}",
            "bff{a=-}",
            "1bff",
            "bff{a=f(1,}",
        ] {
            let err = parse(bad).expect_err(bad);
            assert!(err.span.start <= bad.len(), "{bad}: {err}");
            assert!(!err.render(bad).is_empty());
        }
        let deep = format!("{}x{}", "a(".repeat(100), ")".repeat(100));
        assert!(parse(&deep).is_err());
    }

    #[test]
    fn scf_requires_sizing() {
        let e = ok("scf{arity=4,bucket=1}");
        let err = e.validate().expect_err("sizing is required");
        assert!(err.message.contains("sizing"), "{err}");
        assert!(
            ok("scf{arity=4,bucket=1,sizing=pow2_load(0.96)}")
                .validate()
                .is_ok()
        );
    }

    #[test]
    fn misplaced_parameters_are_named() {
        let err = ok("ribbon{beta=128,eta=4}").validate().expect_err("eta");
        assert!(err.message.contains("`eta` belongs to `anylane`"), "{err}");
        let err = ok("anylane{eta=4}(ribbon{beta=128})").validate();
        assert!(err.is_ok());
        let err = ok("anylane{f=64}(ribbon)").validate().expect_err("f");
        assert!(err.message.contains("`f` belongs to"), "{err}");
        let err = ok("interleave{f=64}(bff)")
            .validate()
            .expect_err("f on compiler");
        assert!(err.message.contains("belongs to"), "{err}");
        let err = ok("bff{arity=3,zzz=1}").validate().expect_err("zzz");
        assert!(err.message.contains("not a parameter"), "{err}");
    }

    #[test]
    fn shape_rules() {
        assert!(ok("bff(bff)").validate().is_err());
        assert!(ok("interleave").validate().is_err());
        assert!(ok("nosuch{a=1}").validate().is_err());
        assert!(ok("bff{arity=5}").validate().is_err());
        assert!(
            ok("anylane{rho=fit_square(1.5)}(ribbon)")
                .validate()
                .is_err()
        );
        assert!(ok("pla{eps=auto}").validate().is_err());
        assert!(ok("wholerows(pla)").validate().is_err());
    }

    #[test]
    fn wholerows_slack_defaults() {
        let kpir = ok("wholerows{shape=kpir}(pla{eps=4,f=64})")
            .resolve(Flavor::Simple)
            .unwrap();
        assert_eq!(kpir.param("slack"), Some(&Value::Int(1)));
        let tight = ok("wholerows{shape=tight}(pla)")
            .resolve(Flavor::Simple)
            .unwrap();
        assert_eq!(tight.param("slack"), Some(&Value::Int(0)));
        let explicit = ok("wholerows{shape=kpir,slack=2}(pla)")
            .resolve(Flavor::Simple)
            .unwrap();
        assert_eq!(explicit.param("slack"), Some(&Value::Int(2)));
        assert_eq!(
            kpir.to_string(),
            "wholerows{shape=kpir,slack=1}(pla{eps=4,f=64})"
        );
    }

    #[test]
    fn auto_resolves_per_flavor() {
        let src = "anylane{eta=4,l0=auto,rho=auto}(ribbon{beta=128,f=64})";
        let s = ok(src).resolve(Flavor::Simple).unwrap();
        assert_eq!(
            s.to_string(),
            "anylane{eta=4,l0=0,rho=fit_square(0.99)}(ribbon{beta=128,f=64})"
        );
        let f = ok(src).resolve(Flavor::Frodo).unwrap();
        assert_eq!(
            f.to_string(),
            "anylane{eta=4,l0=4,rho=target_load(0.99,0.0025,8)}(ribbon{beta=128,f=64})"
        );
        // Omitting the parameters is the same as writing auto.
        assert_eq!(ok("anylane(ribbon)").resolve(Flavor::Frodo).unwrap(), f);
        // f sits on the leaf and defaults to 64.
        assert_eq!(
            ok("onelane(bff{arity=3})")
                .resolve(Flavor::Frodo)
                .unwrap()
                .to_string(),
            "onelane(bff{arity=3,f=64})"
        );
    }

    #[test]
    fn policy_values() {
        let r = |s: &str| RhoPolicy::from_value(ok(&format!("x{{a={s}}}")).param("a").unwrap());
        assert_eq!(
            r("fit_square(0.99)"),
            Ok(RhoPolicy::FitSquare { fill: 0.99 })
        );
        assert_eq!(
            r("target_load(0.99,0.0025,8)"),
            Ok(RhoPolicy::TargetLoadNoBump {
                load: 0.99,
                step: 0.0025,
                max_retries: 8
            })
        );
        assert_eq!(r("explicit(15282)"), Ok(RhoPolicy::Explicit(15282)));
        assert!(r("explicit(0)").is_err());
        assert!(r("fit_square()").is_err());
        assert!(r("bogus(1)").is_err());
        let s = |t: &str| SegmentRule::from_value(ok(&format!("x{{a={t}}}")).param("a").unwrap());
        assert_eq!(
            s("pow2_load(0.96)"),
            Ok(SegmentRule::Pow2AtMostLoad { load: 0.96 })
        );
        assert_eq!(s("from_num_items"), Ok(SegmentRule::FromNumItems));
        assert!(s("pow2_load(2)").is_err());
        assert!(s("x").is_err());
    }

    #[test]
    fn chain_and_flavor() {
        let e = ok("anylane(ribbon)");
        assert_eq!(e.chain_ids(), vec!["anylane", "ribbon"]);
        assert_eq!(Flavor::from_pir_id("frodo"), Some(Flavor::Frodo));
        assert_eq!(Flavor::from_pir_id("mock"), Some(Flavor::Simple));
        assert_eq!(Flavor::from_pir_id("x"), None);
        assert!(lookup("hashlane").is_some() && known_ids().len() >= 16);
    }
}

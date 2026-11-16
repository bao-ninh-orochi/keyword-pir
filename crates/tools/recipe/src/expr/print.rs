//! The canonical printer: `Display` for values and expressions.

use super::tree::{AdapterExpr, Param, Value};
use std::fmt;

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

//! The parser: text to [`AdapterExpr`].

use super::tree::*;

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

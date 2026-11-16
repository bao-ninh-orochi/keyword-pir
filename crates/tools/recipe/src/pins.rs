//! Regression pins: the `[expect."<variant>"]` tables of a recipe (D74, D81 (4)).
//!
//! Pins live only in the recipe file. [`read_pins`] parses them; [`write_pins`]
//! edits the *text* of exactly one block (or appends it), so comments and layout
//! elsewhere in the file survive, and no `toml_edit` is needed.
//!
//! Keys are `<value_bytes>[,d<arity>]`, the variant id without its base (for
//! example `256`, `1024,d4`).

use crate::error::{RecipeError, Result};
use std::collections::BTreeMap;
use std::fmt;

/// The pin keys that can be computed and written, in the order they are written: the one list (the zoo compares
/// exactly these, the bench writes them, and a recipe's `[expect]` table may hold no other).
pub const PIN_KEYS: [&str; 5] = ["n_cells", "rho", "lanes", "map_bytes", "expansion"];

/// A pinned value (scalars only).
#[derive(Clone, Debug, PartialEq)]
pub enum PinValue {
    /// An integer (`rho = 15282`).
    Int(i64),
    /// A float (`expansion = 1.009`).
    Float(f64),
    /// A string.
    Str(String),
    /// A boolean.
    Bool(bool),
}

impl fmt::Display for PinValue {
    /// The TOML literal.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PinValue::Int(i) => write!(f, "{i}"),
            PinValue::Float(x) => {
                if x.is_nan() {
                    f.write_str("nan")
                } else if x.is_infinite() {
                    f.write_str(if *x > 0.0 { "inf" } else { "-inf" })
                } else {
                    let s = format!("{x}");
                    if s.contains(['.', 'e', 'E']) {
                        f.write_str(&s)
                    } else {
                        write!(f, "{s}.0")
                    }
                }
            }
            PinValue::Str(s) => write!(f, "{}", toml::Value::String(s.clone())),
            PinValue::Bool(b) => write!(f, "{b}"),
        }
    }
}

/// The pins of one variant, by name (sorted, so writes are deterministic).
pub type PinTable = BTreeMap<String, PinValue>;

fn bare_key(k: &str) -> bool {
    !k.is_empty()
        && k.bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-')
}

fn pin_from_toml(key: &str, v: &toml::Value) -> Result<PinValue> {
    match v {
        toml::Value::Integer(i) => Ok(PinValue::Int(*i)),
        toml::Value::Float(x) => Ok(PinValue::Float(*x)),
        toml::Value::String(s) => Ok(PinValue::Str(s.clone())),
        toml::Value::Boolean(b) => Ok(PinValue::Bool(*b)),
        _ => Err(RecipeError::Pins(format!(
            "pin `{key}` must be an integer, float, string or boolean"
        ))),
    }
}

/// Valid pin key: `<value_bytes>` or `<value_bytes>,d<arity>`.
#[must_use]
pub fn valid_pin_key(k: &str) -> bool {
    let (vb, ar) = match k.split_once(',') {
        Some((a, b)) => (a, Some(b)),
        None => (k, None),
    };
    let num = |s: &str| {
        !s.is_empty() && s.bytes().all(|c| c.is_ascii_digit()) && s.parse::<u32>().is_ok()
    };
    num(vb) && ar.is_none_or(|a| a.strip_prefix('d').is_some_and(num))
}

/// Read the `expect` table of an already parsed recipe table.
pub(crate) fn read_expect_table(expect: &toml::Table) -> Result<BTreeMap<String, PinTable>> {
    let mut out = BTreeMap::new();
    for (k, v) in expect {
        if !valid_pin_key(k) {
            return Err(RecipeError::Pins(format!(
                "`[expect.\"{k}\"]`: the key must be <value_bytes> or <value_bytes>,d<arity>"
            )));
        }
        let toml::Value::Table(t) = v else {
            return Err(RecipeError::Pins(format!(
                "`expect.\"{k}\"` must be a table"
            )));
        };
        let mut pins = PinTable::new();
        for (name, val) in t {
            pins.insert(name.clone(), pin_from_toml(name, val)?);
        }
        out.insert(k.clone(), pins);
    }
    Ok(out)
}

/// Read every `[expect."<variant>"]` table of a recipe file.
///
/// # Errors
/// [`RecipeError::Toml`] for invalid TOML, [`RecipeError::Pins`] for a bad key or a non-scalar pin.
pub fn read_pins(recipe_text: &str) -> Result<BTreeMap<String, PinTable>> {
    let t: toml::Table =
        toml::from_str(recipe_text).map_err(|e| RecipeError::Toml(e.to_string()))?;
    match t.get("expect") {
        None => Ok(BTreeMap::new()),
        Some(toml::Value::Table(e)) => read_expect_table(e),
        Some(_) => Err(RecipeError::Pins(
            "`expect` must be a table of tables".into(),
        )),
    }
}

/// The key `K` of a header line `[expect."K"]` (or `[expect.K]`), if the line is one.
fn header_key(line: &str) -> Option<String> {
    let t = line.trim();
    if !t.starts_with('[') || t.starts_with("[[") {
        return None;
    }
    let t = t.split('#').next().unwrap_or(t).trim_end();
    // A header line alone is a valid document: `[expect."256"]`.
    let doc: toml::Table = toml::from_str(t).ok()?;
    let toml::Value::Table(e) = doc.get("expect")? else {
        return None;
    };
    if doc.len() != 1 || e.len() != 1 {
        return None;
    }
    e.keys().next().cloned()
}

fn is_header(line: &str) -> bool {
    line.trim_start().starts_with('[')
}

/// Replace the pins of `key` in the text of a recipe file, or append the block.
///
/// Only the `name = value` lines of the `[expect."<key>"]` block change: they are
/// removed and the new ones (sorted by name) are written right after the header.
/// Comment and blank lines inside the block, and every other line of the file,
/// are kept byte for byte. A missing block is appended at the end of the file.
/// The result is re-parsed: the pins of `key` must equal `pins` and the pins of
/// every other key must be unchanged, or the write is refused.
///
/// # Errors
/// [`RecipeError::Pins`] for a bad key, a NaN pin, a duplicate block or a failed self-check;
/// [`RecipeError::Toml`] when `text` or the result is not valid TOML.
pub fn write_pins(text: &str, key: &str, pins: &PinTable) -> Result<String> {
    if !valid_pin_key(key) {
        return Err(RecipeError::Pins(format!(
            "`{key}` is not a pin key (<value_bytes> or <value_bytes>,d<arity>)"
        )));
    }
    if let Some((name, _)) = pins
        .iter()
        .find(|(_, v)| matches!(v, PinValue::Float(x) if x.is_nan()))
    {
        return Err(RecipeError::Pins(format!(
            "pin `{name}` is NaN: a NaN never equals itself, so it can be neither written nor checked"
        )));
    }
    let before = read_pins(text)?;
    let eol = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let lines: Vec<&str> = text.split_inclusive('\n').collect();
    let mut found = None;
    for (i, l) in lines.iter().enumerate() {
        if header_key(l).as_deref() == Some(key) {
            if found.is_some() {
                return Err(RecipeError::Pins(format!(
                    "duplicate block `[expect.\"{key}\"]`"
                )));
            }
            found = Some(i);
        }
    }
    let new_lines: Vec<String> = pins
        .iter()
        .map(|(k, v)| {
            let name = if bare_key(k) {
                k.clone()
            } else {
                toml::Value::String(k.clone()).to_string()
            };
            format!("{name} = {v}{eol}")
        })
        .collect();
    let mut out = String::with_capacity(text.len() + 64);
    if let Some(h) = found {
        let end = lines
            .iter()
            .enumerate()
            .skip(h + 1)
            .find(|(_, l)| is_header(l))
            .map_or(lines.len(), |(i, _)| i);
        for l in &lines[..=h] {
            out.push_str(l);
        }
        if !lines[h].ends_with('\n') {
            out.push_str(eol);
        }
        for l in &new_lines {
            out.push_str(l);
        }
        for l in &lines[h + 1..end] {
            let t = l.trim();
            if t.is_empty() || t.starts_with('#') {
                out.push_str(l);
            }
        }
        for l in &lines[end..] {
            out.push_str(l);
        }
    } else {
        out.push_str(text);
        if !text.is_empty() && !text.ends_with('\n') {
            out.push_str(eol);
        }
        out.push_str(&format!("[expect.\"{key}\"]{eol}"));
        for l in &new_lines {
            out.push_str(l);
        }
    }
    let after = read_pins(&out)?;
    let mut want = before;
    want.insert(key.to_string(), pins.clone());
    if after != want {
        return Err(RecipeError::Pins(
            "internal check failed: the rewritten file does not carry exactly the requested pins"
                .into(),
        ));
    }
    Ok(out)
}

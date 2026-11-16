//! Parameter specs and values (`ParamSpec`, `ParamMap`): they drive TOML validation, `show` and the `?` holes.
use keyword_pir_core::{Error, Result};
use std::collections::BTreeMap;
use std::fmt;

/// The type of a parameter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ParamTy {
    /// A signed integer.
    Int,
    /// A float.
    Float,
    /// A boolean.
    Bool,
    /// A string (an enum spelling such as `one_per_row`).
    Str,
}

/// The default of a parameter, `const`-constructible so specs can be `&'static`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ParamDefault {
    /// No default: the recipe must give it.
    Required,
    /// Integer default.
    Int(i64),
    /// Float default.
    Float(f64),
    /// Boolean default.
    Bool(bool),
    /// String default.
    Str(&'static str),
}

/// A value worth suggesting for a required parameter: `why-not` tries each when it wraps an expression in a
/// compiler that has no default for that parameter.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ParamChoice {
    /// An integer value.
    Int(i64),
    /// A string value (an enum spelling).
    Str(&'static str),
}

impl From<ParamChoice> for ParamValue {
    fn from(c: ParamChoice) -> Self {
        match c {
            ParamChoice::Int(v) => ParamValue::Int(v),
            ParamChoice::Str(v) => ParamValue::Str(v.to_string()),
        }
    }
}

/// One parameter of an entry.
#[derive(Clone, Copy, Debug)]
pub struct ParamSpec {
    /// Name as spelled in recipes and expressions.
    pub name: &'static str,
    /// Type.
    pub ty: ParamTy,
    /// Default.
    pub default: ParamDefault,
    /// Inclusive range for an `Int`.
    pub range: Option<(i64, i64)>,
    /// One-line documentation.
    pub doc: &'static str,
    /// Values `why-not` may suggest when `default` is [`ParamDefault::Required`] (empty: none, so a compiler with
    /// this required parameter is never suggested). Ignored for a parameter that has a default.
    pub suggest: &'static [ParamChoice],
}

/// A parameter value.
#[derive(Clone, Debug, PartialEq)]
pub enum ParamValue {
    /// Integer.
    Int(i64),
    /// Float.
    Float(f64),
    /// Boolean.
    Bool(bool),
    /// String.
    Str(String),
}

impl ParamValue {
    fn ty(&self) -> ParamTy {
        match self {
            ParamValue::Int(_) => ParamTy::Int,
            ParamValue::Float(_) => ParamTy::Float,
            ParamValue::Bool(_) => ParamTy::Bool,
            ParamValue::Str(_) => ParamTy::Str,
        }
    }
}

impl fmt::Display for ParamValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ParamValue::Int(v) => write!(f, "{v}"),
            ParamValue::Float(v) => write!(f, "{v}"),
            ParamValue::Bool(v) => write!(f, "{v}"),
            ParamValue::Str(v) => f.write_str(v),
        }
    }
}

impl From<i64> for ParamValue {
    fn from(v: i64) -> Self {
        ParamValue::Int(v)
    }
}
impl From<f64> for ParamValue {
    fn from(v: f64) -> Self {
        ParamValue::Float(v)
    }
}
impl From<bool> for ParamValue {
    fn from(v: bool) -> Self {
        ParamValue::Bool(v)
    }
}
impl From<&str> for ParamValue {
    fn from(v: &str) -> Self {
        ParamValue::Str(v.to_string())
    }
}

/// Parameter values by name, sorted (so spellings are canonical).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ParamMap(BTreeMap<String, ParamValue>);

impl ParamMap {
    /// The empty map.
    pub fn new() -> Self {
        ParamMap::default()
    }

    /// Add or replace a value.
    #[must_use]
    pub fn with(mut self, name: &str, v: impl Into<ParamValue>) -> Self {
        self.0.insert(name.to_string(), v.into());
        self
    }

    /// A value by name.
    pub fn get(&self, name: &str) -> Option<&ParamValue> {
        self.0.get(name)
    }

    /// An integer value.
    pub fn int(&self, name: &str) -> Option<i64> {
        match self.get(name) {
            Some(ParamValue::Int(v)) => Some(*v),
            _ => None,
        }
    }

    /// A float value (an integer is accepted).
    pub fn float(&self, name: &str) -> Option<f64> {
        match self.get(name) {
            Some(ParamValue::Float(v)) => Some(*v),
            Some(ParamValue::Int(v)) => Some(*v as f64),
            _ => None,
        }
    }

    /// A string value.
    pub fn str(&self, name: &str) -> Option<&str> {
        match self.get(name) {
            Some(ParamValue::Str(v)) => Some(v),
            _ => None,
        }
    }

    /// True if no value is set.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The values in name order.
    pub fn iter(&self) -> impl Iterator<Item = (&str, &ParamValue)> {
        self.0.iter().map(|(k, v)| (k.as_str(), v))
    }

    /// Check `self` against `specs` and fill defaults.
    ///
    /// # Errors
    /// [`Error::InvalidParams`] for an unknown name, a wrong type, an out-of-range integer or a missing required
    /// parameter.
    pub fn resolve(&self, specs: &[ParamSpec]) -> Result<ParamMap> {
        if let Some(k) = self
            .0
            .keys()
            .find(|k| !specs.iter().any(|s| s.name == k.as_str()))
        {
            return Err(Error::invalid(format!("unknown parameter `{k}`")));
        }
        let mut out = ParamMap::new();
        for s in specs {
            let v = match (self.0.get(s.name), s.default) {
                (Some(ParamValue::Int(i)), _) if s.ty == ParamTy::Float => {
                    ParamValue::Float(*i as f64)
                }
                (Some(v), _) => {
                    if v.ty() != s.ty {
                        return Err(Error::invalid(format!(
                            "parameter `{}` has the wrong type",
                            s.name
                        )));
                    }
                    v.clone()
                }
                (None, ParamDefault::Int(v)) => ParamValue::Int(v),
                (None, ParamDefault::Float(v)) => ParamValue::Float(v),
                (None, ParamDefault::Bool(v)) => ParamValue::Bool(v),
                (None, ParamDefault::Str(v)) => ParamValue::Str(v.to_string()),
                (None, ParamDefault::Required) => {
                    return Err(Error::invalid(format!(
                        "parameter `{}` is required",
                        s.name
                    )));
                }
            };
            if let (ParamValue::Int(i), Some((lo, hi))) = (&v, s.range) {
                if !(lo..=hi).contains(i) {
                    return Err(Error::invalid(format!(
                        "parameter `{}` must be in {lo}..={hi}",
                        s.name
                    )));
                }
            }
            out.0.insert(s.name.to_string(), v);
        }
        Ok(out)
    }

    /// The defaults of `specs`; `None` if some parameter is required.
    pub fn defaults(specs: &[ParamSpec]) -> Option<ParamMap> {
        ParamMap::new().resolve(specs).ok()
    }

    /// Each required parameter of `specs` set to one of its suggested values: one map per combination (the empty
    /// map when nothing is required). The other parameters are left out, so the spelling stays the short one that
    /// recipes use (`wholerows{shape=kpir}`) and the evaluation fills the defaults. Empty if a required parameter
    /// has no suggestion. Used by `why-not` to propose compilers such as `wholerows` and `hashlane`.
    pub fn suggestions(specs: &[ParamSpec]) -> Vec<ParamMap> {
        let mut maps = vec![ParamMap::new()];
        for s in specs.iter().filter(|s| s.default == ParamDefault::Required) {
            maps = maps
                .into_iter()
                .flat_map(|m| s.suggest.iter().map(move |c| m.clone().with(s.name, *c)))
                .collect();
        }
        maps.into_iter()
            .filter(|m| m.resolve(specs).is_ok())
            .collect()
    }
}

impl fmt::Display for ParamMap {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (i, (k, v)) in self.0.iter().enumerate() {
            if i > 0 {
                f.write_str(",")?;
            }
            write!(f, "{k}={v}")?;
        }
        Ok(())
    }
}

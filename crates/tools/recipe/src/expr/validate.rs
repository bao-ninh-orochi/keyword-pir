//! Validation and resolution of a parsed tree against the table of known ids.

use super::ids::*;
use super::parse::parse;
use super::tree::*;

/// The one spelling of a number in a canonical expression: a float with no fractional part is written as an
/// integer (`mean_load=65.0` is `mean_load=65`, `pow2_load(1.0)` is `pow2_load(1)`), also inside function values.
/// Whole numbers written as integers by every shipped recipe keep their text, hence their recipe hash.
fn canonical_number(v: Value) -> Value {
    match v {
        // 2^53: every smaller whole float is an exact `i64`.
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

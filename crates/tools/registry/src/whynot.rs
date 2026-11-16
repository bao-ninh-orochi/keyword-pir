//! Why-not: for a `no` cell, the nearest valid triples. Suggestions are single-slot edits (`docs/registry.md`,
//! "Matrix and why-not"): another compiler chain around the same root, another root under the same chain, another
//! construction, or another PIR; ranked by edit
//! distance, then typical cost, then `ok` before `ok*`, then spelling (so the order is deterministic).
use crate::matrix::{AdapterExpr, Cell, Verdict};
use crate::params::ParamMap;
use crate::registry::Registry;
use keyword_pir_core::{ConstructionKind, Result};

/// What a suggestion changes.
#[derive(Clone, Debug, PartialEq)]
pub enum Edit {
    /// A different adapter expression with the same root.
    Adapter(AdapterExpr),
    /// A different construction.
    Construction(ConstructionKind),
    /// A different PIR (its id).
    Pir(String),
}

/// One valid neighbour of an invalid triple.
#[derive(Clone, Debug, PartialEq)]
pub struct Suggestion {
    /// The edit.
    pub edit: Edit,
    /// Edit distance (nodes added or removed for adapters; 1 for a construction or PIR swap).
    pub distance: usize,
    /// Typical cost: the nodes of the expression plus the leaf's typical expansion.
    pub cost: f64,
    /// The verdict of the edited triple (never `No`).
    pub verdict: Verdict,
}

/// The verdict plus its suggestions.
#[derive(Clone, Debug, PartialEq)]
pub struct WhyNot {
    /// The verdict of the asked triple.
    pub verdict: Verdict,
    /// Valid neighbours, best first.
    pub suggestions: Vec<Suggestion>,
}

fn levenshtein(a: &[String], b: &[String]) -> usize {
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    for (i, x) in a.iter().enumerate() {
        let mut cur = vec![i + 1];
        for (j, y) in b.iter().enumerate() {
            let sub = prev[j] + usize::from(x != y);
            cur.push(sub.min(prev[j + 1] + 1).min(cur[j] + 1));
        }
        prev = cur;
    }
    prev[b.len()]
}

impl Registry {
    /// Adapter expressions with the root of `expr`: the bare leaf and up to two compilers around it, with
    /// default parameters and, for a required one, each suggested value (`ParamSpec::suggest`).
    fn candidate_exprs(&self, expr: &AdapterExpr) -> Vec<AdapterExpr> {
        let root = expr.root().clone();
        let mut out = vec![root.clone()];
        let mut layer = vec![root];
        for _ in 0..2 {
            let mut next = Vec::new();
            for e in &layer {
                for c in self.compilers() {
                    for p in ParamMap::suggestions(c.params) {
                        next.push(e.clone().wrap(c.meta.id, p));
                    }
                }
            }
            out.extend(next.iter().cloned());
            layer = next;
        }
        out
    }

    /// The same compiler chain around a different leaf.
    fn swap_root(expr: &AdapterExpr, leaf: AdapterExpr) -> AdapterExpr {
        match &expr.inner {
            None => leaf,
            Some(i) => AdapterExpr {
                id: expr.id.clone(),
                params: expr.params.clone(),
                inner: Some(Box::new(Self::swap_root(i, leaf))),
            },
        }
    }

    /// Evaluate the triple; for a `no`, list the valid single-slot edits, at most `limit`.
    ///
    /// # Errors
    /// As [`Registry::evaluate`] for the triple itself.
    pub fn why_not(
        &self,
        kind: ConstructionKind,
        pir: &str,
        expr: &AdapterExpr,
        ref_m: u64,
        limit: usize,
    ) -> Result<WhyNot> {
        self.why_not_with(kind, pir, expr, ref_m, limit, &AdapterExpr::clone)
    }

    /// [`Registry::why_not`] with `canon` applied to every adapter candidate before it is evaluated and listed.
    /// A caller that knows what an omitted parameter means for this PIR (`auto` of a recipe) passes the function
    /// that writes it out, so a suggestion has the spelling of the zoo triple it equals.
    ///
    /// # Errors
    /// As [`Registry::why_not`].
    pub fn why_not_with(
        &self,
        kind: ConstructionKind,
        pir: &str,
        expr: &AdapterExpr,
        ref_m: u64,
        limit: usize,
        canon: &dyn Fn(&AdapterExpr) -> AdapterExpr,
    ) -> Result<WhyNot> {
        let verdict = self.evaluate(kind, pir, expr, ref_m)?;
        if verdict.is_valid() {
            return Ok(WhyNot {
                verdict,
                suggestions: Vec::new(),
            });
        }
        let nodes = |e: &AdapterExpr| {
            e.chain().len() as f64 + self.adapter(&e.root().id).map_or(1.0, |a| a.typical_e.lo)
        };
        let mut out = Vec::new();
        let here = expr.chain();
        for cand in self.candidate_exprs(expr) {
            let cand = canon(&cand);
            if &cand == expr {
                continue;
            }
            if let Ok(v) = self.evaluate(kind, pir, &cand, ref_m) {
                if v.is_valid() {
                    out.push(Suggestion {
                        distance: levenshtein(&here, &cand.chain()),
                        cost: nodes(&cand),
                        verdict: v,
                        edit: Edit::Adapter(cand),
                    });
                }
            }
        }
        // another leaf under the same compilers (a single-slot edit of the root)
        for a in self.adapters() {
            if a.meta.id == expr.root().id {
                continue;
            }
            let Some(p) = ParamMap::defaults(a.params) else {
                continue;
            };
            let cand = canon(&Self::swap_root(expr, AdapterExpr::leaf(a.meta.id, p)));
            if let Ok(v) = self.evaluate(kind, pir, &cand, ref_m) {
                if v.is_valid() {
                    out.push(Suggestion {
                        distance: 1,
                        cost: nodes(&cand),
                        verdict: v,
                        edit: Edit::Adapter(cand),
                    });
                }
            }
        }
        for c in self.constructions() {
            if c.kind != kind {
                if let Ok(v) = self.evaluate(c.kind, pir, expr, ref_m) {
                    if v.is_valid() {
                        out.push(Suggestion {
                            edit: Edit::Construction(c.kind),
                            distance: 1,
                            cost: nodes(expr),
                            verdict: v,
                        });
                    }
                }
            }
        }
        for p in self.pirs() {
            if p.meta.id != pir {
                if let Ok(v) = self.evaluate(kind, p.meta.id, expr, ref_m) {
                    if v.is_valid() {
                        out.push(Suggestion {
                            edit: Edit::Pir(p.meta.id.to_string()),
                            distance: 1,
                            cost: nodes(expr),
                            verdict: v,
                        });
                    }
                }
            }
        }
        let key = |s: &Suggestion| match &s.edit {
            Edit::Adapter(e) => format!("a:{e}"),
            Edit::Construction(k) => format!("c:{k:?}"),
            Edit::Pir(p) => format!("p:{p}"),
        };
        out.sort_by(|a, b| {
            a.distance
                .cmp(&b.distance)
                .then(a.cost.total_cmp(&b.cost))
                .then((a.verdict.cell != Cell::Ok).cmp(&(b.verdict.cell != Cell::Ok)))
                .then_with(|| key(a).cmp(&key(b)))
        });
        out.truncate(limit);
        Ok(WhyNot {
            verdict,
            suggestions: out,
        })
    }
}

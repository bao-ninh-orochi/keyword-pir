//! `list`, `show` and `zoo`.
use crate::args::{Kind, ListArgs, MaturityArg, ShowArgs, ZooArgs};
use crate::fmtx::{self, table};
use crate::{CmdResult, Ctx, Failure, Output};
use keyword_pir_registry::{EntryMeta, Maturity, ParamSpec, Registry};
use serde_json::{Value, json};

/// One catalogue entry, flattened for listing.
#[derive(Debug)]
pub struct Row {
    /// `pirs`, `adapters`, `compilers` or `constructions`.
    pub kind: Kind,
    /// Metadata.
    pub meta: EntryMeta,
    /// Capability names (a compiler's are the ones it provides, a construction's the ones it asks of the PIR).
    pub caps: Vec<&'static str>,
}

/// The kind as the command line spells it.
#[must_use]
pub fn kind_name(k: Kind) -> &'static str {
    match k {
        Kind::Pirs => "pir",
        Kind::Adapters => "adapter",
        Kind::Compilers => "compiler",
        Kind::Constructions => "construction",
    }
}

/// The maturity as text.
#[must_use]
pub fn maturity_name(m: Maturity) -> &'static str {
    match m {
        Maturity::Reference => "reference",
        Maturity::Experimental => "experimental",
        Maturity::InsecureTest => "insecure-test",
    }
}

/// Every entry, by kind (PIRs, adapters, compilers, constructions) and then by id.
#[must_use]
pub fn rows(reg: &Registry) -> Vec<Row> {
    let mut out = Vec::new();
    for e in reg.pirs() {
        out.push(Row {
            kind: Kind::Pirs,
            meta: e.meta,
            caps: fmtx::pir_caps(e.caps),
        });
    }
    for e in reg.adapters() {
        out.push(Row {
            kind: Kind::Adapters,
            meta: e.meta,
            caps: fmtx::adapter_caps(e.caps),
        });
    }
    for e in reg.compilers() {
        out.push(Row {
            kind: Kind::Compilers,
            meta: e.meta,
            caps: fmtx::adapter_caps(e.sig.provides),
        });
    }
    let mut cons: Vec<_> = reg.constructions().iter().collect();
    cons.sort_by_key(|c| c.meta.id);
    for e in cons {
        out.push(Row {
            kind: Kind::Constructions,
            meta: e.meta,
            caps: fmtx::pir_caps(e.pir_requires),
        });
    }
    out
}

fn wants(a: Option<MaturityArg>, m: Maturity) -> bool {
    match a {
        None => true,
        Some(MaturityArg::Reference) => m == Maturity::Reference,
        Some(MaturityArg::Experimental) => m == Maturity::Experimental,
        Some(MaturityArg::InsecureTest) => m == Maturity::InsecureTest,
    }
}

/// `list`.
///
/// # Errors
/// A [`Failure`] with its exit code: usage (4) for a bad argument, incompatible (2) for a refused combination, internal (1) otherwise.
pub fn list(ctx: &Ctx, a: &ListArgs) -> CmdResult {
    let known = fmtx::all_cap_names();
    for c in &a.caps {
        if !known.contains(&c.as_str()) {
            return Err(Failure::usage(format!(
                "unknown capability `{c}` (one of {})",
                known.join(", ")
            )));
        }
    }
    let selected: Vec<Row> = rows(&ctx.reg)
        .into_iter()
        .filter(|r| a.kind.is_none_or(|k| k == r.kind))
        .filter(|r| wants(a.maturity, r.meta.maturity))
        .filter(|r| a.caps.iter().all(|c| r.caps.contains(&c.as_str())))
        .collect();
    if a.json {
        let v: Vec<Value> = selected
            .iter()
            .map(|r| {
                json!({
                    "id": r.meta.id, "name": r.meta.name, "kind": kind_name(r.kind),
                    "maturity": maturity_name(r.meta.maturity), "caps": r.caps,
                    "crate": r.meta.crate_name, "summary": r.meta.summary,
                })
            })
            .collect();
        return Ok(Output::ok(format!(
            "{}\n",
            serde_json::to_string_pretty(&v).unwrap_or_default()
        )));
    }
    let body: Vec<Vec<String>> = selected
        .iter()
        .map(|r| {
            vec![
                r.meta.id.to_string(),
                kind_name(r.kind).to_string(),
                maturity_name(r.meta.maturity).to_string(),
                fmtx::names(&r.caps),
                r.meta.summary.to_string(),
            ]
        })
        .collect();
    Ok(Output::ok(table(
        &["id", "kind", "maturity", "caps", "summary"],
        &body,
    )))
}

fn params_json(specs: &[ParamSpec]) -> Value {
    Value::Array(
        specs
            .iter()
            .map(|p| {
                json!({
                    "name": p.name, "type": fmtx::param_ty(p.ty), "default": fmtx::param_default(p.default),
                    "range": p.range.map(|(lo, hi)| json!([lo, hi])), "doc": p.doc,
                })
            })
            .collect(),
    )
}

/// One entry with its facts as `(label, value)` lines and its parameter specs.
#[derive(Debug)]
pub struct Facts {
    /// The entry.
    pub row: Row,
    /// The `(label, value)` lines.
    pub lines: Vec<(String, String)>,
    /// The parameters.
    pub params: &'static [ParamSpec],
}

/// The facts of one entry.
#[must_use]
pub fn facts(reg: &Registry, id: &str) -> Option<Facts> {
    let row = rows(reg).into_iter().find(|r| r.meta.id == id)?;
    let mut f: Vec<(String, String)> = Vec::new();
    let mut params: &'static [ParamSpec] = &[];
    match row.kind {
        Kind::Pirs => {
            let e = reg.pir(id)?;
            f.push(("caps".into(), fmtx::names(&row.caps)));
            f.push(("serves".into(), fmtx::names(&fmtx::serves(e.serves))));
            f.push((
                "build".into(),
                if e.build.is_some() {
                    "yes"
                } else {
                    "plan only (no Setup)"
                }
                .into(),
            ));
            params = e.params;
        }
        Kind::Adapters => {
            let e = reg.adapter(id)?;
            f.push(("shape".into(), fmtx::shape(e.shape).into()));
            f.push(("caps".into(), fmtx::names(&row.caps)));
            f.push(("decode".into(), fmtx::decode(e.decode).into()));
            f.push((
                "typical e".into(),
                format!(
                    "{}-{} ({})",
                    e.typical_e.lo, e.typical_e.hi, e.typical_e.basis
                ),
            ));
            f.push(("pp_R".into(), fmtx::pp_r(e.pp_r)));
            f.push(("probes".into(), fmtx::probes(e.probes)));
            f.push(("tau".into(), fmtx::tau(e.tau)));
            if let Some(t) = e.lane_twin {
                f.push(("lane twin".into(), t.to_string()));
            }
            params = e.params;
        }
        Kind::Compilers => {
            let e = reg.compiler(id)?;
            let s = e.sig;
            f.push(("input".into(), fmtx::shape(s.input).into()));
            f.push(("output".into(), fmtx::shape(s.output).into()));
            f.push((
                "requires".into(),
                fmtx::names(&fmtx::adapter_caps(s.requires)),
            ));
            f.push((
                "provides".into(),
                fmtx::names(&fmtx::adapter_caps(s.provides)),
            ));
            f.push((
                "preserves".into(),
                fmtx::names(&fmtx::adapter_caps(s.preserves)),
            ));
            f.push((
                "predicates".into(),
                if s.predicates.is_empty() {
                    "-".into()
                } else {
                    s.predicates
                        .iter()
                        .map(|p| format!("{p:?}"))
                        .collect::<Vec<_>>()
                        .join(",")
                },
            ));
            params = e.params;
        }
        Kind::Constructions => {
            let e = reg.constructions().iter().find(|c| c.meta.id == id)?;
            f.push(("theorem".into(), e.theorem.into()));
            f.push(("figure".into(), e.figure.into()));
            f.push((
                "PIR must be".into(),
                fmtx::names(&fmtx::pir_caps(e.pir_requires)),
            ));
            f.push((
                "adapter must be".into(),
                format!(
                    "{} {}",
                    fmtx::shape(e.adapter_requires.shape),
                    fmtx::names(&fmtx::adapter_caps(e.adapter_requires.caps))
                ),
            ));
        }
    }
    Some(Facts {
        row,
        lines: f,
        params,
    })
}

/// `show`.
///
/// # Errors
/// A [`Failure`] with its exit code: usage (4) for a bad argument, incompatible (2) for a refused combination, internal (1) otherwise.
pub fn show(ctx: &Ctx, a: &ShowArgs) -> CmdResult {
    let Some(Facts {
        row,
        lines: f,
        params,
    }) = facts(&ctx.reg, &a.id)
    else {
        return Err(Failure::usage(format!(
            "no catalogue entry `{}` (see `keyword-pir list`)",
            a.id
        )));
    };
    let m = row.meta;
    if a.json {
        let mut obj = json!({
            "id": m.id, "name": m.name, "kind": kind_name(row.kind),
            "maturity": maturity_name(m.maturity), "crate": m.crate_name, "summary": m.summary,
            "notes": m.notes, "cites": m.cites.iter().map(|c| c.key).collect::<Vec<_>>(),
            "params": params_json(params),
        });
        for (k, v) in &f {
            obj[k.replace(' ', "_")] = Value::String(v.clone());
        }
        return Ok(Output::ok(format!(
            "{}\n",
            serde_json::to_string_pretty(&obj).unwrap_or_default()
        )));
    }
    let mut s = format!(
        "{}  ({}, {})\n  {}\n",
        m.id,
        kind_name(row.kind),
        m.name,
        m.summary
    );
    s.push_str(&format!(
        "  maturity   {}\n  crate      {}\n",
        maturity_name(m.maturity),
        m.crate_name
    ));
    for (k, v) in &f {
        s.push_str(&format!("  {k:<10} {v}\n"));
    }
    if !m.cites.is_empty() {
        s.push_str(&format!(
            "  cites      {}\n",
            m.cites.iter().map(|c| c.key).collect::<Vec<_>>().join(", ")
        ));
    }
    if !m.notes.is_empty() {
        s.push_str(&format!("  notes      {}\n", m.notes));
    }
    if !params.is_empty() {
        s.push_str("\nparameters\n");
        for line in table(
            &["name", "type", "default", "range", "meaning"],
            &fmtx::param_rows(params),
        )
        .lines()
        {
            s.push_str(&format!("  {line}\n"));
        }
    }
    Ok(Output::ok(s))
}

/// A recipe's row in the zoo listing.
#[derive(Debug)]
pub struct ZooRow {
    /// Base id.
    pub id: String,
    /// `generic`, ... or `-` for a sweep.
    pub construction: String,
    /// The PIR id, or `-`.
    pub pir: String,
    /// The default variant's adapter expression, or `-` when it has none.
    pub adapter: String,
    /// The sweep driver (`expand`, `setup`, `appb`, `plan`), `None` for a keyword recipe.
    pub driver: Option<&'static str>,
    /// All variant ids.
    pub variants: Vec<String>,
    /// The paper reference.
    pub paper: String,
    /// The tags.
    pub tags: Vec<String>,
    /// The documented expected failure, if any.
    pub expect_failure: Option<String>,
}

/// The zoo rows of the recipes, sorted by id. Smoke recipes (`mock`) are listed only in a build with feature
/// `mock`, and `generated = true` leaves them out always.
///
/// # Errors
/// [`Failure`] (internal) when a recipe does not resolve.
pub fn zoo_rows(ctx: &Ctx, generated: bool) -> Result<Vec<ZooRow>, Failure> {
    let mut out = Vec::new();
    for r in &ctx.recipes {
        let d = r
            .resolve_default()
            .map_err(|e| Failure::internal(e.to_string()))?;
        let insecure = d.tags.iter().any(|t| t == "mock");
        if insecure && (generated || !cfg!(feature = "mock")) {
            continue;
        }
        let adapter = d
            .adapter
            .as_ref()
            .map_or_else(|| "-".to_string(), ToString::to_string);
        out.push(ZooRow {
            id: r.base_id().to_string(),
            construction: d.construction.map_or("-", |c| c.as_str()).to_string(),
            pir: d.pir.as_ref().map_or("-", |p| p.kind.as_str()).to_string(),
            adapter,
            driver: d
                .sweep
                .as_ref()
                .map(keyword_pir_recipe::recipe::Sweep::driver),
            variants: r.variants().iter().map(ToString::to_string).collect(),
            paper: d.paper.clone(),
            tags: d.tags.clone(),
            expect_failure: d.expect_failure.clone(),
        });
    }
    out.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(out)
}

/// The variant ids of `rows`, in row order; with `arity`, the variants of another BFF/SCF arity are dropped (a
/// variant without an arity axis stays). `run-set.sh` takes the AWS run's list from here (`zoo --tag aws-run
/// --variants --arity 3`).
#[must_use]
pub fn zoo_variants(rows: &[ZooRow], arity: Option<u32>) -> Vec<String> {
    rows.iter()
        .flat_map(|r| r.variants.iter())
        .filter(|v| {
            arity.is_none_or(|want| {
                v.parse::<keyword_pir_recipe::VariantId>()
                    .ok()
                    .and_then(|id| id.arity)
                    .is_none_or(|have| have == want)
            })
        })
        .cloned()
        .collect()
}

/// `zoo`.
///
/// # Errors
/// A [`Failure`] with its exit code: usage (4) for a bad argument, incompatible (2) for a refused combination, internal (1) otherwise.
pub fn zoo(ctx: &Ctx, a: &ZooArgs) -> CmdResult {
    let rows: Vec<ZooRow> = zoo_rows(ctx, false)?
        .into_iter()
        .filter(|r| a.tag.as_ref().is_none_or(|t| r.tags.contains(t)))
        .collect();
    if a.variants {
        let mut text = String::new();
        for v in zoo_variants(&rows, a.arity) {
            text.push_str(&v);
            text.push('\n');
        }
        return Ok(Output::ok(text));
    }
    if a.json {
        let v: Vec<Value> = rows
            .iter()
            .map(|r| {
                json!({
                    "id": r.id, "construction": r.construction, "pir": r.pir, "adapter": r.adapter,
                    "driver": r.driver, "variants": r.variants, "paper": r.paper, "tags": r.tags,
                    "expect_failure": r.expect_failure,
                })
            })
            .collect();
        return Ok(Output::ok(format!(
            "{}\n",
            serde_json::to_string_pretty(&v).unwrap_or_default()
        )));
    }
    let body: Vec<Vec<String>> = rows
        .iter()
        .map(|r| {
            vec![
                r.id.clone(),
                r.construction.clone(),
                r.pir.clone(),
                r.adapter.clone(),
                r.driver.unwrap_or("-").to_string(),
                r.variants.len().to_string(),
                r.paper.clone(),
            ]
        })
        .collect();
    Ok(Output::ok(table(
        &[
            "id",
            "construction",
            "pir",
            "adapter",
            "driver",
            "variants",
            "paper",
        ],
        &body,
    )))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `list --caps` accepts exactly the names the catalogue's entries can carry: no entry has a capability the
    /// flag refuses, and every accepted name is a PIR or adapter flag.
    #[test]
    fn the_accepted_capability_names_cover_every_entry() {
        let known = fmtx::all_cap_names();
        let reg = keyword_pir_catalogue::builtin();
        let mut seen = std::collections::BTreeSet::new();
        for r in rows(&reg) {
            for c in r.caps {
                assert!(
                    known.contains(&c),
                    "`{c}` of `{}` is not accepted",
                    r.meta.id
                );
                seen.insert(c);
            }
        }
        assert!(seen.len() >= 8, "only {seen:?} appear in the catalogue");
    }
}

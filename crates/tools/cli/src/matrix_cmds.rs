//! `matrix` and `why-not`.
use crate::args::{MatrixArgs, MatrixFormat, WhyNotArgs};
use crate::fmtx::{md_table, table};
use crate::target::{flavor, parse_expr};
use crate::{CmdResult, Ctx, Failure, Output, exit};
use keyword_pir_catalogue::matrix::{
    CONSTRUCTIONS, PIRS, ROWS, cell, construction_id, construction_of, why_not as why_not_for,
};
use keyword_pir_catalogue::to_registry_expr;
use keyword_pir_registry::{Cell, Edit, Registry, Verdict};
use serde_json::{Value, json};

/// A cell as the tables print it: `ok (recipe)`, `ok*`, `cond E-SHAPE`, `no E-ALIGN`, and `(d=1)` for an adapter
/// with one probe, where generic, partite and homomorphic coincide.
#[must_use]
pub fn cell_text(v: &Verdict) -> String {
    let mut s = v.to_string();
    if let Some(r) = &v.recipe {
        s.push_str(&format!(" ({r})"));
    }
    if v.degenerate {
        s.push_str(" (d=1)");
    }
    s
}

/// The columns of the matrix, after the optional filters.
fn columns(
    construction: Option<&str>,
    pir: Option<&str>,
) -> Result<Vec<(keyword_pir_core::ConstructionKind, &'static str)>, Failure> {
    if let Some(c) = construction {
        if construction_of(c).is_none() {
            return Err(Failure::usage(format!(
                "unknown construction `{c}` (generic, partite, homomorphic or linear)"
            )));
        }
    }
    if let Some(p) = pir {
        if !PIRS.contains(&p) {
            return Err(Failure::usage(format!(
                "the matrix has the PIRs {}; `{p}` is not one",
                PIRS.join(" and ")
            )));
        }
    }
    let mut cols = Vec::new();
    for k in CONSTRUCTIONS {
        for p in PIRS {
            if construction.is_none_or(|c| c == construction_id(k)) && pir.is_none_or(|q| q == p) {
                cols.push((k, p));
            }
        }
    }
    Ok(cols)
}

/// The matrix as header and rows of text, and as JSON cells.
#[derive(Debug)]
pub struct MatrixData {
    /// The column headers.
    pub header: Vec<String>,
    /// The rows of text.
    pub rows: Vec<Vec<String>>,
    /// The cells as JSON.
    pub cells: Vec<Value>,
}

/// Evaluate the matrix at the reference size `m`, after the optional filters.
///
/// # Errors
/// [`Failure`] (usage) for an unknown construction or PIR filter; (internal) when the matrix cannot be evaluated.
pub fn compute(
    reg: &Registry,
    m: u64,
    construction: Option<&str>,
    pir: Option<&str>,
) -> Result<MatrixData, Failure> {
    let cols = columns(construction, pir)?;
    let mut header = vec!["adapter expression".to_string()];
    header.extend(
        cols.iter()
            .map(|(k, p)| format!("{} / {p}", construction_id(*k))),
    );
    let mut rows = Vec::new();
    let mut json_cells = Vec::new();
    for row in ROWS {
        let mut line = vec![(*row).to_string()];
        for (k, p) in &cols {
            let (expr, v) = cell(reg, row, *k, p, m)?;
            line.push(cell_text(&v));
            json_cells.push(json!({
                "row": row, "expression": expr.to_string(), "construction": construction_id(*k), "pir": p,
                "cell": match v.cell { Cell::Ok => "ok", Cell::OkStar => "ok*", Cell::Cond => "cond", Cell::No => "no" },
                "code": v.code.map(keyword_pir_registry::Code::as_str), "recipe": v.recipe, "degenerate": v.degenerate,
            }));
        }
        rows.push(line);
    }
    Ok(MatrixData {
        header,
        rows,
        cells: json_cells,
    })
}

/// `matrix`.
///
/// # Errors
/// A [`Failure`] with its exit code: usage (4) for a bad argument, incompatible (2) for a refused combination, internal (1) otherwise.
pub fn matrix(ctx: &Ctx, a: &MatrixArgs) -> CmdResult {
    let MatrixData {
        header,
        rows,
        cells,
    } = compute(&ctx.reg, a.m, a.construction.as_deref(), a.pir.as_deref())?;
    let h: Vec<&str> = header.iter().map(String::as_str).collect();
    let text = match a.format {
        MatrixFormat::Ascii => table(&h, &rows),
        MatrixFormat::Md => md_table(&h, &rows),
        MatrixFormat::Json => format!(
            "{}\n",
            serde_json::to_string_pretty(&json!({ "m": a.m, "cells": cells })).unwrap_or_default()
        ),
    };
    Ok(Output::ok(text))
}

/// `why-not`.
///
/// # Errors
/// A [`Failure`] with its exit code: usage (4) for a bad argument, incompatible (2) for a refused combination, internal (1) otherwise.
pub fn why_not(ctx: &Ctx, a: &WhyNotArgs) -> CmdResult {
    let kind = construction_of(&a.construction).ok_or_else(|| {
        Failure::usage(format!(
            "unknown construction `{}` (generic, partite, homomorphic or linear)",
            a.construction
        ))
    })?;
    if ctx.reg.pir(&a.pir).is_none() {
        return Err(Failure::usage(format!("unknown PIR `{}`", a.pir)));
    }
    let recipe_expr = parse_expr(&a.expr, flavor(&a.pir))?;
    if !recipe_expr.holes().is_empty() {
        return Err(Failure::usage(
            "the expression has a hole (`?`); give every parameter a value",
        ));
    }
    let expr = to_registry_expr(&recipe_expr)?;
    let w = why_not_for(&ctx.reg, kind, &a.pir, &expr, a.m, a.limit)?;
    let v = &w.verdict;
    let head = match v.cell {
        Cell::No => "no  ",
        Cell::Cond => "cond",
        Cell::Ok | Cell::OkStar => {
            if v.cell == Cell::Ok {
                "ok  "
            } else {
                "ok* "
            }
        }
    };
    let mut s = format!("{head} {} x {} x {}\n", a.construction, a.pir, expr);
    if let Some(r) = &v.recipe {
        s.push_str(&format!("  zoo recipe: {r}\n"));
    }
    if let Some(code) = v.code {
        s.push_str(&format!("  {code}  {}\n", v.detail));
    }
    for sug in &w.suggestions {
        let what = match &sug.edit {
            Edit::Adapter(e) => e.to_string(),
            Edit::Construction(k) => format!("construction {}", construction_id(*k)),
            Edit::Pir(p) => format!("PIR {p}"),
        };
        let zoo = sug
            .verdict
            .recipe
            .as_ref()
            .map_or(String::new(), |r| format!("  [zoo: {r}]"));
        s.push_str(&format!("  try  {what}   {}{zoo}\n", sug.verdict));
    }
    let code = if v.cell == Cell::No {
        exit::INCOMPATIBLE
    } else {
        exit::OK
    };
    Ok(Output {
        text: s,
        err: String::new(),
        code,
    })
}

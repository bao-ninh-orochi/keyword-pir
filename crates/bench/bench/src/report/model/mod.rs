//! The evaluation tables of the final paper as data: Table II (the merged cost
//! table, `tab:steps` = `tab:sota`), Table III (`tab:eval-full`, the costs at
//! 1024 B), Table IV (`tab:eval-params`) and Table V (`tab:eval-setup` with the
//! phases of LanePIR).
//!
//! The thirteen rows are a static table keyed by recipe, with the paper's macros
//! as labels. Every cell is derived from the columns of one selection of
//! `answer.csv` rows (and of `setup.csv` for Table V) by a rule written once:
//!
//! - `query` and `answer` are `query_bytes` and `answer_bytes` in kB, `hint` is
//!   `hint_bytes` in MB, `time` is `answer_mean_ns` in ms, `e` is `expansion`;
//! - the matrix of one index PIR query has `rho = query_bytes / (4 q)` rows and
//!   `omega = answer_bytes / (4 a)` columns (4 B per element of `Z_q`), where
//!   `q = num_queries` and `a = num_answers`;
//! - `work` is `answer_runs * rho * omega` elements of `Z_p`, in millions: the
//!   multiplications of the server's `Answer` runs for one keyword query;
//! - `d or L` is `L = lanes` when the row has lanes and `d = num_queries` otherwise;
//! - Table V is the mean, and the sample standard deviation (n - 1), of
//!   `total_s` over the trials; `hint` is the mean `hint_s` over the mean `total_s`;
//!   the phases are the means of `fit_s` (the search for rho), `place_s`, `solve_s`
//!   and `hint_s`, and `other` is the rest of `total_s`.
//!
//! Bold marks, per shape block and numeric column, every row whose exact value
//! equals the exact minimum (the paper: "on exact bytes"). A cell the data does
//! not give is never filled in: a row whose selection lacks a column becomes
//! [`Slot::Missing`], which `--verify` reports by column name.

mod markdown;
mod setup;
mod tex;

use super::select::{Cell, Selection};
pub use markdown::{map_kb, markdown, setup_markdown};
pub use setup::{
    PHASE_ROWS, SetupModel, SetupRow, SetupStats, build_setup, phase_field, setup_incomplete,
    setup_stats, t5_field, t5_tex,
};
pub use tex::{t2_field, t2_tex, t3_field, t3_tex, t4_field, t4_tex};

/// The two value sizes of the paper, in the order of the columns.
pub const SIZES: [u32; 2] = [256, 1024];

/// Shape block of a row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    /// SimplePIR, `n = 1275`.
    Square,
    /// FrodoPIR, `n = 1566`.
    Tall,
}

/// Where a row comes from.
#[derive(Clone, Copy, Debug)]
pub struct RowDef {
    /// ID infix (`KVS-S`).
    pub id: &'static str,
    /// Shape block.
    pub shape: Shape,
    /// Base recipe id.
    pub recipe: &'static str,
    /// True if the variant id carries `,d3` (the BFF arity of the paper run).
    pub d3: bool,
    /// Row label in Tables III to V, in the paper's macros.
    pub label: &'static str,
    /// Row label in Table II.
    pub label_ii: &'static str,
    /// The `\Sigma` of Table II.
    pub sigma: &'static str,
}

impl RowDef {
    /// The variant id at a value size.
    pub fn variant(&self, value_bytes: u32) -> String {
        let d = if self.d3 { ",d3" } else { "" };
        format!("{}@{value_bytes}{d}", self.recipe)
    }
}

const fn def(
    id: &'static str,
    shape: Shape,
    recipe: &'static str,
    d3: bool,
    label: &'static str,
    sigma: &'static str,
) -> RowDef {
    RowDef {
        id,
        shape,
        recipe,
        d3,
        label,
        label_ii: label,
        sigma,
    }
}

/// The thirteen rows, in the order of Tables III to V.
#[rustfmt::skip]
pub const ROWS: [RowDef; 13] = [
    def("KVS-S", Shape::Square, "kpir-kvs-s", true, "\\kpirkvs", "gen"),
    def("HASH-S", Shape::Square, "kpir-hash-s", false, "\\kpirhash", "gen"),
    def("INDEX-S", Shape::Square, "kpir-index-s", false, "\\kpirindex", "lane"),
    def("PART-S", Shape::Square, "ibff-s", true, "\\mbox{\\ibff-S}", "part"),
    def("RISE-S", Shape::Square, "risepir-s", false, "\\mbox{\\risepir-S}", "part"),
    def("LANE-S", Shape::Square, "lanepir-s", false, "\\mbox{\\lanepir-S}", "lane"),
    def("KVS-F", Shape::Tall, "kpir-kvs-f", true, "\\kpirkvs", "gen"),
    def("HASH-F", Shape::Tall, "kpir-hash-f", false, "\\kpirhash", "gen"),
    def("PART-F", Shape::Tall, "ibff-f", true, "\\mbox{\\ibff-F}", "part"),
    def("HOM-F", Shape::Tall, "ibff-hom-f", true, "\\mbox{\\ibffhom-F}", "hom"),
    def("CHL-F", Shape::Tall, "chalamet-layout-f", false, "\\chalamet layout", "lane"),
    def("RISE-F", Shape::Tall, "risepir-f", false, "\\mbox{\\risepir-F}", "part"),
    def("LANE-F", Shape::Tall, "lanepir-f", false, "\\mbox{\\lanepir-F}", "lane"),
];

/// The order of the rows in Table II: indices into [`ROWS`].
const ORDER_II: [usize; 13] = [0, 1, 3, 4, 2, 5, 6, 7, 8, 11, 9, 10, 12];

/// The label of a row in Table II.
fn label_ii(d: &RowDef) -> &'static str {
    if d.id == "INDEX-S" {
        "\\kpirindex\\unskip$^{\\ast}$"
    } else {
        d.label_ii
    }
}

/// What the data gives for one row at one size.
#[derive(Clone, Debug, PartialEq)]
pub enum Slot<T> {
    /// No contract row for the variant.
    Absent,
    /// A contract row without a column this table needs.
    Missing(&'static str),
    /// The values.
    Ok(T),
}

impl<T> Slot<T> {
    /// The values, if complete.
    pub fn ok(&self) -> Option<&T> {
        match self {
            Slot::Ok(v) => Some(v),
            _ => None,
        }
    }
}

/// The cost values of one variant, in the units the paper prints.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Vals {
    /// Index queries of a keyword query.
    pub q: u64,
    /// Answers.
    pub a: u64,
    /// Expansion `e`.
    pub e: f64,
    /// Elements of `Z_p` that `Answer` multiplies, millions.
    pub work_m: f64,
    /// Query, kB.
    pub qry_kb: f64,
    /// Answer, kB.
    pub ans_kb: f64,
    /// Hint, MB.
    pub hint_mb: f64,
    /// Time of `Answer`, ms.
    pub time_ms: f64,
    /// Client map, kB (0 if the variant keeps none).
    pub map_kb: f64,
    /// Aggregation alone, ns (`Sigma_hom` only).
    pub agg_ns: Option<f64>,
    /// `kappa`.
    pub kappa: u64,
    /// Cell width `w`.
    pub w: u64,
    /// Cells `N` of the index PIR scheme.
    pub n_cells: u64,
    /// Lanes `L`, if the adapter has them.
    pub lanes: Option<u64>,
    /// Rows `rho` of one query matrix.
    pub rho: u64,
    /// Columns `omega` of one query matrix.
    pub omega: u64,
    /// `log2` of the index PIR term of `delta`.
    pub log2_delta: f64,
}

fn col_f(c: &Cell, col: &'static str) -> Result<f64, &'static str> {
    c.f(col).ok_or(col)
}

fn col_u(c: &Cell, col: &'static str) -> Result<u64, &'static str> {
    c.u(col).ok_or(col)
}

fn as_f(x: u64) -> f64 {
    x as f64
}

/// The values of a cell, or the name of the first column it lacks.
///
/// # Errors
/// The name of a column that is blank or not a number in some repeat.
pub fn vals(c: &Cell) -> Result<Vals, &'static str> {
    let q = col_u(c, "num_queries")?;
    let a = col_u(c, "num_answers")?;
    if q == 0 {
        return Err("num_queries");
    }
    if a == 0 {
        return Err("num_answers");
    }
    let runs = col_u(c, "answer_runs")?;
    let qb = col_f(c, "query_bytes")?;
    let ab = col_f(c, "answer_bytes")?;
    let rho = (qb / 4.0 / as_f(q)).round();
    let omega = (ab / 4.0 / as_f(a)).round();
    Ok(Vals {
        q,
        a,
        e: col_f(c, "expansion")?,
        work_m: as_f(runs) * rho * omega / 1e6,
        qry_kb: qb / 1e3,
        ans_kb: ab / 1e3,
        hint_mb: col_f(c, "hint_bytes")? / 1e6,
        time_ms: col_f(c, "answer_mean_ns")? / 1e6,
        map_kb: c.f("map_bytes").unwrap_or(0.0) / 1e3,
        agg_ns: c.f("agg_mean_ns"),
        kappa: col_u(c, "kappa")?,
        w: col_u(c, "w")?,
        n_cells: col_u(c, "cells_total")?,
        lanes: c.u("lanes").filter(|l| *l > 0),
        rho: rho as u64,
        omega: omega as u64,
        log2_delta: col_f(c, "log2_delta_pi")?,
    })
}

/// One row of Tables II to IV: the values at 256 B and at 1024 B.
#[derive(Clone, Debug)]
pub struct Row {
    /// Definition.
    pub def: RowDef,
    /// `[256 B, 1024 B]`.
    pub at: [Slot<Vals>; 2],
}

/// Tables II to IV.
#[derive(Clone, Debug, Default)]
pub struct Model {
    /// The thirteen rows, in the order of [`ROWS`].
    pub rows: Vec<Row>,
}

impl Model {
    /// The row of an ID infix.
    pub fn row(&self, id: &str) -> Option<&Row> {
        self.rows.iter().find(|r| r.def.id == id)
    }

    /// The complete values of a row at `SIZES[i]`.
    pub fn v(&self, id: &str, i: usize) -> Option<&Vals> {
        self.row(id)?.at[i].ok()
    }
}

/// Build the model from the selected answer rows.
pub fn build(sel: &Selection) -> Model {
    Model {
        rows: ROWS
            .iter()
            .map(|d| Row {
                def: *d,
                at: SIZES.map(|vb| match sel.get(&d.variant(vb)) {
                    None => Slot::Absent,
                    Some(c) => vals(c).map_or_else(Slot::Missing, Slot::Ok),
                }),
            })
            .collect(),
    }
}

/// The columns an expected variant lacks, as `(variant, column)`, for `--verify`.
pub fn incomplete(m: &Model) -> Vec<(String, &'static str)> {
    let mut out = Vec::new();
    for r in &m.rows {
        for (i, vb) in SIZES.iter().enumerate() {
            if let Slot::Missing(col) = r.at[i] {
                out.push((r.def.variant(*vb), col));
            }
        }
    }
    out
}

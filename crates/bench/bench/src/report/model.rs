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

use super::print;
use super::select::{Cell, Selection};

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

#[allow(clippy::cast_precision_loss)]
fn as_f(x: u64) -> f64 {
    x as f64
}

/// The values of a cell, or the name of the first column it lacks.
///
/// # Errors
/// The name of a column that is blank or not a number in some repeat.
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::similar_names
)]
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

// ---------------------------------------------------------------------------
// Cells
// ---------------------------------------------------------------------------

/// How a number prints.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// A count.
    Int,
    /// Sizes and work: the three tiers of [`print::size`].
    Size,
    /// Milliseconds.
    Time,
    /// Expansion, three decimals.
    Exp,
}

/// `(plain, LaTeX)` text of a number: the LaTeX form has the thin spaces.
fn text(kind: Kind, x: f64) -> (String, String) {
    match kind {
        Kind::Int => {
            let p = print::int(x);
            let t = print::group_thousands(&p);
            (p, t)
        }
        Kind::Size => (print::size(x), print::size_tex(x)),
        Kind::Time => {
            let p = print::time_ms(x);
            (p.clone(), p)
        }
        Kind::Exp => {
            let p = print::expansion(x);
            (p.clone(), p)
        }
    }
}

/// For one column of a block: the bold flag of each row (exact minimum).
#[allow(clippy::float_cmp)]
fn bold_flags(col: &[Option<f64>]) -> Vec<bool> {
    let min = col.iter().flatten().copied().fold(f64::INFINITY, f64::min);
    col.iter().map(|v| v.is_some_and(|x| x == min)).collect()
}

fn d_or_l(v: &Vals, plain: bool) -> String {
    let (k, x) = v.lanes.map_or(("d", v.q), |l| ("L", l));
    if plain {
        format!("{k}={x}")
    } else {
        format!("{k}{{=}}{x}")
    }
}

/// The plain text of a Table II field of a row: `Q`, `A`, `E`, `WORK`, `QRY`,
/// `ANS`, `HINT` (at 256 B), `T256` and `T1K`.
pub fn t2_field(r: &Row, field: &str) -> Option<String> {
    let v = r.at[0].ok();
    let k = r.at[1].ok();
    #[allow(clippy::cast_precision_loss)]
    Some(match field {
        "Q" => v?.q.to_string(),
        "A" => v?.a.to_string(),
        "E" => text(Kind::Exp, v?.e).0,
        "WORK" => text(Kind::Size, v?.work_m).0,
        "QRY" => text(Kind::Size, v?.qry_kb).0,
        "ANS" => text(Kind::Size, v?.ans_kb).0,
        "HINT" => text(Kind::Size, v?.hint_mb).0,
        "T256" => text(Kind::Time, v?.time_ms).0,
        "T1K" => text(Kind::Time, k?.time_ms).0,
        _ => return None,
    })
}

/// The plain text of a Table III field (the 1024 B values): `QRY`, `ANS`,
/// `HINT`, `E`, `WORK`, `TIME`.
pub fn t3_field(r: &Row, field: &str) -> Option<String> {
    let v = r.at[1].ok()?;
    Some(match field {
        "QRY" => text(Kind::Size, v.qry_kb).0,
        "ANS" => text(Kind::Size, v.ans_kb).0,
        "HINT" => text(Kind::Size, v.hint_mb).0,
        "E" => text(Kind::Exp, v.e).0,
        "WORK" => text(Kind::Size, v.work_m).0,
        "TIME" => text(Kind::Time, v.time_ms).0,
        _ => return None,
    })
}

/// The plain text of a Table IV field at a size: `KAPPA`, `W`, `N`, `E`, `DL`
/// (`d=3` or `L=77`), `RHO`, `OMEGA`, `DELTA`.
pub fn t4_field(r: &Row, size: usize, field: &str) -> Option<String> {
    let v = r.at[size].ok()?;
    #[allow(clippy::cast_precision_loss)]
    Some(match field {
        "KAPPA" => v.kappa.to_string(),
        "W" => v.w.to_string(),
        "N" => v.n_cells.to_string(),
        "E" => text(Kind::Exp, v.e).0,
        "DL" => d_or_l(v, true),
        "RHO" => v.rho.to_string(),
        "OMEGA" => v.omega.to_string(),
        "DELTA" => format!("{:.1}", v.log2_delta),
        _ => return None,
    })
}

const NOT_RUN: &str = "not run";

fn heading(out: &mut String, cols: usize, shape: Shape, with_n: bool) {
    let h = match (shape, with_n) {
        (Shape::Square, true) => "\\simplepir, $n=1275$",
        (Shape::Tall, true) => "\\frodo, $n=1566$",
        (Shape::Square, false) => "\\simplepir",
        (Shape::Tall, false) => "\\frodo",
    };
    out.push_str(&format!(
        "\\multicolumn{{{cols}}}{{@{{}}l}}{{\\textit{{{h}}}}}\\\\\n"
    ));
}

fn unavailable(out: &mut String, label: &str, cols: usize, why: &str) {
    out.push_str(&format!(
        "{label} & \\multicolumn{{{}}}{{c}}{{{why}}} \\\\\n",
        cols - 1
    ));
}

fn math(s: &str, bold: bool) -> String {
    print::math(s, bold)
}

/// Rows of a table: the block structure shared by Tables II to V. `rows` are the
/// row indices in table order; `emit` writes one row given its position.
fn blocks(
    out: &mut String,
    cols: usize,
    with_n: bool,
    order: &[usize],
    mut emit: impl FnMut(&mut String, usize, &[usize]),
) {
    for shape in [Shape::Square, Shape::Tall] {
        if shape == Shape::Tall {
            out.push_str("\\midrule\n");
        }
        heading(out, cols, shape, with_n);
        let block: Vec<usize> = order
            .iter()
            .copied()
            .filter(|i| ROWS[*i].shape == shape)
            .collect();
        for (pos, i) in block.iter().enumerate() {
            emit(out, pos, &block);
            let _ = i;
        }
    }
}

/// Bold flags of a column over the rows of a block.
fn column(rows: &[Row], block: &[usize], size: usize, get: impl Fn(&Vals) -> f64) -> Vec<bool> {
    let col: Vec<Option<f64>> = block
        .iter()
        .map(|i| rows[*i].at[size].ok().map(&get))
        .collect();
    bold_flags(&col)
}

/// `% BEGIN tab:steps` ... `% END tab:steps`: the body of Table II.
pub fn t2_tex(m: &Model) -> String {
    let mut out = String::from("% BEGIN tab:steps\n");
    let mut flags: Vec<Vec<bool>> = Vec::new();
    blocks(&mut out, 10, true, &ORDER_II, |out, pos, block| {
        if pos == 0 {
            flags = vec![
                column(&m.rows, block, 0, |v| v.e),
                column(&m.rows, block, 0, |v| v.work_m),
                column(&m.rows, block, 0, |v| v.qry_kb),
                column(&m.rows, block, 0, |v| v.ans_kb),
                column(&m.rows, block, 0, |v| v.hint_mb),
                column(&m.rows, block, 0, |v| v.time_ms),
                column(&m.rows, block, 1, |v| v.time_ms),
            ];
        }
        let r = &m.rows[block[pos]];
        let label = label_ii(&r.def);
        let (Some(a), Some(b)) = (r.at[0].ok(), r.at[1].ok()) else {
            let why = if matches!(r.at[0], Slot::Missing(_)) || matches!(r.at[1], Slot::Missing(_))
            {
                "incomplete"
            } else {
                NOT_RUN
            };
            unavailable(out, label, 10, why);
            return;
        };
        let bold = |k: usize| flags[k][pos];
        let cell = |k: usize, kind: Kind, x: f64| math(&text(kind, x).1, bold(k));
        out.push_str(&format!(
            "{label} & $\\mathsf{{{}}}$ & ${}$, ${}$ & {} & {} & {} & {} & {} & {} & {} \\\\\n",
            r.def.sigma,
            a.q,
            a.a,
            cell(0, Kind::Exp, a.e),
            cell(1, Kind::Size, a.work_m),
            cell(2, Kind::Size, a.qry_kb),
            cell(3, Kind::Size, a.ans_kb),
            cell(4, Kind::Size, a.hint_mb),
            cell(5, Kind::Time, a.time_ms),
            cell(6, Kind::Time, b.time_ms),
        ));
    });
    out.push_str("% END tab:steps\n");
    out
}

/// `% BEGIN tab:eval-full` ... `% END tab:eval-full`: the body of Table III.
pub fn t3_tex(m: &Model) -> String {
    let order: Vec<usize> = (0..ROWS.len()).collect();
    let mut out = String::from("% BEGIN tab:eval-full\n");
    let mut flags: Vec<Vec<bool>> = Vec::new();
    blocks(&mut out, 7, true, &order, |out, pos, block| {
        if pos == 0 {
            flags = vec![
                column(&m.rows, block, 1, |v| v.qry_kb),
                column(&m.rows, block, 1, |v| v.ans_kb),
                column(&m.rows, block, 1, |v| v.hint_mb),
                column(&m.rows, block, 1, |v| v.e),
                column(&m.rows, block, 1, |v| v.work_m),
                column(&m.rows, block, 1, |v| v.time_ms),
            ];
        }
        let r = &m.rows[block[pos]];
        let Some(v) = r.at[1].ok() else {
            let why = if matches!(r.at[1], Slot::Missing(_)) {
                "incomplete"
            } else {
                NOT_RUN
            };
            unavailable(out, r.def.label, 7, why);
            return;
        };
        let cell = |k: usize, kind: Kind, x: f64| math(&text(kind, x).1, flags[k][pos]);
        out.push_str(&format!(
            "{} & {} & {} & {} & {} & {} & {} \\\\\n",
            r.def.label,
            cell(0, Kind::Size, v.qry_kb),
            cell(1, Kind::Size, v.ans_kb),
            cell(2, Kind::Size, v.hint_mb),
            cell(3, Kind::Exp, v.e),
            cell(4, Kind::Size, v.work_m),
            cell(5, Kind::Time, v.time_ms),
        ));
    });
    out.push_str("% END tab:eval-full\n");
    out
}

/// `% BEGIN tab:eval-params` ... `% END tab:eval-params`: the body of Table IV.
pub fn t4_tex(m: &Model) -> String {
    let order: Vec<usize> = (0..ROWS.len()).collect();
    let mut out = String::from("% BEGIN tab:eval-params\n");
    blocks(&mut out, 17, true, &order, |out, pos, block| {
        let r = &m.rows[block[pos]];
        let (Some(a), Some(b)) = (r.at[0].ok(), r.at[1].ok()) else {
            let why = if matches!(r.at[0], Slot::Missing(_)) || matches!(r.at[1], Slot::Missing(_))
            {
                "incomplete"
            } else {
                NOT_RUN
            };
            unavailable(out, r.def.label, 17, why);
            return;
        };
        let half = |v: &Vals| {
            [
                math(&v.kappa.to_string(), false),
                math(&v.w.to_string(), false),
                math(&text(Kind::Int, as_f(v.n_cells)).1, false),
                math(&text(Kind::Exp, v.e).1, false),
                math(&d_or_l(v, false), false),
                math(&text(Kind::Int, as_f(v.rho)).1, false),
                math(&text(Kind::Int, as_f(v.omega)).1, false),
                math(&format!("{:.1}", v.log2_delta), false),
            ]
            .join(" & ")
        };
        out.push_str(&format!(
            "{} & {} & {} \\\\\n",
            r.def.label,
            half(a),
            half(b)
        ));
    });
    out.push_str("% END tab:eval-params\n");
    out
}

// ---------------------------------------------------------------------------
// Table V
// ---------------------------------------------------------------------------

/// The setup of one variant over its trials, seconds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SetupStats {
    /// Mean of `total_s`.
    pub total: f64,
    /// Sample standard deviation of `total_s`.
    pub sd: f64,
    /// Mean `hint_s` over mean `total_s`, percent.
    pub hint_share: f64,
    /// Mean `fit_s`, the search for rho.
    pub search: f64,
    /// Mean `place_s`.
    pub place: f64,
    /// Mean `solve_s`.
    pub solve: f64,
    /// Mean `hint_s`.
    pub hint: f64,
    /// `total` less the four phases.
    pub other: f64,
}

/// The statistics of a setup cell, or the first column it lacks.
///
/// # Errors
/// The name of a column that is blank or not a number in some trial.
pub fn setup_stats(c: &Cell) -> Result<SetupStats, &'static str> {
    let total = col_f(c, "total_s")?;
    let hint = col_f(c, "hint_s")?;
    let search = col_f(c, "fit_s")?;
    let place = col_f(c, "place_s")?;
    let solve = col_f(c, "solve_s")?;
    let totals: Vec<f64> = c
        .recs
        .iter()
        .filter_map(|r| r.get("total_s")?.parse().ok())
        .collect();
    let n = as_f(totals.len() as u64);
    let sd = if totals.len() < 2 {
        0.0
    } else {
        (totals.iter().map(|t| (t - total).powi(2)).sum::<f64>() / (n - 1.0)).sqrt()
    };
    Ok(SetupStats {
        total,
        sd,
        hint_share: 100.0 * hint / total,
        search,
        place,
        solve,
        hint,
        other: total - search - place - solve - hint,
    })
}

/// One row of Table V.
#[derive(Clone, Debug)]
pub struct SetupRow {
    /// Definition.
    pub def: RowDef,
    /// `[256 B, 1024 B]`.
    pub at: [Slot<SetupStats>; 2],
}

/// Table V.
#[derive(Clone, Debug, Default)]
pub struct SetupModel {
    /// The thirteen rows, in the order of [`ROWS`].
    pub rows: Vec<SetupRow>,
}

impl SetupModel {
    /// The row of an ID infix.
    pub fn row(&self, id: &str) -> Option<&SetupRow> {
        self.rows.iter().find(|r| r.def.id == id)
    }

    /// The statistics of a row at `SIZES[i]`.
    pub fn s(&self, id: &str, i: usize) -> Option<&SetupStats> {
        self.row(id)?.at[i].ok()
    }
}

/// Build Table V from the selected setup rows.
pub fn build_setup(sel: &Selection) -> SetupModel {
    SetupModel {
        rows: ROWS
            .iter()
            .map(|d| SetupRow {
                def: *d,
                at: SIZES.map(|vb| match sel.get(&d.variant(vb)) {
                    None => Slot::Absent,
                    Some(c) => setup_stats(c).map_or_else(Slot::Missing, Slot::Ok),
                }),
            })
            .collect(),
    }
}

/// The columns an expected setup variant lacks.
pub fn setup_incomplete(m: &SetupModel) -> Vec<(String, &'static str)> {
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

/// The plain text of a Table V field at a size: `TOTAL`, `SD`, `HINT` (percent).
pub fn t5_field(r: &SetupRow, size: usize, field: &str) -> Option<String> {
    let s = r.at[size].ok()?;
    Some(match field {
        "TOTAL" => format!("{:.1}", s.total),
        "SD" => format!("{:.1}", s.sd),
        "HINT" => format!("{:.1}", s.hint_share),
        _ => return None,
    })
}

/// The phases of the four LanePIR setups of Table V: `(ID, recipe, size index)`.
pub const PHASE_ROWS: [(&str, &str, usize); 4] = [
    ("S-256", "LANE-S", 0),
    ("F-256", "LANE-F", 0),
    ("S-1K", "LANE-S", 1),
    ("F-1K", "LANE-F", 1),
];

/// The plain text of a phase: `SEARCH`, `PLACE`, `SOLVE`, `HINT`, `OTHER`.
pub fn phase_field(s: &SetupStats, field: &str) -> Option<String> {
    let x = match field {
        "SEARCH" => s.search,
        "PLACE" => s.place,
        "SOLVE" => s.solve,
        "HINT" => s.hint,
        "OTHER" => s.other,
        _ => return None,
    };
    Some(format!("{x:.2}"))
}

/// `% BEGIN tab:eval-setup` and `% BEGIN tab:eval-phases`: the bodies of Table V.
pub fn t5_tex(m: &SetupModel) -> String {
    let order: Vec<usize> = (0..ROWS.len()).collect();
    let mut out = String::from("% BEGIN tab:eval-setup\n");
    blocks(&mut out, 5, false, &order, |out, pos, block| {
        let r = &m.rows[block[pos]];
        let (Some(a), Some(b)) = (r.at[0].ok(), r.at[1].ok()) else {
            let why = if matches!(r.at[0], Slot::Missing(_)) || matches!(r.at[1], Slot::Missing(_))
            {
                "incomplete"
            } else {
                NOT_RUN
            };
            unavailable(out, r.def.label, 5, why);
            return;
        };
        let half =
            |s: &SetupStats| format!("${:.1}\\pm{:.1}$ & ${:.1}\\%$", s.total, s.sd, s.hint_share);
        out.push_str(&format!(
            "{} & {} & {} \\\\\n",
            r.def.label,
            half(a),
            half(b)
        ));
    });
    out.push_str("% END tab:eval-setup\n% BEGIN tab:eval-phases\n");
    for (_, id, size) in PHASE_ROWS {
        let r = m.row(id);
        let kind = if ROWS.iter().any(|d| d.id == id && d.shape == Shape::Square) {
            "\\mbox{\\lanepir-S}"
        } else {
            "\\mbox{\\lanepir-F}"
        };
        let vb = if size == 0 { "$256$\\,B" } else { "$1024$\\,B" };
        let label = format!("{kind}, {vb}");
        match r.and_then(|r| r.at[size].ok()) {
            Some(s) => out.push_str(&format!(
                "{label} & ${:.2}$ & ${:.2}$ & ${:.2}$ & ${:.2}$ & ${:.2}$ \\\\\n",
                s.search, s.place, s.solve, s.hint, s.other
            )),
            None => unavailable(&mut out, &label, 6, NOT_RUN),
        }
    }
    out.push_str("% END tab:eval-phases\n");
    out
}

/// The caption fact of Table II: the client map of KPIR^index, kB.
pub fn map_kb(m: &Model) -> Option<f64> {
    m.v("INDEX-S", 0).map(|v| v.map_kb)
}

/// Plain-digit rows of Tables II and III for `summary.md`.
pub fn markdown(m: &Model) -> String {
    let mut out = String::from(
        "| Row | Variant | q, a | e | work (M) | query (kB) | answer (kB) | hint (MB) | 256 B (ms) | 1024 B (ms) |\n\
         |---|---|---|---|---|---|---|---|---|---|\n",
    );
    for i in ORDER_II {
        let r = &m.rows[i];
        let f = |k: &str| t2_field(r, k).unwrap_or_else(|| "n/a".to_string());
        let status = match (&r.at[0], &r.at[1]) {
            (Slot::Ok(_), Slot::Ok(_)) => String::new(),
            (Slot::Missing(c), _) | (_, Slot::Missing(c)) => format!(" (incomplete: `{c}`)"),
            _ => " (not run)".to_string(),
        };
        out.push_str(&format!(
            "| `{}`{status} | `{}` | {}, {} | {} | {} | {} | {} | {} | {} | {} |\n",
            r.def.id,
            r.def.variant(256),
            f("Q"),
            f("A"),
            f("E"),
            f("WORK"),
            f("QRY"),
            f("ANS"),
            f("HINT"),
            f("T256"),
            f("T1K")
        ));
    }
    out
}

/// Plain-digit rows of Table V for `summary.md`.
pub fn setup_markdown(m: &SetupModel) -> String {
    let mut out = String::from(
        "| Row | 256 B total (s) | hint | 1024 B total (s) | hint |\n|---|---|---|---|---|\n",
    );
    for r in &m.rows {
        let c = |i: usize| match &r.at[i] {
            Slot::Ok(s) => (
                format!("{:.1} ± {:.1}", s.total, s.sd),
                format!("{:.1} %", s.hint_share),
            ),
            Slot::Missing(col) => (format!("incomplete: `{col}`"), String::new()),
            Slot::Absent => ("not run".to_string(), String::new()),
        };
        let (a, b) = (c(0), c(1));
        out.push_str(&format!(
            "| `{}` | {} | {} | {} | {} |\n",
            r.def.id, a.0, a.1, b.0, b.1
        ));
    }
    out
}

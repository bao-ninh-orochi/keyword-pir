//! Cell text, the per-row field lookups and the LaTeX bodies of Tables II, III and IV.

use super::super::print;
use super::*;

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

pub(super) const NOT_RUN: &str = "not run";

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

pub(super) fn unavailable(out: &mut String, label: &str, cols: usize, why: &str) {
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
pub(super) fn blocks(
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

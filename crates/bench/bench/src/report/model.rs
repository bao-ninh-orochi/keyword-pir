//! Tables II and III as data: which recipe fills which row, the values after the
//! Table III rule, the bold-best computation and the LaTeX body.
//!
//! Row labels use the paper's macros and are a static table keyed by recipe, not
//! derived from titles. Bold marks, per shape block and numeric column, every
//! row whose *printed* string equals the printed minimum (ties are all bold:
//! `0.94` twice, `0` three times). Rows taken from the authors' code take part.

use super::BaselineMode;
use super::drift::{self, DriftStatus, DriftTable, External, Pair, Vals};
use super::print;
use super::select::{Cell, Selection};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Fmt {
    Cells,
    Size,
    Time,
    Map,
    Expansion,
}

fn plain(f: Fmt, x: f64) -> String {
    match f {
        Fmt::Cells => print::cells_m(x),
        Fmt::Size => print::size(x),
        Fmt::Time => print::time_ms(x),
        Fmt::Map => print::map_kb(x),
        Fmt::Expansion => print::expansion(x),
    }
}

fn texfmt(f: Fmt, x: f64) -> String {
    match f {
        Fmt::Size => print::size_tex(x),
        other => plain(other, x),
    }
}

/// For one numeric column of a block: the bold flag of each row.
fn bold_flags(f: Fmt, col: &[Option<f64>]) -> Vec<bool> {
    let min = col.iter().flatten().copied().fold(f64::INFINITY, f64::min);
    if !min.is_finite() {
        return vec![false; col.len()];
    }
    let target = plain(f, min);
    col.iter()
        .map(|v| v.is_some_and(|x| plain(f, x) == target))
        .collect()
}

/// Shape of a block of rows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    /// SimplePIR, `n = 1275`.
    Square,
    /// FrodoPIR, `n = 1566`.
    Tall,
}

// ---------------------------------------------------------------------------
// Table II
// ---------------------------------------------------------------------------

/// Where a Table II row comes from.
#[derive(Clone, Copy, Debug)]
pub struct T2Def {
    /// ID prefix (`T2-S-GEN`).
    pub prefix: &'static str,
    /// Shape block.
    pub shape: Shape,
    /// Variant id, with the comma.
    pub variant: &'static str,
    /// Row label in the paper's macros.
    pub label: &'static str,
}

/// The eight rows of Table II.
#[rustfmt::skip]
pub const T2_ROWS: [T2Def; 8] = [
    T2Def { prefix: "T2-S-GEN", shape: Shape::Square, variant: "kpir-kvs-s@256,d3", label: "\\kpirkvs, $\\Sigma_{\\mathsf{gen}}$" },
    T2Def { prefix: "T2-S-PART", shape: Shape::Square, variant: "ibff-s@256,d3", label: "\\ibff-S, $\\Sigma_{\\mathsf{part}}$" },
    T2Def { prefix: "T2-S-LANE", shape: Shape::Square, variant: "lanepir-s@256", label: "\\lanepir-S, $\\Sigma_{\\mathsf{lane}}$" },
    T2Def { prefix: "T2-F-GEN", shape: Shape::Tall, variant: "kpir-kvs-f@256,d3", label: "\\kpirkvs, $\\Sigma_{\\mathsf{gen}}$" },
    T2Def { prefix: "T2-F-PART", shape: Shape::Tall, variant: "ibff-f@256,d3", label: "\\ibff-F, $\\Sigma_{\\mathsf{part}}$" },
    T2Def { prefix: "T2-F-HOM", shape: Shape::Tall, variant: "ibff-hom-f@256,d3", label: "$\\Sigma_{\\mathsf{hom}}$, $d$ hints" },
    T2Def { prefix: "T2-F-CHL", shape: Shape::Tall, variant: "chalamet-layout-f@256", label: "\\chalamet layout, one hint" },
    T2Def { prefix: "T2-F-LANE", shape: Shape::Tall, variant: "lanepir-f@256", label: "\\lanepir-F, $\\Sigma_{\\mathsf{lane}}$" },
];

/// The values of a Table II row.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct T2Vals {
    /// Server work in multiples of N cells.
    pub work: f64,
    /// Index queries.
    pub q: u64,
    /// Answers.
    pub a: u64,
    /// Cells Answer runs on per keyword query, millions.
    pub cells_m: f64,
    /// Query, kB.
    pub qry_kb: f64,
    /// Answer, kB.
    pub ans_kb: f64,
    /// Hint, MB.
    pub hint_mb: f64,
    /// Time, ms.
    pub time_ms: f64,
    /// Aggregation alone, ns (hom only).
    pub agg_ns: Option<f64>,
}

/// One row of Table II.
#[derive(Clone, Debug)]
pub struct T2Row {
    /// Definition.
    pub def: T2Def,
    /// Values; `None` if the row was not run.
    pub vals: Option<T2Vals>,
}

/// Table II.
#[derive(Clone, Debug, Default)]
pub struct T2Model {
    /// The eight rows.
    pub rows: Vec<T2Row>,
}

impl T2Model {
    /// The row with an ID prefix.
    pub fn row(&self, prefix: &str) -> Option<&T2Vals> {
        self.rows
            .iter()
            .find(|r| r.def.prefix == prefix)
            .and_then(|r| r.vals.as_ref())
    }
}

fn t2_vals(c: &Cell) -> Option<T2Vals> {
    Some(T2Vals {
        work: c.f("work_factor")?,
        q: c.u("num_queries")?,
        a: c.u("num_answers")?,
        cells_m: c.f("cells_touched")? / 1e6,
        qry_kb: c.f("query_bytes")? / 1e3,
        ans_kb: c.f("answer_bytes")? / 1e3,
        hint_mb: c.f("hint_bytes")? / 1e6,
        time_ms: c.f("answer_mean_ns")? / 1e6,
        agg_ns: c.f("agg_mean_ns"),
    })
}

/// Build Table II from a selection.
pub fn build_t2(sel: &Selection) -> T2Model {
    T2Model {
        rows: T2_ROWS
            .iter()
            .map(|d| T2Row {
                def: *d,
                vals: sel.get(d.variant).and_then(t2_vals),
            })
            .collect(),
    }
}

/// The printed strings (plain) of a Table II field: `WORK`, `Q`, `A`, `CELLS`,
/// `QRY`, `ANS`, `HINT`, `TIME`.
pub fn t2_field(v: &T2Vals, field: &str) -> Option<String> {
    Some(match field {
        "WORK" => print::int(v.work),
        "Q" => v.q.to_string(),
        "A" => v.a.to_string(),
        "CELLS" => print::cells_m(v.cells_m),
        "QRY" => print::size(v.qry_kb),
        "ANS" => print::size(v.ans_kb),
        "HINT" => print::size(v.hint_mb),
        "TIME" => print::time_ms(v.time_ms),
        _ => return None,
    })
}

fn t2_columns(rows: &[&T2Row]) -> Vec<(Fmt, Vec<Option<f64>>)> {
    let col = |g: fn(&T2Vals) -> f64| -> Vec<Option<f64>> {
        rows.iter().map(|r| r.vals.as_ref().map(g)).collect()
    };
    vec![
        (Fmt::Cells, col(|v| v.cells_m)),
        (Fmt::Size, col(|v| v.qry_kb)),
        (Fmt::Size, col(|v| v.ans_kb)),
        (Fmt::Size, col(|v| v.hint_mb)),
        (Fmt::Time, col(|v| v.time_ms)),
    ]
}

/// The LaTeX body of Table II (group headings and rows, no rules at the ends).
pub fn t2_tex(m: &T2Model) -> String {
    let mut out = String::from("% BEGIN tab:steps\n");
    for (shape, heading) in [
        (Shape::Square, "Square shape (\\simplepir), $n=1275$"),
        (Shape::Tall, "Tall shape (\\frodo), $n=1566$"),
    ] {
        if shape == Shape::Tall {
            out.push_str("\\midrule\n");
        }
        out.push_str(&format!(
            "\\multicolumn{{7}}{{@{{}}l}}{{\\textit{{{heading}}}}}\\\\\n"
        ));
        let rows: Vec<&T2Row> = m.rows.iter().filter(|r| r.def.shape == shape).collect();
        let cols = t2_columns(&rows);
        let bold: Vec<Vec<bool>> = cols.iter().map(|(f, c)| bold_flags(*f, c)).collect();
        for (i, r) in rows.iter().enumerate() {
            let Some(v) = &r.vals else {
                out.push_str(&format!(
                    "{} & \\multicolumn{{6}}{{c}}{{not run}} \\\\\n",
                    r.def.label
                ));
                continue;
            };
            let wqa = format!("${}{{\\cdot}}{}{{\\cdot}}{}$", print::int(v.work), v.q, v.a);
            let mut cells = vec![wqa];
            for (k, (f, c)) in cols.iter().enumerate() {
                let x = c[i].unwrap_or(f64::NAN);
                let s = texfmt(*f, x);
                let mut cell = print::math(&s, bold[k][i]);
                // The hom time is measured directly (N10); the dagger points to the footnote.
                if r.def.prefix == "T2-F-HOM" && k == 4 {
                    cell = if bold[k][i] {
                        format!("$\\mathbf{{{s}}}^{{\\dagger}}$")
                    } else {
                        format!("${s}^{{\\dagger}}$")
                    };
                }
                cells.push(cell);
            }
            out.push_str(&format!("{} & {} \\\\\n", r.def.label, cells.join(" & ")));
        }
    }
    out.push_str("% END tab:steps\n");
    // The footnote of the hom row: measured directly, Sigma_part beside it.
    if let (Some(hom), Some(part)) = (m.row("T2-F-HOM"), m.row("T2-F-PART")) {
        out.push_str("% BEGIN tab:steps-notes\n");
        let agg = hom.agg_ns.map_or_else(String::new, |a| {
            format!(
                ", of which $\\Agg$ alone takes ${:.2}$\\,\\textmu s",
                a / 1e3
            )
        });
        out.push_str(&format!(
            "$^{{\\dagger}}$Measured: $d$ partial answers plus $\\Agg$, ${}$\\,ms against ${}$\\,ms for the \
             $\\Sigma_{{\\mathsf{{part}}}}$ row{agg}.\n",
            print::time_ms(hom.time_ms),
            print::time_ms(part.time_ms)
        ));
        out.push_str("% END tab:steps-notes\n");
    }
    out
}

// ---------------------------------------------------------------------------
// Table III
// ---------------------------------------------------------------------------

/// Where a Table III row comes from.
#[derive(Clone, Copy, Debug)]
pub struct T3Def {
    /// ID prefix (`T3-LANE-S`).
    pub prefix: &'static str,
    /// Shape block.
    pub shape: Shape,
    /// Base recipe.
    pub recipe: &'static str,
    /// Row label in the paper's macros.
    pub label: &'static str,
    /// The drift pair, if the row has an external twin.
    pub pair: Option<Pair>,
}

const fn pair(i: usize) -> Option<Pair> {
    Some(drift::PAIRS[i])
}

/// The six rows of Table III.
#[rustfmt::skip]
pub const T3_ROWS: [T3Def; 6] = [
    T3Def { prefix: "T3-KPI-S", shape: Shape::Square, recipe: "kpir-index-s", label: "\\kpirindex", pair: pair(0) },
    T3Def { prefix: "T3-RISE-S", shape: Shape::Square, recipe: "risepir-s", label: "\\risepir-S", pair: pair(1) },
    T3Def { prefix: "T3-LANE-S", shape: Shape::Square, recipe: "lanepir-s", label: "\\lanepir-S", pair: None },
    T3Def { prefix: "T3-CHAL-F", shape: Shape::Tall, recipe: "chalamet-f", label: "\\chalamet", pair: pair(3) },
    T3Def { prefix: "T3-RISE-F", shape: Shape::Tall, recipe: "risepir-f", label: "\\risepir-F", pair: pair(2) },
    T3Def { prefix: "T3-LANE-F", shape: Shape::Tall, recipe: "lanepir-f", label: "\\lanepir-F", pair: None },
];

/// Which numbers a Table III row prints.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RowSource {
    /// Our native run.
    Native,
    /// Native, but it differs from the authors' code by 5 to 10 percent (footnote).
    NativeWarn(String),
    /// The authors' code (dagger): the pair failed the drift check, or the native
    /// row was cut, or `--baselines external` was asked for.
    Authors,
    /// Neither exists.
    Missing,
}

/// A Table III row.
#[derive(Clone, Debug)]
pub struct T3Row {
    /// Definition.
    pub def: T3Def,
    /// What was printed.
    pub source: RowSource,
    /// Values at 256 B (sizes, map, e, `time_ms`) and the 1 kB time.
    pub at256: Vals,
    /// The 1 kB time, ms.
    pub t1k: Option<f64>,
}

/// Table III.
#[derive(Clone, Debug, Default)]
pub struct T3Model {
    /// The six rows.
    pub rows: Vec<T3Row>,
}

impl T3Model {
    /// The row with an ID prefix.
    pub fn row(&self, prefix: &str) -> Option<&T3Row> {
        self.rows.iter().find(|r| r.def.prefix == prefix)
    }

    /// The 256 B values of a row, if it has any.
    pub fn v(&self, prefix: &str) -> Option<&Vals> {
        let r = self.row(prefix)?;
        (r.source != RowSource::Missing).then_some(&r.at256)
    }
}

fn overlay(ext: Vals, nat: Vals) -> Vals {
    Vals {
        time_ms: ext.time_ms.or(nat.time_ms),
        qry_kb: ext.qry_kb.or(nat.qry_kb),
        ans_kb: ext.ans_kb.or(nat.ans_kb),
        hint_mb: ext.hint_mb.or(nat.hint_mb),
        map_kb: ext.map_kb.or(nat.map_kb),
        e: ext.e.or(nat.e),
    }
}

/// Build Table III with the rule of [`drift`] (module docs): `Both` prints native
/// unless the pair FAILs (authors' code, dagger) or the native row is missing;
/// `External` prints the authors' code for every pair row that has one; `Native`
/// prints native only.
pub fn build_t3(
    sel: &Selection,
    ext: &External,
    drift: &DriftTable,
    mode: BaselineMode,
) -> T3Model {
    let mut rows = Vec::new();
    for def in T3_ROWS {
        let nat256 = drift::native_vals(sel, def.recipe, 256);
        let nat1k = drift::native_vals(sel, def.recipe, 1024);
        let ext256 = def.pair.and_then(|p| ext.vals(p.ext, 256));
        let ext1k = def.pair.and_then(|p| ext.vals(p.ext, 1024));
        let native_ok = nat256.is_some();
        let verdict = def.pair.and_then(|p| drift.pair_status(p.id));
        let use_ext = match mode {
            BaselineMode::Native => false,
            BaselineMode::External => ext256.is_some(),
            BaselineMode::Both => {
                ext256.is_some() && (!native_ok || verdict == Some(DriftStatus::Fail))
            }
        };
        let (source, at256, t1k) = if use_ext {
            let e256 = ext256.unwrap_or_default();
            let at = overlay(e256, nat256.unwrap_or_default());
            let t1k = ext1k
                .and_then(|v| v.time_ms)
                .or(nat1k.and_then(|v| v.time_ms));
            (RowSource::Authors, at, t1k)
        } else if let Some(n) = nat256 {
            let warn = mode == BaselineMode::Both && verdict == Some(DriftStatus::Warn);
            let src = if let (true, Some(p)) = (warn, def.pair) {
                RowSource::NativeWarn(drift.time_note(p.id))
            } else {
                RowSource::Native
            };
            (src, n, nat1k.and_then(|v| v.time_ms))
        } else {
            (RowSource::Missing, Vals::default(), None)
        };
        rows.push(T3Row {
            def,
            source,
            at256,
            t1k,
        });
    }
    T3Model { rows }
}

/// The printed strings (plain) of a Table III field: `QRY`, `ANS`, `HINT`, `MAP`,
/// `E`, `T256`, `T1K`.
pub fn t3_field(r: &T3Row, field: &str) -> Option<String> {
    if r.source == RowSource::Missing {
        return None;
    }
    let v = &r.at256;
    Some(match field {
        "QRY" => print::size(v.qry_kb?),
        "ANS" => print::size(v.ans_kb?),
        "HINT" => print::size(v.hint_mb?),
        "MAP" => print::map_kb(v.map_kb.unwrap_or(0.0)),
        "E" => print::expansion(v.e?),
        "T256" => print::time_ms(v.time_ms?),
        "T1K" => print::time_ms(r.t1k?),
        _ => return None,
    })
}

fn t3_columns(rows: &[&T3Row]) -> Vec<(Fmt, Vec<Option<f64>>)> {
    let col = |g: &dyn Fn(&T3Row) -> Option<f64>| -> Vec<Option<f64>> {
        rows.iter()
            .map(|r| {
                if r.source == RowSource::Missing {
                    None
                } else {
                    g(r)
                }
            })
            .collect()
    };
    vec![
        (Fmt::Size, col(&|r| r.at256.qry_kb)),
        (Fmt::Size, col(&|r| r.at256.ans_kb)),
        (Fmt::Size, col(&|r| r.at256.hint_mb)),
        (Fmt::Map, col(&|r| Some(r.at256.map_kb.unwrap_or(0.0)))),
        (Fmt::Expansion, col(&|r| r.at256.e)),
        (Fmt::Time, col(&|r| r.at256.time_ms)),
        (Fmt::Time, col(&|r| r.t1k)),
    ]
}

/// The LaTeX body of Table III.
pub fn t3_tex(m: &T3Model) -> String {
    let mut out = String::from("% BEGIN tab:sota\n");
    let mut notes: Vec<String> = Vec::new();
    for (shape, heading) in [
        (Shape::Square, "Square shape (\\simplepir), $n=1275$"),
        (Shape::Tall, "Tall shape (\\frodo), $n=1566$"),
    ] {
        if shape == Shape::Tall {
            out.push_str("\\midrule\n");
        }
        out.push_str(&format!(
            "\\multicolumn{{8}}{{@{{}}l}}{{\\textit{{{heading}}}}}\\\\\n"
        ));
        let rows: Vec<&T3Row> = m.rows.iter().filter(|r| r.def.shape == shape).collect();
        let cols = t3_columns(&rows);
        let bold: Vec<Vec<bool>> = cols.iter().map(|(f, c)| bold_flags(*f, c)).collect();
        for (i, r) in rows.iter().enumerate() {
            let mark = match &r.source {
                RowSource::Authors => "$^{\\dagger}$",
                RowSource::NativeWarn(_) => "$^{\\ddagger}$",
                _ => "",
            };
            if r.source == RowSource::Missing {
                out.push_str(&format!(
                    "{} & \\multicolumn{{7}}{{c}}{{not run}} \\\\\n",
                    r.def.label
                ));
                continue;
            }
            if let RowSource::NativeWarn(note) = &r.source {
                notes.push(format!(
                    "$^{{\\ddagger}}$Native {}; it differs from the authors' code by {note}.",
                    r.def.label
                ));
            }
            if r.source == RowSource::Authors {
                notes.push(format!(
                    "$^{{\\dagger}}$Authors' code for {}, measured in the same session; the native row is in the artifact.",
                    r.def.label
                ));
            }
            let mut cells = Vec::new();
            for (k, (f, c)) in cols.iter().enumerate() {
                cells.push(match c[i] {
                    Some(x) => print::math(&texfmt(*f, x), bold[k][i]),
                    None => "---".to_string(),
                });
            }
            out.push_str(&format!(
                "{}{} & {} \\\\\n",
                r.def.label,
                mark,
                cells.join(" & ")
            ));
        }
    }
    out.push_str("% END tab:sota\n");
    notes.sort();
    notes.dedup();
    if !notes.is_empty() {
        out.push_str("% BEGIN tab:sota-notes\n");
        for n in &notes {
            out.push_str(n);
            out.push('\n');
        }
        out.push_str("% END tab:sota-notes\n");
    }
    out
}

/// Plain-digit rows of Table II for `summary.md`.
pub fn t2_markdown(m: &T2Model) -> String {
    let mut out = String::from(
        "| Row | Variant | work.q.a | cells (M) | query (kB) | answer (kB) | hint (MB) | time (ms) |\n\
         |---|---|---|---|---|---|---|---:|\n",
    );
    for r in &m.rows {
        match &r.vals {
            Some(v) => out.push_str(&format!(
                "| `{}` | `{}` | {}.{}.{} | {} | {} | {} | {} | {} |\n",
                r.def.prefix,
                r.def.variant,
                print::int(v.work),
                v.q,
                v.a,
                print::cells_m(v.cells_m),
                print::size(v.qry_kb),
                print::size(v.ans_kb),
                print::size(v.hint_mb),
                print::time_ms(v.time_ms)
            )),
            None => out.push_str(&format!(
                "| `{}` | `{}` | not run | | | | | |\n",
                r.def.prefix, r.def.variant
            )),
        }
    }
    out
}

/// Plain-digit rows of Table III for `summary.md`.
pub fn t3_markdown(m: &T3Model) -> String {
    let mut out = String::from(
        "| Row | Source | query (kB) | answer (kB) | hint (MB) | map (kB) | e | 256 B (ms) | 1 kB (ms) |\n\
         |---|---|---|---|---|---|---|---|---|\n",
    );
    for r in &m.rows {
        let src = match &r.source {
            RowSource::Native => "native".to_string(),
            RowSource::NativeWarn(n) => format!("native (differs from the authors' code: {n})"),
            RowSource::Authors => "authors' code".to_string(),
            RowSource::Missing => "not run".to_string(),
        };
        if r.source == RowSource::Missing {
            out.push_str(&format!("| `{}` | {} | | | | | | | |\n", r.def.prefix, src));
            continue;
        }
        let f = |k: &str| t3_field(r, k).unwrap_or_else(|| "n/a".to_string());
        out.push_str(&format!(
            "| `{}` | {} | {} | {} | {} | {} | {} | {} | {} |\n",
            r.def.prefix,
            src,
            f("QRY"),
            f("ANS"),
            f("HINT"),
            f("MAP"),
            f("E"),
            f("T256"),
            f("T1K")
        ));
    }
    out
}

//! Table V: the setup statistics, their model and its LaTeX body.

use super::super::select::{Cell, Selection};
use super::tex::{NOT_RUN, blocks, unavailable};
use super::*;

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

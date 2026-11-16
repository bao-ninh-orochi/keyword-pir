//! The Markdown renderings and the est-map column of kB.

use super::*;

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

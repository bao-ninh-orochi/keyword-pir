//! The paper's print rules (design 09 section 8, decision D40).
//!
//! Every function is a pure formatter over a value already converted to the unit
//! it prints in (kB, MB, ms). The rules:
//!
//! - **sizes** (kB, MB): under 10, two decimals; 10 to under 1000, one decimal;
//!   1000 and over, an integer, with a thin space in LaTeX (`13\,566`);
//! - **time (ms)**: one decimal at every magnitude (`148.8`, `253.9`, `583.4`);
//! - **map (kB)**: an integer (`311`), `0` printed bold by the table renderer;
//! - **cells**: millions with two decimals; **expansion**: three decimals;
//! - **multipliers**: under 10 one decimal, else an integer; **percent**: integer;
//! - **setup**: `about N s` below 120 s, else integer minutes;
//! - **delta bounds**: `2^{ceil(log2)}`.
//!
//! The rules shared with the bench (`size`, `time_ms`, ...) are those of `crate::fmt`, re-exported here; the
//! report-only helpers (ranges, ratios, percentages) are defined below. The `*_tex` variants and [`thin_int`] write the thin space as `\,`; the plain
//! variants are for `summary.md`, `est-map.md` and the prose audit.

pub use crate::fmt::{
    cells_m, delta_bound, expansion, map_kb, multiplier, setup_time, size, size_tex, time_ms,
};

/// The dash of a printed range (`2.94–4.11`).
pub const EN_DASH: char = '\u{2013}';

/// Expansion in prose that prints two decimals (`1.13`).
pub fn expansion2(x: f64) -> String {
    format!("{x:.2}")
}

/// A count or any integer-valued quantity.
pub fn int(x: f64) -> String {
    format!("{x:.0}")
}

/// A ratio with two decimals and no trailing `.00` (`1.74`, `3`).
pub fn ratio2(x: f64) -> String {
    let s = format!("{x:.2}");
    match s.strip_suffix(".00") {
        Some(t) => t.to_string(),
        None => s,
    }
}

/// A percentage as an integer.
pub fn percent(x: f64) -> String {
    format!("{x:.0}")
}

/// A reduction `1 - r` as an integer percentage.
pub fn percent_less(ratio: f64) -> String {
    percent(100.0 * (1.0 - ratio))
}

/// A range of setup times: seconds as `about a–b s` when both are under 120 s,
/// else minutes with one decimal (so `4.0–4.2 min`, never `4–4 min`).
pub fn setup_time_range(lo: f64, hi: f64) -> String {
    if hi < 120.0 {
        format!("about {lo:.0}{EN_DASH}{hi:.0} s")
    } else if lo < 120.0 {
        format!("about {lo:.0} s{EN_DASH}{:.1} min", hi / 60.0)
    } else {
        format!("{:.1}{EN_DASH}{:.1} min", lo / 60.0, hi / 60.0)
    }
}

/// An integer with a thin space between thousands (`252\,526`).
pub fn thin_int(n: u64) -> String {
    group_thousands(&n.to_string())
}

/// `a–b`, or just `a` when both ends print the same.
pub fn range(lo: &str, hi: &str) -> String {
    if lo == hi {
        lo.to_string()
    } else {
        format!("{lo}{EN_DASH}{hi}")
    }
}

/// Insert `\,` between the thousands of a plain integer; anything else is returned
/// unchanged (so `1.47` and `61.3` are not touched).
pub fn group_thousands(s: &str) -> String {
    let (sign, digits) = match s.strip_prefix('-') {
        Some(d) => ("-", d),
        None => ("", s),
    };
    if digits.len() < 4 || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return s.to_string();
    }
    let mut out = String::from(sign);
    let n = digits.len();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (n - i) % 3 == 0 {
            out.push_str("\\,");
        }
        out.push(c);
    }
    out
}

/// Wrap a printed number in math mode, bold when `bold`.
pub fn math(s: &str, bold: bool) -> String {
    if bold {
        format!("$\\mathbf{{{s}}}$")
    } else {
        format!("${s}$")
    }
}

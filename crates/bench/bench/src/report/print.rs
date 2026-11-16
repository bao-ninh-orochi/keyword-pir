//! The paper's print rules (`docs/paper-numbers.md`, decision D40).
//!
//! Every function is a pure formatter over a value already converted to the unit
//! it prints in (kB, MB, ms). The rules:
//!
//! - **sizes** (kB, MB, work in millions): under 10, two decimals; 10 to under
//!   1000, one decimal; 1000 and over, an integer, with a thin space in LaTeX
//!   (`13\,566`); the tier is taken on the rounded value;
//! - **time (ms)** and **setup (s)**: one decimal at every magnitude (`134.2`, `462.8`);
//! - **expansion**: three decimals (two in prose that prints two);
//! - **ratios**: two decimals (`2.98`, `3.00`); **multipliers**: under 10 one
//!   decimal, else an integer; **percent**: one decimal in prose that prints one
//!   (`14.2`), else an integer.
//!
//! The rules shared with the bench (`size`, `time_ms`, ...) are those of `crate::fmt`, re-exported here; the
//! report-only helpers (ranges, ratios, percentages) are defined below. The `*_tex` variants write the thin
//! space as `\,`; the plain variants are for `summary.md`, `est-map.md` and the prose audit.

pub use crate::fmt::{
    expansion, map_kb, multiplier, percent_reduction, setup_time, size, size_tex, thin,
    thin as group_thousands, time_ms,
};

/// The dash of a printed range (`2.94–4.11`).
pub const EN_DASH: char = '\u{2013}';

/// Expansion in prose that prints two decimals (`1.13`).
#[must_use]
pub fn expansion2(x: f64) -> String {
    format!("{x:.2}")
}

/// A count or any integer-valued quantity.
#[must_use]
pub fn int(x: f64) -> String {
    format!("{x:.0}")
}

/// A ratio with two decimals (`1.74`, `3.00`).
#[must_use]
pub fn ratio2(x: f64) -> String {
    format!("{x:.2}")
}

/// A percentage with one decimal (`14.2`).
#[must_use]
pub fn percent1(x: f64) -> String {
    format!("{x:.1}")
}

/// A reduction `1 - r` as an integer percentage.
#[must_use]
pub fn percent_less(ratio: f64) -> String {
    percent_reduction(100.0 * (1.0 - ratio))
}

/// A reduction `1 - r` as a percentage with one decimal.
#[must_use]
pub fn percent_less1(ratio: f64) -> String {
    percent1(100.0 * (1.0 - ratio))
}

/// A range of setup times in seconds with one decimal (`124.0–462.8`).
#[must_use]
pub fn setup_time_range(lo: f64, hi: f64) -> String {
    range(&setup_time(lo), &setup_time(hi))
}

/// `a–b`, or just `a` when both ends print the same.
#[must_use]
pub fn range(lo: &str, hi: &str) -> String {
    if lo == hi {
        lo.to_string()
    } else {
        format!("{lo}{EN_DASH}{hi}")
    }
}

/// Wrap a printed number in math mode, bold when `bold`.
#[must_use]
pub fn math(s: &str, bold: bool) -> String {
    if bold {
        format!("$\\mathbf{{{s}}}$")
    } else {
        format!("${s}$")
    }
}

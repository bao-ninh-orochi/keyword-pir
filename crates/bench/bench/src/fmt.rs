// PORTED-FROM: LanePIR crates/lanepir-bench/src/fmt.rs @ 13b6a5a4cc3f17970893baf998638be9bd0509ad (Apache-2.0)
// Changed: the two D40 corrections (`time_ms` prints one decimal at every magnitude, `map_kb` is an integer) and the thin-space grouping of sizes of 1000 and over (`size_tex`, S4 D3); `cells_m` added; the placement-study formatters (full-lane percentages, tests, unplaced) are dropped.

//! The paper's print rules (09 section 8): how every quantity in `tables.tex` and the prose is rounded and
//! rendered. Every function is a pure, total `String`-returning formatter over an already converted `f64` or
//! count; none reads a CSV or knows a paper id. The golden tests below print the examples the paper shows today.

/// **Sizes** (kB, MB, decimal SI): below 10 two decimals, 10 to below 1000 one decimal, 1000 and over an integer.
/// `x` is already in the target unit. Plain digits, as `summary.md` prints them.
#[must_use]
pub fn size(x: f64) -> String {
    if x < 10.0 {
        format!("{x:.2}")
    } else if x < 1000.0 {
        format!("{x:.1}")
    } else {
        format!("{x:.0}")
    }
}

/// [`size`] for LaTeX: an integer of 1000 and over gets the thin space (`13\,566`).
#[must_use]
pub fn size_tex(x: f64) -> String {
    if x < 1000.0 {
        size(x)
    } else {
        thin(&format!("{x:.0}"))
    }
}

/// **Times** (ms): one decimal at every magnitude (D40: `148.8`, `253.9`, `583.4`).
#[must_use]
pub fn time_ms(x: f64) -> String {
    format!("{x:.1}")
}

/// **Client map** (kB): an integer (D40: `311`, and `0` which the report bolds).
#[must_use]
pub fn map_kb(x: f64) -> String {
    format!("{x:.0}")
}

/// **Cells** in millions: two decimals (`3.39`). `x` is already in millions.
#[must_use]
pub fn cells_m(x: f64) -> String {
    format!("{x:.2}")
}

/// **Expansion**: three decimals.
#[must_use]
pub fn expansion(x: f64) -> String {
    format!("{x:.3}")
}

/// Group a string of digits into thousands with a LaTeX thin space.
fn thin(digits: &str) -> String {
    let bytes = digits.as_bytes();
    let n = bytes.len();
    let mut out = String::with_capacity(n + n / 3 * 2);
    for (i, b) in bytes.iter().enumerate() {
        if i > 0 && (n - i) % 3 == 0 {
            out.push_str("\\,");
        }
        out.push(char::from(*b));
    }
    out
}

/// **rho**: grouped into thousands with a thin space (`15288` gives `15\,288`).
#[must_use]
pub fn rho(x: u64) -> String {
    thin(&x.to_string())
}

/// **delta bounds**: `2^{ceil(log2 delta)}` (`-290.07` prints as `2^{-290}`).
#[must_use]
pub fn delta_bound(log2_delta: f64) -> String {
    // The argument is a log2 of a probability, a small finite number: the cast cannot overflow.
    #[allow(clippy::cast_possible_truncation)]
    let k = log2_delta.ceil() as i64;
    format!("2^{{{k}}}")
}

/// **Multipliers**: below 10 one decimal, otherwise an integer; the bare numeral.
#[must_use]
pub fn multiplier(x: f64) -> String {
    if x < 10.0 {
        format!("{x:.1}")
    } else {
        format!("{x:.0}")
    }
}

/// **Percent reductions**: integers; the caller appends `%`.
#[must_use]
pub fn percent_reduction(x: f64) -> String {
    format!("{x:.0}")
}

/// **Setup**: integer minutes, or `about N s` below 120 s.
#[must_use]
pub fn setup_time(seconds: f64) -> String {
    if seconds < 120.0 {
        format!("about {seconds:.0} s")
    } else {
        format!("{:.0} min", seconds / 60.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every size cell of Tables II and III.
    #[test]
    fn size_matches_the_paper() {
        for (x, want) in [
            (196.6, "196.6"),
            (113.1, "113.1"),
            (61.1, "61.1"),
            (2.82, "2.82"),
            (0.94, "0.94"),
            (1.47, "1.47"),
            (82.7, "82.7"),
            (143.8, "143.8"),
            (4.42, "4.42"),
            (5.89, "5.89"),
            (3.76, "3.76"),
            (13_565.952, "13566"),
        ] {
            assert_eq!(size(x), want, "{x}");
        }
    }

    #[test]
    fn size_tex_groups_thousands_with_a_thin_space() {
        assert_eq!(size_tex(13_565.952), "13\\,566");
        assert_eq!(size_tex(4_521.984), "4\\,522");
        assert_eq!(size_tex(1_010.104), "1\\,010");
        assert_eq!(size_tex(61.1), "61.1");
    }

    #[test]
    fn time_has_one_decimal_at_every_magnitude() {
        for (x, want) in [
            (148.8, "148.8"),
            (253.9, "253.9"),
            (583.4, "583.4"),
            (165.0, "165.0"),
            (44.4, "44.4"),
            (1_234.56, "1234.6"),
        ] {
            assert_eq!(time_ms(x), want, "{x}");
        }
    }

    #[test]
    fn map_is_an_integer() {
        assert_eq!(map_kb(311.0), "311");
        assert_eq!(map_kb(0.0), "0");
        assert_eq!(map_kb(311.4), "311");
    }

    #[test]
    fn cells_and_expansion() {
        assert_eq!(cells_m(3.391_488), "3.39");
        assert_eq!(cells_m(1.01), "1.01");
        assert_eq!(expansion(1.009_26), "1.009");
        assert_eq!(expansion(1.38), "1.380");
    }

    #[test]
    fn rho_groups_thousands() {
        assert_eq!(rho(15_288), "15\\,288");
        assert_eq!(rho(252_526), "252\\,526");
        assert_eq!(rho(999), "999");
        assert_eq!(rho(1_000_000), "1\\,000\\,000");
    }

    #[test]
    fn derived_numbers() {
        assert_eq!(delta_bound(-290.07), "2^{-290}");
        assert_eq!(multiplier(3.2), "3.2");
        assert_eq!(multiplier(39.4), "39");
        assert_eq!(percent_reduction(14.4), "14");
        assert_eq!(setup_time(95.0), "about 95 s");
        assert_eq!(setup_time(449.0), "7 min");
    }
}

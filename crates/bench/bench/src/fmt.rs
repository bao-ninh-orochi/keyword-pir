// PORTED-FROM: LanePIR crates/lanepir-bench/src/fmt.rs @ 13b6a5a4cc3f17970893baf998638be9bd0509ad (Apache-2.0)
// Changed: the two D40 corrections (`time_ms` prints one decimal at every magnitude, `map_kb` is an integer) and the thin-space grouping of sizes of 1000 and over (`size_tex`, S4 D3); `cells_m` added (later removed with the two-table report); the placement-study formatters (full-lane percentages, tests, unplaced) are dropped.

//! The paper's print rules (`docs/paper-numbers.md`): how every quantity in `tables.tex` and the prose is rounded and
//! rendered. Every function is a pure, total `String`-returning formatter over an already converted `f64` or
//! count; none reads a CSV or knows a paper id. A tier is chosen on the *rounded* value, so a value that rounds
//! up to the next tier prints in that tier (`9.996` gives `10.0`, `999.96` gives `1000`). The golden tests below
//! print the examples the paper shows today.

/// Below this a size prints two decimals (a value that would round to `10.00` takes the next tier).
const SIZE_TIER_1: f64 = 9.995;
/// Below this a size prints one decimal.
const SIZE_TIER_2: f64 = 999.95;

/// **Sizes** (kB, MB, decimal SI): below 10 two decimals, 10 to below 1000 one decimal, 1000 and over an integer,
/// the tier taken on the rounded value. `x` is already in the target unit. Plain digits, as `summary.md` prints
/// them.
#[must_use]
pub fn size(x: f64) -> String {
    if x < SIZE_TIER_1 {
        format!("{x:.2}")
    } else if x < SIZE_TIER_2 {
        format!("{x:.1}")
    } else {
        format!("{x:.0}")
    }
}

/// [`size`] for LaTeX: an integer of 1000 and over gets the thin space (`13\,566`).
#[must_use]
pub fn size_tex(x: f64) -> String {
    if x < SIZE_TIER_2 {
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

/// **Client map** (kB): an integer (D40: `311`).
#[must_use]
pub fn map_kb(x: f64) -> String {
    format!("{x:.0}")
}

/// **Expansion**: three decimals.
#[must_use]
pub fn expansion(x: f64) -> String {
    format!("{x:.3}")
}

/// Group the digits of a plain integer into thousands with a LaTeX thin space (`15288` gives `15\,288`).
/// Anything else (`1.47`, `d=3`, an integer of three digits) is returned unchanged; a sign is kept.
#[must_use]
pub fn thin(s: &str) -> String {
    let (sign, digits) = match s.strip_prefix('-') {
        Some(d) => ("-", d),
        None => ("", s),
    };
    if digits.len() < 4 || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return s.to_string();
    }
    let n = digits.len();
    let mut out = String::with_capacity(n + n / 3 * 2 + 1);
    out.push_str(sign);
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (n - i) % 3 == 0 {
            out.push_str("\\,");
        }
        out.push(c);
    }
    out
}

/// **Multipliers**: below 10 one decimal, otherwise an integer, the tier taken on the rounded value; the bare
/// numeral.
#[must_use]
pub fn multiplier(x: f64) -> String {
    if x < 9.95 {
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

/// **Setup** seconds: one decimal at every magnitude (`124.0`, `462.8`); the caller appends the unit.
#[must_use]
pub fn setup_time(seconds: f64) -> String {
    format!("{seconds:.1}")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every size cell of the final paper's tables.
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
            (5.31, "5.31"),
            (3.39, "3.39"),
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
    fn a_tier_is_taken_on_the_rounded_value() {
        assert_eq!(size(9.994), "9.99");
        assert_eq!(size(9.996), "10.0");
        assert_eq!(size(10.0), "10.0");
        assert_eq!(size(999.94), "999.9");
        assert_eq!(size(999.96), "1000");
        assert_eq!(size_tex(999.96), "1\\,000");
        assert_eq!(size_tex(999.94), "999.9");
        assert_eq!(multiplier(9.94), "9.9");
        assert_eq!(multiplier(9.96), "10");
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
    fn expansion_has_three_decimals() {
        assert_eq!(expansion(1.009_26), "1.009");
        assert_eq!(expansion(1.38), "1.380");
    }

    #[test]
    fn thin_groups_integers_only() {
        assert_eq!(thin("15288"), "15\\,288");
        assert_eq!(thin("252526"), "252\\,526");
        assert_eq!(thin("999"), "999");
        assert_eq!(thin("1000000"), "1\\,000\\,000");
        assert_eq!(thin("-1234"), "-1\\,234");
        assert_eq!(thin("1.47"), "1.47");
        assert_eq!(thin("d=3"), "d=3");
    }

    #[test]
    fn derived_numbers() {
        assert_eq!(multiplier(3.2), "3.2");
        assert_eq!(multiplier(39.4), "39");
        assert_eq!(percent_reduction(14.4), "14");
        assert_eq!(setup_time(119.6), "119.6");
        assert_eq!(setup_time(462.84), "462.8");
    }
}

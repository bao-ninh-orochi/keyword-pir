//! The print rules of `docs/paper-numbers.md` (D40), golden-tested on every example
//! the paper prints.

use keyword_pir_bench::report::print;

#[test]
fn sizes_follow_the_three_tiers() {
    assert_eq!(print::size(3.76), "3.76");
    assert_eq!(print::size(0.92), "0.92");
    assert_eq!(print::size(61.9), "61.9");
    assert_eq!(print::size(196.6), "196.6");
    assert_eq!(print::size(1020.0), "1020");
    assert_eq!(print::size(4521.984), "4522");
    assert_eq!(print::size(61.87), "61.9"); // rounds, not truncates
    assert_eq!(print::size(10.0), "10.0");
    assert_eq!(print::size(1000.0), "1000");
}

#[test]
fn sizes_of_four_digits_take_a_thin_space_in_latex() {
    assert_eq!(print::size_tex(13565.952), "13\\,566");
    assert_eq!(print::size_tex(4521.984), "4\\,522");
    assert_eq!(print::size_tex(1010.104), "1\\,010");
    assert_eq!(print::size_tex(4194.304), "4\\,194");
    assert_eq!(print::size_tex(61.1), "61.1");
    assert_eq!(print::size_tex(999.4), "999.4");
}

#[test]
fn time_has_one_decimal_at_every_magnitude() {
    assert_eq!(print::time_ms(148.8), "148.8");
    assert_eq!(print::time_ms(253.9), "253.9");
    assert_eq!(print::time_ms(583.4), "583.4");
    assert_eq!(print::time_ms(165.0), "165.0");
    assert_eq!(print::time_ms(44.4), "44.4");
    assert_eq!(print::time_ms(99.94), "99.9");
    assert_eq!(print::time_ms(100.0), "100.0");
    assert_eq!(print::time_ms(172.1), "172.1");
}

#[test]
fn the_map_is_an_integer() {
    assert_eq!(print::map_kb(311.0), "311");
    assert_eq!(print::map_kb(0.0), "0");
    assert_eq!(print::map_kb(310.6), "311");
}

#[test]
fn expansion_and_counts() {
    assert_eq!(print::expansion(1.18), "1.180");
    assert_eq!(print::expansion(1.0486), "1.049");
    assert_eq!(print::expansion2(1.130_496), "1.13");
    assert_eq!(print::int(2.999_9), "3");
}

#[test]
fn a_tier_is_taken_on_the_rounded_value() {
    // The value that rounds to the next tier prints in it, so the integer form and the thin space are kept.
    assert_eq!(print::size(9.996), "10.0");
    assert_eq!(print::size(9.994), "9.99");
    assert_eq!(print::size(999.96), "1000");
    assert_eq!(print::size(999.94), "999.9");
    assert_eq!(print::size_tex(999.96), "1\\,000");
    assert_eq!(print::multiplier(9.96), "10");
    assert_eq!(print::multiplier(9.94), "9.9");
}

#[test]
fn multipliers_percentages_and_ratios() {
    assert_eq!(print::multiplier(4.477), "4.5");
    assert_eq!(print::multiplier(3.2), "3.2");
    assert_eq!(print::multiplier(39.4), "39");
    assert_eq!(print::percent_less(0.7016), "30");
    assert_eq!(print::percent_less1(40.6 / 47.3), "14.2");
    assert_eq!(print::percent1(12.46), "12.5");
    assert_eq!(print::ratio2(1.738), "1.74");
    assert_eq!(print::ratio2(3.0), "3.00");
    assert_eq!(print::range("2.94", "4.11"), "2.94\u{2013}4.11");
    assert_eq!(print::range("1.5", "1.5"), "1.5");
}

#[test]
fn setup_times_have_one_decimal_at_every_magnitude() {
    assert_eq!(print::setup_time(119.6), "119.6");
    assert_eq!(print::setup_time(149.0), "149.0");
    assert_eq!(print::setup_time(462.84), "462.8");
    assert_eq!(print::setup_time_range(124.0, 462.8), "124.0\u{2013}462.8");
    assert_eq!(print::setup_time_range(30.0, 30.04), "30.0");
}

#[test]
fn thin_integers_and_math() {
    assert_eq!(print::group_thousands("1.47"), "1.47");
    assert_eq!(print::group_thousands("13566"), "13\\,566");
    assert_eq!(print::group_thousands("252526"), "252\\,526");
    assert_eq!(print::group_thousands("999"), "999");
    assert_eq!(print::group_thousands("-1234"), "-1\\,234");
    assert_eq!(print::math("1.01", true), "$\\mathbf{1.01}$");
    assert_eq!(print::math("1.01", false), "$1.01$");
}

//! The print rules of design 09 section 8 (D40), golden-tested on every example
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
fn cells_expansion_and_counts() {
    assert_eq!(print::cells_m(3.391_488), "3.39");
    assert_eq!(print::cells_m(1.130_496), "1.13");
    assert_eq!(print::cells_m(1.008_612), "1.01");
    assert_eq!(print::expansion(1.18), "1.180");
    assert_eq!(print::expansion(1.0486), "1.049");
    assert_eq!(print::expansion2(1.130_496), "1.13");
    assert_eq!(print::int(2.999_9), "3");
}

#[test]
fn multipliers_percentages_and_ratios() {
    assert_eq!(print::multiplier(4.477), "4.5");
    assert_eq!(print::multiplier(3.2), "3.2");
    assert_eq!(print::multiplier(39.4), "39");
    assert_eq!(print::percent_less(0.7016), "30");
    assert_eq!(print::percent_less(42.9 / 49.9), "14");
    assert_eq!(print::ratio2(1.738), "1.74");
    assert_eq!(print::ratio2(3.0), "3");
    assert_eq!(print::range("2.94", "4.11"), "2.94\u{2013}4.11");
    assert_eq!(print::range("1.5", "1.5"), "1.5");
}

#[test]
fn setup_times() {
    assert_eq!(print::setup_time(119.0), "about 119 s");
    assert_eq!(print::setup_time(120.0), "2 min");
    assert_eq!(print::setup_time(449.0), "7 min");
    assert_eq!(
        print::setup_time_range(119.0, 449.0),
        "about 119 s\u{2013}7.5 min"
    );
    assert_eq!(print::setup_time_range(240.0, 252.0), "4.0\u{2013}4.2 min");
    assert_eq!(print::setup_time_range(30.0, 90.0), "about 30\u{2013}90 s");
}

#[test]
fn delta_bounds_and_thin_integers() {
    assert_eq!(print::delta_bound(-290.07), "2^{-290}");
    assert_eq!(print::delta_bound(-40.0), "2^{-40}");
    assert_eq!(print::thin_int(252_526), "252\\,526");
    assert_eq!(print::thin_int(999), "999");
    assert_eq!(print::group_thousands("1.47"), "1.47");
    assert_eq!(print::group_thousands("13566"), "13\\,566");
    assert_eq!(print::group_thousands("-1234"), "-1\\,234");
    assert_eq!(print::math("1.01", true), "$\\mathbf{1.01}$");
    assert_eq!(print::math("1.01", false), "$1.01$");
}

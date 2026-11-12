//! Seeds, profiles and replay (review #203): a failure's printed seed and case reproduce that case, and a
//! malformed override is an error, not an ignored setting.
use keyword_pir_testkit::checks::index_pir;
use keyword_pir_testkit::knobs::parse_seed_override;
use keyword_pir_testkit::mock::Flaw;
use keyword_pir_testkit::*;

/// The failure of `roundtrip` on the flawed mock at one case.
fn fail_at(k: &Knobs) -> Failure {
    let p = MockPir::new(8).with_flaw(Flaw::OffByOneLast);
    index_pir::roundtrip(&p, k).expect_err("the flawed mock must fail")
}

#[test]
fn a_printed_seed_replays_its_roundtrip_case_for_every_database_kind() {
    // Cases 3s, 3s + 1, 3s + 2 are the random, all-zero and all-max database of size s: the case the issue named
    // (db 1 or 2 of a size) regenerated other data and another index sample from the printed seed.
    for case in 0..12u32 {
        let original = fail_at(&Knobs::new("replay", Tier::Tiny).with_only_case(case));
        assert_eq!(original.case, case);
        let seed = parse_seed_override(&original.seed_hex).expect("printed seeds parse");
        let replay = fail_at(
            &Knobs::new("replay", Tier::Tiny)
                .with_seed_override(seed)
                .with_only_case(case),
        );
        assert_eq!(replay.case, case);
        assert_eq!(replay.seed_hex, original.seed_hex);
        assert_eq!(
            replay.detail, original.detail,
            "case {case}: the replay saw other data or other indices"
        );
    }
}

#[test]
fn only_case_runs_one_case() {
    let k = Knobs::new("replay", Tier::Tiny);
    assert!(k.case_on(0) && k.case_on(11));
    let one = k.with_only_case(4);
    assert!(one.case_on(4) && !one.case_on(3) && !one.case_on(5));
}

#[test]
fn malformed_seed_overrides_are_rejected() {
    let good = "ab".repeat(32);
    assert_eq!(parse_seed_override(&good).unwrap(), [0xab; 32]);
    assert!(parse_seed_override(&good.to_uppercase()).is_ok());
    for bad in [
        String::new(),
        good[..62].to_string(),
        format!("{good}00"),
        "zz".repeat(32),
        format!("0x{}", &good[..62]),
    ] {
        assert!(parse_seed_override(&bad).is_err(), "{bad:?} was accepted");
    }
}

#[test]
fn pick_takes_the_value_of_the_tier() {
    assert_eq!(Tier::Tiny.pick(1, 2, 3), 1);
    assert_eq!(Tier::Small.pick(1, 2, 3), 2);
    assert_eq!(Tier::Heavy.pick(1, 2, 3), 3);
}

#[test]
fn profiles_are_exact_lower_case_names() {
    assert_eq!(Tier::parse("tiny"), Some(Tier::Tiny));
    assert_eq!(Tier::parse("small"), Some(Tier::Small));
    assert_eq!(Tier::parse("heavy"), Some(Tier::Heavy));
    for bad in ["Heavy", "HEAVY", "huge", "", " tiny"] {
        assert_eq!(Tier::parse(bad), None, "{bad:?}");
    }
}

#[test]
fn an_invalid_kappa_is_not_silently_eight() {
    let mut k = Knobs::new("kappa", Tier::Tiny);
    k.kappa = 9;
    assert_eq!(k.space().kappa(), 9);
    k.kappa = 99;
    let r = std::panic::catch_unwind(|| k.space());
    assert!(r.is_err(), "kappa = 99 fell back to a default space");
}

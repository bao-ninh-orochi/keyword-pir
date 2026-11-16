//! `parse(print(e)) == e` over arbitrary trees, and the parser never panics.
use keyword_pir_recipe::expr::{ParamMap, parse};
use keyword_pir_recipe::{AdapterExpr, Param, Span, Value};
use proptest::prelude::*;

fn name() -> impl Strategy<Value = String> {
    "[a-z_][a-z0-9_-]{0,7}".prop_filter("reserved", |s| {
        !matches!(s.as_str(), "auto" | "true" | "false")
    })
}

fn finite() -> impl Strategy<Value = f64> {
    prop_oneof![
        any::<f64>().prop_filter("finite", |x| x.is_finite()),
        (-1000i32..1000).prop_map(|i| f64::from(i) / 8.0),
        Just(0.99),
        Just(8.0),
    ]
}

fn value() -> impl Strategy<Value = Value> {
    let leaf = prop_oneof![
        any::<i64>().prop_map(Value::Int),
        finite().prop_map(Value::Float),
        any::<bool>().prop_map(Value::Bool),
        "[ -~\\n\\t]{0,8}".prop_map(Value::Str),
        "\\PC{0,4}".prop_map(Value::Str),
        name().prop_map(Value::Ident),
        Just(Value::Hole),
        Just(Value::Auto),
    ];
    leaf.prop_recursive(3, 16, 3, |inner| {
        (name(), proptest::collection::vec(inner, 0..3)).prop_map(|(n, a)| Value::Call(n, a))
    })
}

fn params() -> impl Strategy<Value = ParamMap> {
    proptest::collection::btree_map(name(), value(), 0..4)
        .prop_map(|m| m.into_iter().map(|(k, v)| Param::new(k, v)).collect())
}

fn expr() -> impl Strategy<Value = AdapterExpr> {
    let leaf = (name(), params()).prop_map(|(id, params)| AdapterExpr::Leaf {
        id,
        params,
        span: Span::default(),
    });
    leaf.prop_recursive(4, 8, 1, |inner| {
        (name(), params(), inner).prop_map(|(id, params, e)| AdapterExpr::Apply {
            id,
            params,
            inner: Box::new(e),
            span: Span::default(),
        })
    })
}

/// The proptest config of this crate's tests: a fixed ChaCha seed and no persistence file, so every run (and every
/// CI run) draws the same cases and a failure reproduces (`docs/testing.md`). Change the seed only on purpose.
fn fixed(cases: u32) -> ProptestConfig {
    ProptestConfig {
        cases,
        rng_algorithm: proptest::test_runner::RngAlgorithm::ChaCha,
        rng_seed: proptest::test_runner::RngSeed::Fixed(0x6b77_7069_7231),
        failure_persistence: None,
        ..ProptestConfig::default()
    }
}

proptest! {
    #![proptest_config(fixed(256))]
    #[test]
    fn parse_print_round_trip(e in expr()) {
        let text = e.to_string();
        let back = parse(&text).expect("printed form parses");
        prop_assert_eq!(&back, &e);
        // printing is a fixed point
        prop_assert_eq!(back.to_string(), text);
    }

    #[test]
    fn parser_never_panics(s in "\\PC{0,60}") {
        let _ = parse(&s);
    }

    #[test]
    fn parser_never_panics_on_grammar_soup(s in "[a-z0-9{}(),=?\" .\\\\-]{0,60}") {
        if let Err(e) = parse(&s) {
            prop_assert!(e.span.start <= s.len());
            let _ = e.render(&s);
        }
    }
}

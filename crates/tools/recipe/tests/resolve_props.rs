//! `resolve` over valid generated trees: it validates, is idempotent, and prints a form that parses back to itself.
use keyword_pir_recipe::expr::{IdKind, ParamDefault, ParamTy, known_ids, parse};
use keyword_pir_recipe::{AdapterExpr, Flavor, Param, Span, Value};
use proptest::prelude::*;

/// A value of the given type, derived from a seed; spans every kind a parameter can take.
fn value_for(ty: ParamTy, seed: u64) -> Value {
    match ty {
        ParamTy::Int(lo, hi) => {
            let width = u64::try_from(hi - lo + 1).unwrap();
            Value::Int(lo + i64::try_from(seed % width).unwrap())
        }
        ParamTy::OneOf(set) => Value::Int(set[usize::try_from(seed).unwrap() % set.len()]),
        ParamTy::Number => {
            if seed % 2 == 0 {
                Value::Int(1 + i64::try_from(seed % 500).unwrap())
            } else {
                Value::Float(0.25 + f64::from(u32::try_from(seed % 4000).unwrap()) / 8.0)
            }
        }
        ParamTy::Ident(set) => match set {
            [] => Value::Ident("x".into()),
            set => Value::Ident(set[usize::try_from(seed).unwrap() % set.len()].to_string()),
        },
        ParamTy::Rho => match seed % 3 {
            0 => Value::Call("fit_square".into(), vec![Value::Float(0.99)]),
            1 => Value::Call(
                "target_load".into(),
                vec![Value::Float(0.95), Value::Float(0.005), Value::Int(16)],
            ),
            _ => Value::Call(
                "explicit".into(),
                vec![Value::Int(1 + i64::try_from(seed % 5000).unwrap())],
            ),
        },
        ParamTy::Sizing => {
            if seed % 2 == 0 {
                Value::Ident("from_num_items".into())
            } else {
                Value::Call("pow2_load".into(), vec![Value::Float(0.96)])
            }
        }
        ParamTy::Bool => Value::Bool(seed % 2 == 0),
    }
}

/// A leaf with random valid parameters under up to two compilers.
fn tree() -> impl Strategy<Value = AdapterExpr> {
    let n = known_ids().len();
    let one = move || {
        (
            0..n,
            proptest::collection::vec((any::<bool>(), any::<u64>(), any::<bool>()), 8),
        )
    };
    (one(), proptest::collection::vec(one(), 0..3)).prop_map(|(leaf, compilers)| {
        let node = |(i, draws): (usize, Vec<(bool, u64, bool)>), inner: Option<AdapterExpr>| {
            let def = &known_ids()[i];
            let mut params = Vec::new();
            for (pd, (include, seed, auto)) in def.params.iter().zip(draws) {
                let required = pd.default == ParamDefault::Required;
                if !(required || include) {
                    continue;
                }
                let v = if auto && pd.default == ParamDefault::Auto {
                    Value::Auto
                } else {
                    value_for(pd.ty, seed)
                };
                params.push(Param::new(pd.name, v));
            }
            let id = def.id.to_string();
            match inner {
                None => AdapterExpr::Leaf {
                    id,
                    params,
                    span: Span::default(),
                },
                Some(e) => AdapterExpr::Apply {
                    id,
                    params,
                    inner: Box::new(e),
                    span: Span::default(),
                },
            }
        };
        // Force the kinds: the first draw picks a leaf, the others a compiler (re-indexed into their own kind).
        let pick = |kind: IdKind, i: usize| {
            let ids: Vec<usize> = known_ids()
                .iter()
                .enumerate()
                .filter(|(_, d)| d.kind == kind)
                .map(|(j, _)| j)
                .collect();
            ids[i % ids.len()]
        };
        let mut e = node((pick(IdKind::LeafAdapter, leaf.0), leaf.1), None);
        for (i, d) in compilers {
            e = node((pick(IdKind::Compiler, i), d), Some(e));
        }
        e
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
    fn resolve_validates_and_is_idempotent(e in tree(), frodo in any::<bool>()) {
        let flavor = if frodo { Flavor::Frodo } else { Flavor::Simple };
        // The generator keeps every parameter in its own range; what it cannot see is the one context rule
        // (`ribbon{beta=32}` needs a lane compiler above it), so those few trees are skipped.
        prop_assume!(e.validate().is_ok());
        let r = e.resolve(flavor).expect("a valid tree resolves");
        prop_assert!(r.validate().is_ok(), "resolve(e) validates: {r}");
        let rr = r.resolve(flavor).expect("resolve again");
        prop_assert_eq!(&rr, &r);
        // the canonical text parses back to the resolved tree
        let text = r.to_string();
        let back = parse(&text).expect("canonical text parses");
        prop_assert_eq!(back, r);
    }
}

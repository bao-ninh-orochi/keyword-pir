//! The adapter-expression grammar (D35, D66).
//!
//! ```text
//! expr   := ident [ '{' [ params ] '}' ] [ '(' expr ')' ]
//! params := param { ',' param }
//! param  := ident '=' value
//! value  := int | float | bool | string | ident | '?' | 'auto'
//!         | ident '(' [ value { ',' value } ] ')'
//! int    := [ '-' ] digit { [ '_' ] digit }
//! ```
//!
//! `bff{}` is `bff`. Digits may be separated by single underscores (`1_000`, as in TOML); the printed form
//! never has them.
//!
//! [`parse`] is purely syntactic: it knows no catalogue id, so `parse(print(e)) == e` holds for every tree
//! the parser can produce, and for any tree built by hand whose identifiers match the grammar's `ident`
//! (and are not `true`, `false` or `auto`) and whose floats are finite. The public constructors do not check
//! this: a hand-built `Value::Ident("true")` or `Value::Float(f64::NAN)` prints text that does not read back.
//! [`AdapterExpr::validate`] checks
//! the tree against the static table of known ids ([`known_ids`]) and
//! [`AdapterExpr::resolve`] fills defaults and resolves `auto` per PIR flavor.
//! Equality of trees ignores spans.

mod ids;
mod parse;
mod print;
mod tree;
mod validate;
mod values;

pub use ids::{Flavor, IdDef, IdKind, ParamDef, ParamDefault, ParamTy, known_ids, lookup};
pub use parse::parse;
pub use tree::{AdapterExpr, ExprError, Param, ParamMap, Span, Value};
pub use values::{FIXED_LANE_RHO, RhoPolicy, SegmentRule};

#[cfg(test)]
mod tests {
    use super::*;

    fn ok(s: &str) -> AdapterExpr {
        parse(s).unwrap_or_else(|e| panic!("{s}: {e}"))
    }

    #[test]
    fn grammar_examples_round_trip() {
        for s in [
            "interleave(bff{arity=3,f=64})",
            "anylane{eta=4,l0=0,rho=fit_square(0.99)}(ribbon{beta=128,f=64})",
            "wholerows{shape=kpir}(pla{eps=?,f=64})",
            "onelane(bff{arity=3,f=32})",
            "hashlane{lanes=66}(ribbon{beta=128,f=64})",
            "scf{arity=4,bucket=1,sizing=pow2_load(0.96),f=64}",
            "scf{sizing=from_num_items}",
            "anylane{eta=4,l0=auto,rho=explicit(15282)}(ribbon)",
            "hashbins{mean_load=256,f=64}",
            "mphf{algo=phast,f=64}",
        ] {
            let e = ok(s);
            assert_eq!(e.to_string(), s, "canonical print of {s}");
            assert_eq!(ok(&e.to_string()), e);
        }
    }

    #[test]
    fn an_empty_parameter_list_is_the_bare_id() {
        let e = ok("bff{}");
        assert_eq!(e, ok("bff"));
        assert_eq!(e.to_string(), "bff");
        assert_eq!(ok("interleave{}(bff{})").to_string(), "interleave(bff)");
    }

    #[test]
    fn digits_may_be_separated_by_single_underscores() {
        assert_eq!(
            ok("hashbins{mean_load=1_000}"),
            ok("hashbins{mean_load=1000}")
        );
        assert_eq!(
            ok("anylane{rho=explicit(15_282)}").to_string(),
            "anylane{rho=explicit(15282)}"
        );
        assert_eq!(ok("x{a=1_0.2_5}").to_string(), "x{a=10.25}");
        for bad in ["x{a=1__0}", "x{a=1_}", "x{a=-_1}", "x{a=1._5}", "x{a=1_.5}"] {
            assert!(parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn the_caret_sits_on_the_line_of_the_span() {
        let src = "interleave(\n  bff{arity=3,arity=4}\n)";
        let e = parse(src).unwrap_err();
        let text = e.render(src);
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines[1], "    bff{arity=3,arity=4}");
        let caret = lines[2].find('^').unwrap();
        assert_eq!(&lines[1][caret..caret + 5], "arity");
        assert!(lines.len() == 3, "{text}");
        // one line: unchanged
        let one = "bff{arity=3,arity=4}";
        let text = parse(one).unwrap_err().render(one);
        assert!(
            text.ends_with("  bff{arity=3,arity=4}\n              ^^^^^"),
            "{text}"
        );
    }

    #[test]
    fn many_distinct_parameters_still_parse_and_a_repeat_is_found() {
        let many = (0..500)
            .map(|i| format!("p{i}=1"))
            .collect::<Vec<_>>()
            .join(",")
            + ",";
        let src = format!("bff{{{many}p0=2}}");
        let e = parse(&src).unwrap_err();
        assert!(e.message.contains("`p0` given twice"), "{e}");
        assert!(parse(&format!("bff{{{}}}", many.trim_end_matches(','))).is_ok());
    }

    #[test]
    fn the_off_value_is_the_declared_one() {
        // `cap = 0` is the declared off value of `firstfit`, any other value stays.
        let off = ok("firstfit{cap=0}(ribbon)")
            .resolve(Flavor::Simple)
            .unwrap();
        assert_eq!(off.to_string(), "firstfit(ribbon{beta=128,f=64})");
        let on = ok("firstfit{cap=3}(ribbon)")
            .resolve(Flavor::Simple)
            .unwrap();
        assert!(on.to_string().starts_with("firstfit{cap=3}"), "{on}");
    }

    #[test]
    fn as_f64_reads_ints_and_floats() {
        assert_eq!(Value::Int(-3).as_f64(), Some(-3.0));
        assert_eq!(Value::Int(1 << 40).as_f64(), Some(1_099_511_627_776.0));
        assert_eq!(Value::Float(0.5).as_f64(), Some(0.5));
        assert_eq!(Value::Hole.as_f64(), None);
    }

    #[test]
    fn scf_grow_is_opt_in_and_off_is_canonical_absence() {
        let on = ok("scf{sizing=from_num_items,grow=true}");
        assert_eq!(
            on.resolve(Flavor::Simple).unwrap().to_string(),
            "scf{arity=4,bucket=1,sizing=from_num_items,f=64,grow=true}"
        );
        let plain = "scf{arity=4,bucket=1,sizing=from_num_items,f=64}";
        for src in [
            "scf{sizing=from_num_items}",
            "scf{sizing=from_num_items,grow=false}",
        ] {
            assert_eq!(ok(src).resolve(Flavor::Simple).unwrap().to_string(), plain);
        }
        assert!(ok("scf{sizing=from_num_items,grow=1}").validate().is_err());
    }

    #[test]
    fn ranges_follow_what_the_build_accepts() {
        let err = |src: &str| ok(src).validate().unwrap_err().message;
        let m = err("ribbon{beta=100}");
        assert!(m.contains("one of 32, 64, 128, 256"), "{m}");
        assert!(ok("ribbon{beta=256}").validate().is_ok());
        assert!(ok("anylane(ribbon{beta=32})").validate().is_ok());
        assert!(ok("hashlane{lanes=4}(ribbon{beta=32})").validate().is_ok());
        assert!(err("ribbon{beta=32}").contains("lane compiler"));
        assert!(err("interleave(ribbon{beta=32})").contains("lane compiler"));
        assert!(err("scf{sizing=from_num_items,bucket=5}").contains("1..=4"));
        assert!(ok("pla{eps=0}").validate().is_ok());
        assert!(ok("pla{eps=4096}").validate().is_ok());
        assert!(ok("pla{eps=4097}").validate().is_err());
        assert!(err("mphf{algo=chd}").contains("phast, fmph"));
    }

    #[test]
    fn registry_sentinels_resolve_to_the_omitted_form() {
        let r = |src: &str| ok(src).resolve(Flavor::Simple).unwrap().to_string();
        assert_eq!(
            r("wholerows{shape=kpir,slack=-1}(pla)"),
            r("wholerows{shape=kpir}(pla)")
        );
        assert_eq!(
            r("wholerows{shape=tight,slack=-1}(pla)"),
            r("wholerows{shape=tight}(pla)")
        );
        assert_eq!(r("firstfit{cap=0}(ribbon)"), r("firstfit(ribbon)"));
        assert_eq!(
            r("firstfit{cap=8}(ribbon)"),
            "firstfit{cap=8}(ribbon{beta=128,f=64})"
        );
    }

    #[test]
    fn whitespace_is_free_and_printing_is_canonical() {
        let a = ok(
            " anylane { eta = 4 , l0 = 0 ,\n rho = fit_square( 0.99 ) } ( ribbon { beta = 128 } ) ",
        );
        assert_eq!(
            a.to_string(),
            "anylane{eta=4,l0=0,rho=fit_square(0.99)}(ribbon{beta=128})"
        );
    }

    #[test]
    fn value_forms() {
        let e = ok(
            r#"x{a=1,b=-2,c=1.5,d=-0.25e2,e=true,f="q\"\\",g=id,h=?,i=auto,j=f(),k=g(h(1),2.0)}"#,
        );
        let v = |n: &str| e.param(n).cloned().expect(n);
        assert_eq!(v("a"), Value::Int(1));
        assert_eq!(v("b"), Value::Int(-2));
        assert_eq!(v("c"), Value::Float(1.5));
        assert_eq!(v("d"), Value::Float(-25.0));
        assert_eq!(v("e"), Value::Bool(true));
        assert_eq!(v("f"), Value::Str("q\"\\".into()));
        assert_eq!(v("g"), Value::Ident("id".into()));
        assert_eq!(v("h"), Value::Hole);
        assert_eq!(v("i"), Value::Auto);
        assert_eq!(v("j"), Value::Call("f".into(), vec![]));
        assert_eq!(e.holes(), vec![("x".to_string(), "h".to_string())]);
        // Floats keep a '.' so they never read back as ints.
        assert_eq!(Value::Float(8.0).to_string(), "8.0");
        assert_eq!(ok(&e.to_string()), e);
    }

    #[test]
    fn syntax_errors_carry_spans() {
        for bad in [
            "",
            "bff{",
            "bff{arity}",
            "bff{arity=}",
            "bff{a=1,}",
            "bff{a=1 b=2}",
            "bff(",
            "bff()",
            "bff{a=1,a=2}",
            "bff{a=1x}",
            "bff{a=\"x}",
            "bff{a=99999999999999999999}",
            "bff bff",
            "bff{a=1.}",
            "bff{a=-}",
            "1bff",
            "bff{a=f(1,}",
        ] {
            let err = parse(bad).expect_err(bad);
            assert!(err.span.start <= bad.len(), "{bad}: {err}");
            assert!(!err.render(bad).is_empty());
        }
        let deep = format!("{}x{}", "a(".repeat(100), ")".repeat(100));
        assert!(parse(&deep).is_err());
    }

    #[test]
    fn scf_requires_sizing() {
        let e = ok("scf{arity=4,bucket=1}");
        let err = e.validate().expect_err("sizing is required");
        assert!(err.message.contains("sizing"), "{err}");
        assert!(
            ok("scf{arity=4,bucket=1,sizing=pow2_load(0.96)}")
                .validate()
                .is_ok()
        );
    }

    #[test]
    fn misplaced_parameters_are_named() {
        let err = ok("ribbon{beta=128,eta=4}").validate().expect_err("eta");
        assert!(err.message.contains("`eta` belongs to `anylane`"), "{err}");
        let err = ok("anylane{eta=4}(ribbon{beta=128})").validate();
        assert!(err.is_ok());
        let err = ok("anylane{f=64}(ribbon)").validate().expect_err("f");
        assert!(err.message.contains("`f` belongs to"), "{err}");
        let err = ok("interleave{f=64}(bff)")
            .validate()
            .expect_err("f on compiler");
        assert!(err.message.contains("belongs to"), "{err}");
        let err = ok("bff{arity=3,zzz=1}").validate().expect_err("zzz");
        assert!(err.message.contains("not a parameter"), "{err}");
    }

    #[test]
    fn shape_rules() {
        assert!(ok("bff(bff)").validate().is_err());
        assert!(ok("interleave").validate().is_err());
        assert!(ok("nosuch{a=1}").validate().is_err());
        assert!(ok("bff{arity=5}").validate().is_err());
        assert!(
            ok("anylane{rho=fit_square(1.5)}(ribbon)")
                .validate()
                .is_err()
        );
        assert!(ok("pla{eps=auto}").validate().is_err());
        assert!(ok("wholerows(pla)").validate().is_err());
    }

    #[test]
    fn wholerows_slack_defaults() {
        let kpir = ok("wholerows{shape=kpir}(pla{eps=4,f=64})")
            .resolve(Flavor::Simple)
            .unwrap();
        assert_eq!(kpir.param("slack"), Some(&Value::Int(1)));
        let tight = ok("wholerows{shape=tight}(pla)")
            .resolve(Flavor::Simple)
            .unwrap();
        assert_eq!(tight.param("slack"), Some(&Value::Int(0)));
        let explicit = ok("wholerows{shape=kpir,slack=2}(pla)")
            .resolve(Flavor::Simple)
            .unwrap();
        assert_eq!(explicit.param("slack"), Some(&Value::Int(2)));
        assert_eq!(
            kpir.to_string(),
            "wholerows{shape=kpir,slack=1}(pla{eps=4,f=64})"
        );
    }

    #[test]
    fn auto_resolves_per_flavor() {
        let src = "anylane{eta=4,l0=auto,rho=auto}(ribbon{beta=128,f=64})";
        let s = ok(src).resolve(Flavor::Simple).unwrap();
        assert_eq!(
            s.to_string(),
            "anylane{eta=4,l0=0,rho=fit_square(0.99)}(ribbon{beta=128,f=64})"
        );
        let f = ok(src).resolve(Flavor::Frodo).unwrap();
        assert_eq!(
            f.to_string(),
            "anylane{eta=4,l0=4,rho=target_load(0.99,0.0025,8)}(ribbon{beta=128,f=64})"
        );
        // Omitting the parameters is the same as writing auto.
        assert_eq!(ok("anylane(ribbon)").resolve(Flavor::Frodo).unwrap(), f);
        // f sits on the leaf and defaults to 64.
        assert_eq!(
            ok("onelane(bff{arity=3})")
                .resolve(Flavor::Frodo)
                .unwrap()
                .to_string(),
            "onelane(bff{arity=3,f=64})"
        );
    }

    #[test]
    fn policy_values() {
        let r = |s: &str| RhoPolicy::from_value(ok(&format!("x{{a={s}}}")).param("a").unwrap());
        assert_eq!(
            r("fit_square(0.99)"),
            Ok(RhoPolicy::FitSquare { fill: 0.99 })
        );
        assert_eq!(
            r("target_load(0.99,0.0025,8)"),
            Ok(RhoPolicy::TargetLoadNoBump {
                load: 0.99,
                step: 0.0025,
                max_retries: 8
            })
        );
        assert_eq!(r("explicit(15282)"), Ok(RhoPolicy::Explicit(15282)));
        assert!(r("explicit(0)").is_err());
        assert!(r("fit_square()").is_err());
        assert!(r("bogus(1)").is_err());
        let s = |t: &str| SegmentRule::from_value(ok(&format!("x{{a={t}}}")).param("a").unwrap());
        assert_eq!(
            s("pow2_load(0.96)"),
            Ok(SegmentRule::Pow2AtMostLoad { load: 0.96 })
        );
        assert_eq!(s("from_num_items"), Ok(SegmentRule::FromNumItems));
        assert!(s("pow2_load(2)").is_err());
        assert!(s("x").is_err());
    }

    #[test]
    fn chain_and_flavor() {
        let e = ok("anylane(ribbon)");
        assert_eq!(e.chain_ids(), vec!["anylane", "ribbon"]);
        assert_eq!(Flavor::from_pir_id("frodo"), Some(Flavor::Frodo));
        assert_eq!(Flavor::from_pir_id("mock"), Some(Flavor::Simple));
        assert_eq!(Flavor::from_pir_id("rms24"), Some(Flavor::Frodo));
        assert_eq!(Flavor::from_pir_id("spiral"), Some(Flavor::Frodo));
        assert_eq!(Flavor::from_pir_id("respire"), Some(Flavor::Frodo));
        assert_eq!(Flavor::from_pir_id("x"), None);
        assert!(lookup("hashlane").is_some() && known_ids().len() >= 16);
    }
}

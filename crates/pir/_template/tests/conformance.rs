//! The testkit's `IndexPir` laws on the template. This one line is what a real plugin keeps: change the
//! constructor, add `additive_conformance!` / `linear_answer_conformance!` for the capabilities you declare.
use keyword_pir_template_pir::TemplatePir;
use keyword_pir_testkit::*;

fn pir() -> TemplatePir {
    TemplatePir::new(8).unwrap()
}

index_pir_conformance!(template_pir, pir());

#[test]
fn rejects_bad_kappa() {
    assert!(TemplatePir::new(0).is_err());
    assert!(TemplatePir::new(17).is_err());
}

/// `recover` reports a state index beyond the public's cell count as `IndexOutOfRange`, and a wrong-width answer as
/// `ShapeMismatch` (`pp` here is the smaller database's, so the index of the query is out of range).
#[test]
fn recover_distinguishes_a_bad_index_from_a_bad_answer() {
    use keyword_pir_core::{BuildCtx, CellArray, Error, ErrorKind, IndexPir, PlainSpace, Seed};
    let pir = pir();
    let space = PlainSpace::pow2(8).unwrap();
    let mut rng = Knobs::new("template_pir_recover", Tier::Tiny).rng("recover", 0);
    let mut setup = |cells: u64| {
        let data = vec![1u16; usize::try_from(cells).unwrap() * 2];
        let db = CellArray::new(space, 2, data).unwrap();
        pir.setup(db, &mut BuildCtx::new(Seed::from_u64(1)), &mut rng)
            .unwrap()
    };
    let big = setup(4);
    let small = setup(2);
    let mut rng = Knobs::new("template_pir_recover", Tier::Tiny).rng("recover", 1);
    let (q, st) = pir.query(&big.public, &mut (), 3, &mut rng).unwrap();
    let ans = pir.answer(&big.public, &big.server, &q).unwrap();
    let err = pir.recover(&small.public, &mut (), st, &ans).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::IndexOutOfRange, "{err}");
    assert!(matches!(
        err,
        Error::IndexOutOfRange {
            index: 3,
            bound: 2,
            ..
        }
    ));
    // a wrong-width answer keeps the shape error
    let (_, st) = pir.query(&big.public, &mut (), 1, &mut rng).unwrap();
    let narrow = pir_answer_of_width(&pir, 1);
    let err = pir.recover(&big.public, &mut (), st, &narrow).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::ShapeMismatch, "{err}");
}

fn pir_answer_of_width(
    pir: &TemplatePir,
    width: u32,
) -> <TemplatePir as keyword_pir_core::IndexPir>::Answer {
    use keyword_pir_core::{BuildCtx, CellArray, IndexPir, PlainSpace, Seed};
    let space = PlainSpace::pow2(8).unwrap();
    let mut rng = Knobs::new("template_pir_recover", Tier::Tiny).rng("recover", 2);
    let db = CellArray::new(space, width, vec![1u16; usize::try_from(width).unwrap()]).unwrap();
    let s = pir
        .setup(db, &mut BuildCtx::new(Seed::from_u64(1)), &mut rng)
        .unwrap();
    let (q, _) = pir.query(&s.public, &mut (), 0, &mut rng).unwrap();
    pir.answer(&s.public, &s.server, &q).unwrap()
}

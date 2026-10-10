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

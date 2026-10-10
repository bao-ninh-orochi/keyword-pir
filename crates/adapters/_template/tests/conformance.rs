//! The testkit's adapter suites on the template. A real adapter keeps the macro lines for the capabilities it
//! declares and nothing else; a capability without a line is untested.
use keyword_pir_template_adapter::TemplateAdapter;
use keyword_pir_testkit::*;

fn adapter() -> TemplateAdapter {
    TemplateAdapter::new(16, 64).unwrap()
}

adapter_conformance!(
    adapter,
    adapter(),
    small_f = TemplateAdapter::new(16, 8).unwrap(),
    mismatch = TemplateAdapter::new(8, 64).unwrap(),
    empty_store_ok = true
);
pick_decode_conformance!(
    pick_decode,
    adapter(),
    small_f = TemplateAdapter::new(16, 8).unwrap()
);

#[test]
fn rejects_bad_parameters() {
    assert!(TemplateAdapter::new(0, 64).is_err());
    assert!(TemplateAdapter::new(16, 0).is_err());
    assert!(TemplateAdapter::new(16, 65).is_err());
    assert!(TemplateAdapter::new(4097, 64).is_err());
}

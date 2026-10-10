use keyword_pir_compose::*;
use keyword_pir_testkit::toys::*;
use keyword_pir_testkit::MockIndexOnly;

fn main() {
    let _ = HomomorphicReduction::new(MockIndexOnly::new(8), Interleave::new(ToyBff::default()));
}

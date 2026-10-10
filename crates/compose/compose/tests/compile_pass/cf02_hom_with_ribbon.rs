use keyword_pir_compose::*;
use keyword_pir_testkit::toys::*;
use keyword_pir_testkit::MockPir;

fn main() {
    let _ = HomomorphicReduction::new(MockPir::new(8), Interleave::new(ToyBff::default())).unwrap();
}

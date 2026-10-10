use keyword_pir_compose::*;
use keyword_pir_testkit::toys::*;
use keyword_pir_testkit::MockPir;

fn main() {
    let _ = LinearReduction::new(MockPir::new(8), OneLane::new(ToyBff::default())).unwrap();
}

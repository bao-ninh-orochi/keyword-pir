use keyword_pir_compose::*;
use keyword_pir_testkit::toys::*;
use keyword_pir_testkit::MockIndexOnly;

fn main() {
    let _ = LinearReduction::new(MockIndexOnly::new(8), OneLane::new(ToyBff::default()));
}

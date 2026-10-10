use keyword_pir_compose::*;
use keyword_pir_testkit::toys::*;

fn main() {
    let _ = Stack::new(Interleave::new(ToyBff::default()));
}

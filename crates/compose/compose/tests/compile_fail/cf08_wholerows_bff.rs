use keyword_pir_compose::*;
use keyword_pir_testkit::toys::*;

fn main() {
    let _ = WholeRows::new(ToyBff::default(), RowShape::Tight, 0);
}

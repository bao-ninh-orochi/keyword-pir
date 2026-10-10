use keyword_pir_compose::*;
use keyword_pir_testkit::toys::*;

fn main() {
    let _ = WholeRows::new(ToyRibbon::default(), RowShape::Tight, 0).unwrap();
}

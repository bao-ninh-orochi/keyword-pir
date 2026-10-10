//! The MockPir arms of the `tiny-*` recipes (feature `mock`): INSECURE, flagged `insecure`.
#![cfg(feature = "mock")]
mod common;

use common::*;
use keyword_pir_zoo::{ArmInfo, BenchKeyword, KeywordVisitor, dispatch};

struct Flag;
impl KeywordVisitor for Flag {
    type Out = (bool, &'static str);
    fn visit<K: BenchKeyword>(
        self,
        _: K,
        arm: &ArmInfo,
        _: &keyword_pir_recipe::ResolvedRecipe,
    ) -> Self::Out {
        (arm.insecure, arm.path())
    }
}

#[test]
fn tiny_recipes_run_end_to_end_and_are_flagged_insecure() {
    for base in ["tiny-generic", "tiny-partite", "tiny-hom", "tiny-linear"] {
        let r = toy(base, 8_192, 32);
        assert_eq!(
            dispatch(&r, Flag).unwrap().unwrap(),
            (true, "typed"),
            "{base}"
        );
        let o = dispatch(
            &r,
            EndToEnd {
                present: 16,
                absent: 16,
            },
        )
        .unwrap()
        .unwrap_or_else(|e| panic!("{base}: {e}"))
        .unwrap_or_else(|e| panic!("{base}: {e}"));
        assert_eq!((o.present_ok, o.absent_bot), (16, 16), "{base}");
    }
}

//! `profile = "fast"` has no path to `KernelProfile::Fast` (the zoo and the bench build no `fast-kernel` feature).
mod common;

use common::*;
use keyword_pir_core::ErrorKind;
use keyword_pir_recipe::{Profile, ResolvedRecipe};
use keyword_pir_zoo::{ArmInfo, BenchKeyword, KeywordVisitor, dispatch};

struct Name;
impl KeywordVisitor for Name {
    type Out = String;
    fn visit<K: BenchKeyword>(self, k: K, _: &ArmInfo, _: &ResolvedRecipe) -> String {
        k.name()
    }
}

/// A `fast` recipe is refused, never built with the
/// reference kernel under a `fast` label. The reference profile of the same recipe builds.
#[test]
fn the_fast_profile_is_refused() {
    for base in ["risepir-s", "lanepir-f", "kpir-index-s"] {
        let mut r = toy(base, 256, 8);
        r.pir.as_mut().unwrap().n = Some(64);
        assert!(dispatch(&r, Name).is_some(), "{base}: reference builds");
        r.profile = Profile::Fast;
        let e = dispatch(&r, Name)
            .expect("a typed arm")
            .expect_err("fast is refused");
        assert_eq!(e.kind(), ErrorKind::Unsupported, "{base}: {e}");
        assert!(e.to_string().contains("profile fast"), "{base}: {e}");
    }
}

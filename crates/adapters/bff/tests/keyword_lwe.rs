//! The keyword-PIR laws (KW1 to KW8, the cost and bound laws) on real LWE for `Sigma_gen`, `Sigma_part` and
//! `Sigma_hom` (#48). Compose's own suites run on `MockPir`, whose strict mode catches a state handed to the
//! wrong probe; these run the same reductions over `FrodoPir` and `SimplePir` at toy parameters (`n = 64`,
//! `kappa = 8`, `Counting` for the cost law) with the real `Bff` of arity 3 and its interleaved form, where a
//! wrong pairing of states, answers and instances fails on the real scheme. `Sigma_hom` needs the additive
//! `FrodoPir` (`SimplePir` packs cells, so its answers are not mergeable across partitions).
use keyword_pir_bff::Bff;
use keyword_pir_compose::{GenericReduction, HomomorphicReduction, Interleave, PartiteReduction};
use keyword_pir_lwe::{FrodoPir, SimplePir};
use keyword_pir_testkit::wrappers::Counting;
use keyword_pir_testkit::*;

fn bff() -> Bff {
    Bff::new(3, 64).unwrap()
}

keyword_pir_conformance!(
    gen_frodo,
    GenericReduction::new(Counting::new(FrodoPir::tiny()), bff()),
    counters = |r| r.pir().counters()
);
keyword_pir_conformance!(
    gen_simple,
    GenericReduction::new(Counting::new(SimplePir::tiny()), bff()),
    counters = |r| r.pir().counters()
);
keyword_pir_conformance!(
    part_frodo,
    PartiteReduction::new(Counting::new(FrodoPir::tiny()), Interleave::new(bff())),
    counters = |r| r.pir().counters()
);
keyword_pir_conformance!(
    part_simple,
    PartiteReduction::new(Counting::new(SimplePir::tiny()), Interleave::new(bff())),
    counters = |r| r.pir().counters()
);
keyword_pir_conformance!(
    hom_frodo,
    HomomorphicReduction::new(Counting::new(FrodoPir::tiny()), Interleave::new(bff())).unwrap(),
    counters = |r| r.pir().counters()
);

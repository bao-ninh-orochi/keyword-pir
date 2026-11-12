//! The testkit conformance suites on both LWE flavors at toy n (n = 64, kappa = 8) and the shapes
//! OnePerRow, Square and Lanes(4). Toy n keeps the Bernstein bound far below 2^-30, so the
//! "zero failures" statistics apply. The LWE index bound is rho * L (D82 (3)).
//!
//! Design 08 asks for LWE parameters that vary by tier (Tiny n = 64..128, Small n = 256, Heavy the
//! paper n). The `small_*` suites below run every law at kappa = 9 and n = 256 in every tier. The
//! testkit has no per-tier constructor hook for a PIR yet (issue #209), so selecting the size by
//! `KWPIR_TESTKIT_PROFILE`, and a Heavy suite at the paper n, are not done here. At this size the bound
//! is still far below 2^-30 and the zero-failure statistics apply.
use keyword_pir_core::PlainSpace;
use keyword_pir_lwe::{FrodoPir, ShapePolicy, SimplePir};
use keyword_pir_testkit::*;

fn small_frodo() -> FrodoPir {
    FrodoPir::new(PlainSpace::pow2(9).unwrap())
        .unwrap()
        .with_lwe_dim(256)
}

fn small_simple() -> SimplePir {
    SimplePir::new(PlainSpace::pow2(9).unwrap())
        .unwrap()
        .with_lwe_dim(256)
}

index_pir_conformance!(
    frodo_one_idx,
    FrodoPir::tiny().with_shape(ShapePolicy::OnePerRow)
);
index_pir_conformance!(
    frodo_square_idx,
    FrodoPir::tiny().with_shape(ShapePolicy::Square)
);
index_pir_conformance!(
    frodo_lanes4_idx,
    FrodoPir::tiny().with_shape(ShapePolicy::Lanes(4))
);
index_pir_conformance!(
    simple_one_idx,
    SimplePir::tiny().with_shape(ShapePolicy::OnePerRow)
);
index_pir_conformance!(
    simple_square_idx,
    SimplePir::tiny().with_shape(ShapePolicy::Square)
);
index_pir_conformance!(
    simple_lanes4_idx,
    SimplePir::tiny().with_shape(ShapePolicy::Lanes(4))
);
additive_conformance!(
    frodo_one_add,
    FrodoPir::tiny().with_shape(ShapePolicy::OnePerRow)
);
additive_conformance!(
    frodo_square_add,
    FrodoPir::tiny().with_shape(ShapePolicy::Square)
);
additive_conformance!(
    frodo_lanes4_add,
    FrodoPir::tiny().with_shape(ShapePolicy::Lanes(4))
);
additive_conformance!(
    simple_one_add,
    SimplePir::tiny().with_shape(ShapePolicy::OnePerRow)
);
additive_conformance!(
    simple_square_add,
    SimplePir::tiny().with_shape(ShapePolicy::Square)
);
additive_conformance!(
    simple_lanes4_add,
    SimplePir::tiny().with_shape(ShapePolicy::Lanes(4))
);
linear_answer_conformance!(
    frodo_one_lin,
    FrodoPir::tiny().with_shape(ShapePolicy::OnePerRow)
);
linear_answer_conformance!(
    frodo_square_lin,
    FrodoPir::tiny().with_shape(ShapePolicy::Square)
);
linear_answer_conformance!(
    frodo_lanes4_lin,
    FrodoPir::tiny().with_shape(ShapePolicy::Lanes(4))
);
linear_answer_conformance!(
    simple_one_lin,
    SimplePir::tiny().with_shape(ShapePolicy::OnePerRow)
);
linear_answer_conformance!(
    simple_square_lin,
    SimplePir::tiny().with_shape(ShapePolicy::Square)
);
linear_answer_conformance!(
    simple_lanes4_lin,
    SimplePir::tiny().with_shape(ShapePolicy::Lanes(4))
);

index_pir_conformance!(
    small_frodo_lanes4_idx,
    small_frodo().with_shape(ShapePolicy::Lanes(4))
);
index_pir_conformance!(
    small_simple_square_idx,
    small_simple().with_shape(ShapePolicy::Square)
);
additive_conformance!(
    small_frodo_lanes4_add,
    small_frodo().with_shape(ShapePolicy::Lanes(4))
);
additive_conformance!(
    small_simple_square_add,
    small_simple().with_shape(ShapePolicy::Square)
);
linear_answer_conformance!(
    small_frodo_lanes4_lin,
    small_frodo().with_shape(ShapePolicy::Lanes(4))
);
linear_answer_conformance!(
    small_simple_square_lin,
    small_simple().with_shape(ShapePolicy::Square)
);

//! The testkit conformance suites on both LWE flavors and the shapes OnePerRow, Square and Lanes(4). The LWE
//! parameters follow the tier (`KWPIR_TESTKIT_PROFILE`, `docs/testing.md`): Tiny runs the toy `n = 64`,
//! `kappa = 8` (the default and the CI tier), Small `n = 256`, `kappa = 9`, Heavy the paper's default `n` of the
//! flavor (1566 for Frodo, 1275 for Simple) at `kappa = 9`. At every size the Bernstein bound is far below 2^-30,
//! so the "zero failures" statistics apply. The LWE index bound is rho * L (D82 (3)). The `small_*` suites at the
//! end run every law at `n = 256`, `kappa = 9` in every tier. A Heavy run is manual (`docs/testing.md`).
use keyword_pir_core::PlainSpace;
use keyword_pir_lwe::{DoublePir, FrodoPir, ShapePolicy, SimplePir};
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

/// The Frodo configuration of the tier: toy, `n = 256`, paper `n` (the suite expression runs inside each test, so
/// `KWPIR_TESTKIT_PROFILE` is already set; the three configurations are cheap to build).
fn frodo_by_tier() -> FrodoPir {
    Tier::from_env().pick(
        FrodoPir::tiny(),
        small_frodo(),
        FrodoPir::new(PlainSpace::pow2(9).unwrap()).unwrap(),
    )
}

/// The Simple configuration of the tier, as [`frodo_by_tier`].
fn simple_by_tier() -> SimplePir {
    Tier::from_env().pick(
        SimplePir::tiny(),
        small_simple(),
        SimplePir::new(PlainSpace::pow2(9).unwrap()).unwrap(),
    )
}

index_pir_conformance!(
    frodo_one_idx,
    frodo_by_tier().with_shape(ShapePolicy::OnePerRow)
);
index_pir_conformance!(
    frodo_square_idx,
    frodo_by_tier().with_shape(ShapePolicy::Square)
);
index_pir_conformance!(
    frodo_lanes4_idx,
    frodo_by_tier().with_shape(ShapePolicy::Lanes(4))
);
index_pir_conformance!(
    simple_one_idx,
    simple_by_tier().with_shape(ShapePolicy::OnePerRow)
);
index_pir_conformance!(
    simple_square_idx,
    simple_by_tier().with_shape(ShapePolicy::Square)
);
index_pir_conformance!(
    simple_lanes4_idx,
    simple_by_tier().with_shape(ShapePolicy::Lanes(4))
);
additive_conformance!(
    frodo_one_add,
    frodo_by_tier().with_shape(ShapePolicy::OnePerRow)
);
additive_conformance!(
    frodo_square_add,
    frodo_by_tier().with_shape(ShapePolicy::Square)
);
additive_conformance!(
    frodo_lanes4_add,
    frodo_by_tier().with_shape(ShapePolicy::Lanes(4))
);
additive_conformance!(
    simple_one_add,
    simple_by_tier().with_shape(ShapePolicy::OnePerRow)
);
additive_conformance!(
    simple_square_add,
    simple_by_tier().with_shape(ShapePolicy::Square)
);
additive_conformance!(
    simple_lanes4_add,
    simple_by_tier().with_shape(ShapePolicy::Lanes(4))
);
linear_answer_conformance!(
    frodo_one_lin,
    frodo_by_tier().with_shape(ShapePolicy::OnePerRow)
);
linear_answer_conformance!(
    frodo_square_lin,
    frodo_by_tier().with_shape(ShapePolicy::Square)
);
linear_answer_conformance!(
    frodo_lanes4_lin,
    frodo_by_tier().with_shape(ShapePolicy::Lanes(4))
);
linear_answer_conformance!(
    simple_one_lin,
    simple_by_tier().with_shape(ShapePolicy::OnePerRow)
);
linear_answer_conformance!(
    simple_square_lin,
    simple_by_tier().with_shape(ShapePolicy::Square)
);
linear_answer_conformance!(
    simple_lanes4_lin,
    simple_by_tier().with_shape(ShapePolicy::Lanes(4))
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

/// DoublePIR (`n = 64`, `kappa = 8` for the tiny suite; the query has at least `64 n = 4096` entries, the
/// reference's lower bound on the database width). Not additive and not linear-answer: the index suite only.
fn small_doublepir() -> DoublePir {
    DoublePir::new(PlainSpace::pow2(9).unwrap())
        .unwrap()
        .with_lwe_dim(256)
}

index_pir_conformance!(doublepir, DoublePir::tiny());
index_pir_conformance!(small_doublepir_idx, small_doublepir());

//! A `WholeRows` store with N < d is refused by the keyword-level plan as well as by the build (review R3).
mod common;
use common::*;
use keyword_pir_catalogue::{assemble, parse_resolved};
use keyword_pir_core::rand_core::SeedableRng;
use keyword_pir_core::{BuildCtx, ConstructionKind, Seed, StoreShape};
use keyword_pir_recipe::Flavor;
use rand_chacha::ChaCha20Rng;

#[test]
fn plan_and_setup_both_fail_below_the_window() {
    let r = registry();
    // pla{eps=4} has a window of 11 cells and one cell per key
    let (_, e) = parse_resolved("wholerows{shape=kpir}(pla{eps=4})", Flavor::Frodo).unwrap();
    let k = assemble(&r, ConstructionKind::Linear, tiny_pir(&r, "frodo"), &e).unwrap();
    let plan = |m: u64| k.plan(&StoreShape { m, value_bytes: 16 });
    for m in [1u64, 5, 10] {
        assert!(plan(m).is_err(), "m = {m}: the plan must refuse N < d");
        let kv = store(usize::try_from(m).unwrap(), 16);
        let mut ctx = BuildCtx::new(Seed::from_u64(7));
        let mut rng = ChaCha20Rng::seed_from_u64(1);
        assert!(k.setup(&kv, &mut ctx, &mut rng).is_err(), "m = {m}: setup");
    }
    for m in [11u64, 600] {
        assert!(plan(m).is_ok(), "m = {m}: N >= d plans as before");
    }
}

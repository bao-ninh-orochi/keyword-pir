//! The testkit's `IndexPir` laws on the toy shape (8, 1). `Caps::CLIENT_KEYS` switches on the keyed variants of
//! S1 and S2 and the law `upload_matches_caps`. The tier is capped at Tiny: the shape holds 64 records, exactly the
//! largest size of the Tiny tier and fewer than the cells of the Small tier.
use keyword_pir_respire::RespirePir;
use keyword_pir_respire::presets::ToyShape;
use keyword_pir_testkit::*;

fn pir() -> RespirePir<ToyShape> {
    RespirePir::<ToyShape>::tiny()
}

index_pir_conformance!(respire_toy, pir(), cap = Tier::Tiny);

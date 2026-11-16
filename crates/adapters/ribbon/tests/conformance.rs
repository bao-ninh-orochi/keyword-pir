//! The testkit conformance macros on the real Ribbon types (D86: this crate owns them).
//!
//! - `Ribbon<u128>` (and `Ribbon<u64>`): `Adapter`, `Windowed` (W1, W2), `UnitWindowed` (U1) and
//!   `SumDecode` (S1, S2) with the M1 twin `mergeable = false`: the coefficients are key dependent,
//!   so the plain Ribbon is not `Mergeable` (D26).
//! - `Ribbon<U256>` and `Ribbon<u32>` (with an explicit load): `Adapter` and `Windowed`; `Ribbon<U256>` also `SumDecode`.
//! - `RibbonLanes<u128>` (and `<u32>`): the lane laws T1 to T4.
//! - `LanePlacement<RibbonLanes<u128>>` under AnyLane and HashLane: the linear-adapter laws L1 to L3.
//!
//! Tiny-profile configurations use `small_f = 8` (D84 (1)).
use keyword_pir_compose::LanePlacement;
use keyword_pir_core::lane::RhoPolicy;
use keyword_pir_ribbon::lane::Lane;
use keyword_pir_ribbon::{Ribbon, RibbonLanes, U256};
use keyword_pir_testkit::*;

fn r128(f: u32) -> Ribbon<u128> {
    Ribbon::<u128>::new(f).unwrap()
}
fn r64(f: u32) -> Ribbon<u64> {
    Ribbon::<u64>::new(f).unwrap()
}

fn r256(f: u32) -> Ribbon<U256> {
    Ribbon::<U256>::new(f).unwrap()
}
/// `beta = 32` has no default load (D80 (3)); 0.8 leaves the narrow band room to fit.
fn r32(f: u32) -> Ribbon<u32> {
    Ribbon::<u32>::with_load(f, 0.8).unwrap()
}

adapter_conformance!(ribbon128, r128(64), small_f = r128(8));
windowed_conformance!(ribbon128_windowed, r128(64), sum_decode = true);
unit_windowed_conformance!(ribbon128_unit, r128(64));
sum_decode_conformance!(
    ribbon128_sum,
    r128(64),
    small_f = r128(8),
    mergeable = false
);

adapter_conformance!(ribbon64, r64(64), small_f = r64(8));
windowed_conformance!(ribbon64_windowed, r64(64), sum_decode = true);
unit_windowed_conformance!(ribbon64_unit, r64(64));
sum_decode_conformance!(ribbon64_sum, r64(64), small_f = r64(8), mergeable = false);

// The catalogue offers `ribbon{beta=256}` (#58): `Ribbon<U256>` and `Ribbon<u32>` are encoded too.
adapter_conformance!(ribbon256, r256(64), small_f = r256(8));
windowed_conformance!(ribbon256_windowed, r256(64), sum_decode = true);
sum_decode_conformance!(
    ribbon256_sum,
    r256(64),
    small_f = r256(8),
    mergeable = false
);
adapter_conformance!(ribbon32, r32(64), small_f = r32(8));
windowed_conformance!(ribbon32_windowed, r32(64), sum_decode = true);

lane_structure_conformance!(
    lanes128,
    RibbonLanes::<u128>::new(),
    digest = |l: &Lane<u128>| format!("{l:?}").into_bytes()
);
lane_structure_conformance!(
    lanes32,
    RibbonLanes::<u32>::new(),
    digest = |l: &Lane<u32>| format!("{l:?}").into_bytes()
);

/// The plan tolerance of the lane suites, per tier (#204). The model matches the built shape at the
/// tiny tier (`m` = 50 and 200: measured drift 0) and within 11 percent at `m` = 2000 and 20 000
/// (measured 0.1095 for the any-lane `rows * lanes`, from the small and heavy tiers); the margins
/// are 0.05 and 0.12. A planner that is off by half in `rho` fails the Small and Heavy tiers (checked with a
/// x1.5 mutant of the `FitSquare` model: `query_bytes` planned 1336, built 808, tolerance 0.12). At the Tiny tier
/// the structure's minimum row count fixes `rho` at `m` = 50 and 200, so no tolerance can see it there.
fn plan_tolerance() -> f64 {
    match Tier::from_env() {
        Tier::Tiny => 0.05,
        Tier::Small | Tier::Heavy => 0.12,
    }
}

type Lp = LanePlacement<RibbonLanes<u128>>;

fn any(f: u32) -> Lp {
    LanePlacement::any_lane(
        RibbonLanes::<u128>::new(),
        4,
        0,
        RhoPolicy::FitSquare { fill: 0.9 },
    )
    .unwrap()
    .with_fingerprint_bits(f)
    .unwrap()
}
fn hash(f: u32) -> Lp {
    LanePlacement::hash_lane(
        RibbonLanes::<u128>::new(),
        4,
        RhoPolicy::TargetLoadNoBump {
            load: 0.6,
            step: 0.1,
            max_retries: 30,
        },
    )
    .unwrap()
    .with_fingerprint_bits(f)
    .unwrap()
}

linear_adapter_conformance!(
    lane_any,
    any(64),
    small_f = any(8),
    mismatch = hash(64),
    plan_tolerance = plan_tolerance()
);
linear_adapter_conformance!(
    lane_hash,
    hash(64),
    small_f = hash(8),
    mismatch = any(64),
    plan_tolerance = plan_tolerance()
);

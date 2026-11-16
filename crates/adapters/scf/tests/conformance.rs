//! Testkit conformance of `Scf`: Adapter (A1-A9), Partite (P1), PickDecode (K1).
use keyword_pir_scf::{Scf, SegmentRule};
use keyword_pir_testkit::*;

fn scf(arity: u32, bucket: u32, f: u32) -> Scf {
    Scf::new(arity, bucket, f, SegmentRule::Pow2AtMostLoad(0.9)).unwrap()
}

adapter_conformance!(
    scf4,
    scf(4, 1, 32),
    small_f = scf(4, 1, 8),
    mismatch = scf(3, 1, 32)
);
adapter_conformance!(
    scf3,
    scf(3, 1, 32),
    small_f = scf(3, 1, 8),
    mismatch = scf(4, 1, 32)
);
adapter_conformance!(
    scf4_b2,
    scf(4, 2, 32),
    small_f = scf(4, 2, 8),
    mismatch = scf(4, 1, 32)
);
adapter_conformance!(
    scf2_b4,
    scf(2, 4, 32),
    small_f = scf(2, 4, 8),
    mismatch = scf(4, 1, 32)
);
// A second instance at the paper's plaintext width and a longer value (#196): kappa = 9, 32-byte values; the claimed
// `xi_R` is also held to the exact-law window `[xi/4, xi]`.
adapter_conformance!(
    scf4_k9,
    scf(4, 1, 32),
    small_f = scf(4, 1, 8),
    mismatch = scf(3, 1, 32),
    kappa = 9,
    value_len = 32,
    exact_xi = true
);
partite_conformance!(scf4_partite, scf(4, 1, 32));
partite_conformance!(scf3_partite, scf(3, 1, 32));
partite_conformance!(scf4_b2_partite, scf(4, 2, 32));
pick_decode_conformance!(scf4_pick, scf(4, 1, 32), small_f = scf(4, 1, 8));
pick_decode_conformance!(scf3_pick, scf(3, 1, 32), small_f = scf(3, 1, 8));
pick_decode_conformance!(scf4_b2_pick, scf(4, 2, 32), small_f = scf(4, 2, 8));
partite_conformance!(scf2_b4_partite, scf(2, 4, 32));
pick_decode_conformance!(scf2_b4_pick, scf(2, 4, 32), small_f = scf(2, 4, 8));

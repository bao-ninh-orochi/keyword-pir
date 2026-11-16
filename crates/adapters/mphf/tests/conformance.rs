//! Conformance macros of the testkit for every capability `Mphf` declares (both algorithms), and the MockPir
//! compositions.
use keyword_pir_compose::*;
use keyword_pir_mphf::{Mphf, MphfAlgo};
use keyword_pir_testkit::wrappers::Counting;
use keyword_pir_testkit::*;

fn mock() -> Counting<MockPir> {
    Counting::new(MockPir::new(8))
}

macro_rules! suite {
    ($tag:ident, $algo:expr) => {
        mod $tag {
            use super::*;

            fn mp() -> Mphf {
                Mphf::new($algo, 64).unwrap()
            }
            fn mp_small() -> Mphf {
                Mphf::new($algo, 8).unwrap()
            }

            adapter_conformance!(
                adapter,
                mp(),
                small_f = mp_small(),
                mismatch = Mphf::new($algo, 32).unwrap(),
                // The plan models the function at the asymptotic 2.12 / 2.16 bits per key; at the testkit's tiny
                // store the fixed header dominates (63 modelled vs 82 built bytes). `plan_matches_the_built_sizes`
                // in `mphf.rs` checks the exact columns and a finite-size band.
                skip = [(
                    "plan_matches_build",
                    "map_bytes is an asymptotic model; header overhead at tiny m"
                )]
            );
            // A second instance at kappa = 9 and 32-byte values (#196), with the exact-law window on `xi`.
            adapter_conformance!(
                adapter_k9,
                mp(),
                small_f = mp_small(),
                mismatch = Mphf::new($algo, 32).unwrap(),
                kappa = 9,
                value_len = 32,
                exact_xi = true,
                skip = [(
                    "plan_matches_build",
                    "map_bytes is an asymptotic model; header overhead at tiny m"
                )]
            );
            partite_conformance!(partite, mp());
            windowed_conformance!(windowed, mp(), sum_decode = true);
            unit_windowed_conformance!(unit_windowed, mp());
            pick_decode_conformance!(pick_decode, mp(), small_f = mp_small());
            sum_decode_conformance!(sum_decode, mp(), small_f = mp_small());
            mergeable_conformance!(mergeable, mp());

            // The plan models the serialized function at 2.12 / 2.16 bits per key; the keyword suites run at the
            // testkit's store size, where the built function is larger (finite-size overhead), and compose derives
            // the built seed bytes as the `Public` payload minus the modelled `map_bytes`. `plan_tolerance` bounds
            // that drift.
            macro_rules! combo {
                ($name:ident, $ctor:expr) => {
                    keyword_pir_conformance!(
                        $name,
                        $ctor,
                        counters = |r| r.pir().counters(),
                        plan_tolerance = 0.5
                    );
                };
            }
            combo!(generic, GenericReduction::new(mock(), mp()));
            combo!(
                onelane,
                LinearReduction::new(mock(), OneLane::new(mp())).unwrap()
            );
            combo!(
                wholerows_tight,
                LinearReduction::new(mock(), WholeRows::new(mp(), RowShape::Tight, 0).unwrap())
                    .unwrap()
            );
        }
    };
}

suite!(phast, MphfAlgo::Phast);
suite!(fmph, MphfAlgo::Fmph);

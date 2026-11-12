//! The conformance macros (design `08` section 3): one-line wrappers that expand to a `mod $suite` of
//! `#[test]` functions, one per property, each calling a generic check function of [`crate::checks`].
//!
//! ```text
//! use keyword_pir_testkit::*;
//! index_pir_conformance!(mock8, MockPir::new(8));
//! additive_conformance!(mock8_add, MockPir::new(8));
//! adapter_conformance!(bff3, Bff::new(3, 64), small_f = Bff::new(3, 8));
//! ```
//!
//! After the constructor, options are `key = value` pairs: constructor options (`small_f`, `mismatch`,
//! `hand_sum`, `digest`, `inner`, `counters`, `expect`), and knobs (`cap = Tier::Small`, `skip = [(property,
//! reason)]`, `stateful = n`, `seedless`, `secret_free`, `exact_xi`, `empty_store_ok`, `d_max`, `kappa`,
//! `value_len`, `min_store`, `max_support`, `plan_tolerance`). Skips are printed. The tier comes from `KWPIR_TESTKIT_PROFILE`.

/// Set the knobs named in an option list (the rest of the options are read by the macro itself).
#[doc(hidden)]
#[macro_export]
macro_rules! __kp_knobs {
    ($k:ident; [$($o:tt)*]) => { $crate::__kp_knobs_munch!($k; $($o)*); };
}

#[doc(hidden)]
#[macro_export]
macro_rules! __kp_knobs_munch {
    ($k:ident;) => {};
    ($k:ident; cap = $v:expr $(, $($rest:tt)*)?) => {
        $k.tier = $k.tier.min($v);
        $crate::__kp_knobs_munch!($k; $($($rest)*)?);
    };
    ($k:ident; skip = $v:expr $(, $($rest:tt)*)?) => {
        $k.skip.extend($v);
        $crate::__kp_knobs_munch!($k; $($($rest)*)?);
    };
    ($k:ident; stateful = $v:expr $(, $($rest:tt)*)?) => {
        $k.stateful = Some($v);
        $crate::__kp_knobs_munch!($k; $($($rest)*)?);
    };
    ($k:ident; max_support = $v:expr $(, $($rest:tt)*)?) => {
        $k.max_support = Some($v);
        $crate::__kp_knobs_munch!($k; $($($rest)*)?);
    };
    ($k:ident; seedless = $v:expr $(, $($rest:tt)*)?) => {
        $k.seedless = $v;
        $crate::__kp_knobs_munch!($k; $($($rest)*)?);
    };
    ($k:ident; secret_free = $v:expr $(, $($rest:tt)*)?) => {
        $k.secret_free = $v;
        $crate::__kp_knobs_munch!($k; $($($rest)*)?);
    };
    ($k:ident; exact_xi = $v:expr $(, $($rest:tt)*)?) => {
        $k.exact_xi = $v;
        $crate::__kp_knobs_munch!($k; $($($rest)*)?);
    };
    ($k:ident; empty_store_ok = $v:expr $(, $($rest:tt)*)?) => {
        $k.empty_store_ok = $v;
        $crate::__kp_knobs_munch!($k; $($($rest)*)?);
    };
    ($k:ident; d_max = $v:expr $(, $($rest:tt)*)?) => {
        $k.d_max = $v;
        $crate::__kp_knobs_munch!($k; $($($rest)*)?);
    };
    ($k:ident; kappa = $v:expr $(, $($rest:tt)*)?) => {
        $k.kappa = $v;
        $crate::__kp_knobs_munch!($k; $($($rest)*)?);
    };
    ($k:ident; value_len = $v:expr $(, $($rest:tt)*)?) => {
        $k.value_len = $v;
        $crate::__kp_knobs_munch!($k; $($($rest)*)?);
    };
    ($k:ident; plan_tolerance = $v:expr $(, $($rest:tt)*)?) => {
        $k.plan_tolerance = $v;
        $crate::__kp_knobs_munch!($k; $($($rest)*)?);
    };
    ($k:ident; min_store = $v:expr $(, $($rest:tt)*)?) => {
        $k.min_store = $v;
        $crate::__kp_knobs_munch!($k; $($($rest)*)?);
    };
    // Options the macro reads itself: skipped here.
    ($k:ident; $other:ident = $v:expr $(, $($rest:tt)*)?) => {
        $crate::__kp_knobs_munch!($k; $($($rest)*)?);
    };
}

/// One test function: `__kp_case!([options], property, |k| check_expression_using_k)`.
#[doc(hidden)]
#[macro_export]
macro_rules! __kp_case {
    ($opts:tt, $prop:ident, |$k:ident| $body:expr) => {
        #[test]
        fn $prop() {
            #[allow(unused_mut)]
            let mut $k = $crate::Knobs::new(module_path!(), $crate::Tier::Heavy);
            $crate::__kp_knobs!($k; $opts);
            if $k.skip_note(stringify!($prop)) {
                return;
            }
            let result: $crate::Check = $body;
            if let Err(f) = result {
                panic!("{f}");
            }
        }
    };
}

/// Find an option by key: `Some(value)` or `None`.
#[doc(hidden)]
#[macro_export]
macro_rules! __kp_find_small_f {
    () => { None };
    (small_f = $v:expr $(, $($rest:tt)*)?) => { Some($v) };
    ($o:ident = $v:expr $(, $($rest:tt)*)?) => { $crate::__kp_find_small_f!($($($rest)*)?) };
}

#[doc(hidden)]
#[macro_export]
macro_rules! __kp_find_mismatch {
    () => { None };
    (mismatch = $v:expr $(, $($rest:tt)*)?) => { Some($v) };
    ($o:ident = $v:expr $(, $($rest:tt)*)?) => { $crate::__kp_find_mismatch!($($($rest)*)?) };
}

#[doc(hidden)]
#[macro_export]
macro_rules! __kp_sbf {
    ($p:expr, $k:expr;) => { $crate::checks::additive::sum_before_finalize($p, $k, None) };
    ($p:expr, $k:expr; hand_sum = $v:expr $(, $($rest:tt)*)?) => {
        $crate::checks::additive::sum_before_finalize($p, $k, Some(&$v))
    };
    ($p:expr, $k:expr; $o:ident = $v:expr $(, $($rest:tt)*)?) => {
        $crate::__kp_sbf!($p, $k; $($($rest)*)?)
    };
}

#[doc(hidden)]
#[macro_export]
macro_rules! __kp_counters {
    ($r:expr;) => { None };
    ($r:expr; counters = $v:expr $(, $($rest:tt)*)?) => { Some($crate::checks::keyword::apply($r, $v)) };
    ($r:expr; $o:ident = $v:expr $(, $($rest:tt)*)?) => { $crate::__kp_counters!($r; $($($rest)*)?) };
}

#[doc(hidden)]
#[macro_export]
macro_rules! __kp_bounds {
    ($r:expr, $k:expr;) => { $crate::checks::keyword::bounds_formula($r, $k, None) };
    ($r:expr, $k:expr; expect = $v:expr $(, $($rest:tt)*)?) => {
        $crate::checks::keyword::bounds_formula($r, $k, Some(&$v))
    };
    ($r:expr, $k:expr; $o:ident = $v:expr $(, $($rest:tt)*)?) => {
        $crate::__kp_bounds!($r, $k; $($($rest)*)?)
    };
}

/// Emit the W2 test iff `sum_decode = true` is among the options.
#[doc(hidden)]
#[macro_export]
macro_rules! __kp_w2 {
    ($opts:tt, $ctor:expr;) => {};
    ($opts:tt, $ctor:expr; sum_decode = true $(, $($rest:tt)*)?) => {
        $crate::__kp_case!($opts, windowed_w2, |k| $crate::checks::capability::windowed_w2(&$ctor, &k));
    };
    ($opts:tt, $ctor:expr; $o:ident = $v:expr $(, $($rest:tt)*)?) => {
        $crate::__kp_w2!($opts, $ctor; $($($rest)*)?);
    };
}

/// Emit the M1 twin iff `mergeable = false` is among the options.
#[doc(hidden)]
#[macro_export]
macro_rules! __kp_twin {
    ($opts:tt, $ctor:expr;) => {};
    ($opts:tt, $ctor:expr; mergeable = false $(, $($rest:tt)*)?) => {
        $crate::__kp_case!($opts, not_mergeable_has_nonunit, |k| $crate::checks::capability::not_mergeable_has_nonunit(&$ctor, &k));
    };
    ($opts:tt, $ctor:expr; $o:ident = $v:expr $(, $($rest:tt)*)?) => {
        $crate::__kp_twin!($opts, $ctor; $($($rest)*)?);
    };
}

/// The laws of `IndexPir` (08 section 3): `roundtrip`, `edge_errors`, `setup_is_pure`,
/// `client_secrets_from_rng_only`, `wire`, `state_single_use`, `server_pure`, `query_shape_independent`,
/// `stateful_budget`, `metadata_total`, `plan_matches_pp`, `client_init_ok`.
#[macro_export]
macro_rules! index_pir_conformance {
    ($suite:ident, $ctor:expr $(, $($opts:tt)*)?) => {
        mod $suite {
            #[allow(unused_imports)]
            use super::*;
            $crate::__kp_case!([$($($opts)*)?], roundtrip, |k| $crate::checks::index_pir::roundtrip(&$ctor, &k));
            $crate::__kp_case!([$($($opts)*)?], edge_errors, |k| $crate::checks::index_pir::edge_errors(&$ctor, &k));
            $crate::__kp_case!([$($($opts)*)?], setup_is_pure, |k| $crate::checks::index_pir::setup_is_pure(&$ctor, &k));
            $crate::__kp_case!([$($($opts)*)?], client_secrets_from_rng_only, |k| $crate::checks::index_pir::client_secrets_from_rng_only(&$ctor, &k));
            $crate::__kp_case!([$($($opts)*)?], wire, |k| $crate::checks::index_pir::wire(&$ctor, &k));
            $crate::__kp_case!([$($($opts)*)?], state_single_use, |k| $crate::checks::index_pir::state_single_use(&$ctor, &k));
            $crate::__kp_case!([$($($opts)*)?], server_pure, |k| $crate::checks::index_pir::server_pure(&$ctor, &k));
            $crate::__kp_case!([$($($opts)*)?], query_shape_independent, |k| $crate::checks::index_pir::query_shape_independent(&$ctor, &k));
            $crate::__kp_case!([$($($opts)*)?], stateful_budget, |k| $crate::checks::index_pir::stateful_budget(&$ctor, &k));
            $crate::__kp_case!([$($($opts)*)?], metadata_total, |k| $crate::checks::index_pir::metadata_total(&$ctor, &k));
            $crate::__kp_case!([$($($opts)*)?], plan_matches_pp, |k| $crate::checks::index_pir::plan_matches_pp(&$ctor, &k));
            $crate::__kp_case!([$($($opts)*)?], client_init_ok, |k| $crate::checks::index_pir::client_init_ok(&$ctor, &k));
        }
    };
}

/// The laws of `AdditivePir`: `answer_eq_finalize`, `agg_sum`, `d_one`, `order_free`, `sum_before_finalize`
/// (with the `hand_sum = fn(&Answer, &Answer) -> Answer` hook of RLWE-like PIRs), `alignment`, `sizes_match`,
/// `sum_bound`, `available`.
#[macro_export]
macro_rules! additive_conformance {
    ($suite:ident, $ctor:expr $(, $($opts:tt)*)?) => {
        mod $suite {
            #[allow(unused_imports)]
            use super::*;
            $crate::__kp_case!([$($($opts)*)?], answer_eq_finalize, |k| $crate::checks::additive::answer_eq_finalize(&$ctor, &k));
            $crate::__kp_case!([$($($opts)*)?], agg_sum, |k| $crate::checks::additive::agg_sum(&$ctor, &k));
            $crate::__kp_case!([$($($opts)*)?], d_one, |k| $crate::checks::additive::d_one(&$ctor, &k));
            $crate::__kp_case!([$($($opts)*)?], order_free, |k| $crate::checks::additive::order_free(&$ctor, &k));
            $crate::__kp_case!([$($($opts)*)?], sum_before_finalize, |k| $crate::__kp_sbf!(&$ctor, &k; $($($opts)*)?));
            $crate::__kp_case!([$($($opts)*)?], alignment, |k| $crate::checks::additive::alignment(&$ctor, &k));
            $crate::__kp_case!([$($($opts)*)?], sizes_match, |k| $crate::checks::additive::sizes_match(&$ctor, &k));
            $crate::__kp_case!([$($($opts)*)?], sum_bound, |k| $crate::checks::additive::sum_bound(&$ctor, &k));
            $crate::__kp_case!([$($($opts)*)?], available, |k| $crate::checks::additive::available(&$ctor, &k));
        }
    };
}

/// The laws of `LinearAnswerPir`: `matvec`, `setup_law`, `unit_is_row`, `coefficient_range`,
/// `sparse_normal_form`, `query_len_support_independent`, `edge_values`, `bound_all_columns`.
#[macro_export]
macro_rules! linear_answer_conformance {
    ($suite:ident, $ctor:expr $(, $($opts:tt)*)?) => {
        mod $suite {
            #[allow(unused_imports)]
            use super::*;
            $crate::__kp_case!([$($($opts)*)?], matvec, |k| $crate::checks::linear::matvec(&$ctor, &k));
            $crate::__kp_case!([$($($opts)*)?], setup_law, |k| $crate::checks::linear::setup_law(&$ctor, &k));
            $crate::__kp_case!([$($($opts)*)?], unit_is_row, |k| $crate::checks::linear::unit_is_row(&$ctor, &k));
            $crate::__kp_case!([$($($opts)*)?], coefficient_range, |k| $crate::checks::linear::coefficient_range(&$ctor, &k));
            $crate::__kp_case!([$($($opts)*)?], sparse_normal_form, |k| $crate::checks::linear::sparse_normal_form(&$ctor, &k));
            $crate::__kp_case!([$($($opts)*)?], query_len_support_independent, |k| $crate::checks::linear::query_len_support_independent(&$ctor, &k));
            $crate::__kp_case!([$($($opts)*)?], edge_values, |k| $crate::checks::linear::edge_values(&$ctor, &k));
            $crate::__kp_case!([$($($opts)*)?], bound_all_columns, |k| $crate::checks::linear::bound_all_columns(&$ctor, &k));
        }
    };
}

/// The invariants of `Adapter`: `present_decode`, `absent_fp_rate` (option `small_f`), `public_only`,
/// `deterministic`, `locate_total`, `plan_matches_build`, `edge_stores`, `no_panic_lite`, `config_mismatch`
/// (option `mismatch`).
#[macro_export]
macro_rules! adapter_conformance {
    ($suite:ident, $ctor:expr $(, $($opts:tt)*)?) => {
        mod $suite {
            #[allow(unused_imports)]
            use super::*;
            $crate::__kp_case!([$($($opts)*)?], present_decode, |k| $crate::checks::adapter::present_decode(&$ctor, &k));
            $crate::__kp_case!([$($($opts)*)?], absent_fp_rate, |k| {
                let small = $crate::__kp_find_small_f!($($($opts)*)?);
                $crate::checks::adapter::absent_fp_rate(&$ctor, small.as_ref(), &k)
            });
            $crate::__kp_case!([$($($opts)*)?], public_only, |k| $crate::checks::adapter::public_only(&$ctor, &$ctor, &k));
            $crate::__kp_case!([$($($opts)*)?], deterministic, |k| $crate::checks::adapter::deterministic(&$ctor, &k));
            $crate::__kp_case!([$($($opts)*)?], locate_total, |k| $crate::checks::adapter::locate_total(&$ctor, &k));
            $crate::__kp_case!([$($($opts)*)?], plan_matches_build, |k| $crate::checks::adapter::plan_matches_build(&$ctor, &k));
            $crate::__kp_case!([$($($opts)*)?], edge_stores, |k| $crate::checks::adapter::edge_stores(&$ctor, &k));
            $crate::__kp_case!([$($($opts)*)?], no_panic_lite, |k| $crate::checks::adapter::no_panic_lite(&$ctor, &k));
            $crate::__kp_case!([$($($opts)*)?], config_mismatch, |k| {
                let other = $crate::__kp_find_mismatch!($($($opts)*)?);
                $crate::checks::adapter::config_mismatch(&$ctor, other.as_ref(), &k)
            });
        }
    };
}

/// P1 for `Partite` adapters.
#[macro_export]
macro_rules! partite_conformance {
    ($suite:ident, $ctor:expr $(, $($opts:tt)*)?) => {
        mod $suite {
            #[allow(unused_imports)]
            use super::*;
            $crate::__kp_case!([$($($opts)*)?], partite, |k| $crate::checks::capability::partite(&$ctor, &k));
        }
    };
}

/// W1 (and W2 with `sum_decode = true`) for `Windowed` adapters.
#[macro_export]
macro_rules! windowed_conformance {
    ($suite:ident, $ctor:expr $(, $($opts:tt)*)?) => {
        mod $suite {
            #[allow(unused_imports)]
            use super::*;
            $crate::__kp_case!([$($($opts)*)?], windowed, |k| $crate::checks::capability::windowed(&$ctor, &k));
            $crate::__kp_w2!([$($($opts)*)?], $ctor; $($($opts)*)?);
        }
    };
}

/// U1 for `UnitWindowed` adapters.
#[macro_export]
macro_rules! unit_windowed_conformance {
    ($suite:ident, $ctor:expr $(, $($opts:tt)*)?) => {
        mod $suite {
            #[allow(unused_imports)]
            use super::*;
            $crate::__kp_case!([$($($opts)*)?], unit_windowed, |k| $crate::checks::capability::unit_windowed(&$ctor, &k));
        }
    };
}

/// K1 for `PickDecode` adapters (option `small_f`).
#[macro_export]
macro_rules! pick_decode_conformance {
    ($suite:ident, $ctor:expr $(, $($opts:tt)*)?) => {
        mod $suite {
            #[allow(unused_imports)]
            use super::*;
            $crate::__kp_case!([$($($opts)*)?], pick_decode, |k| {
                let small = $crate::__kp_find_small_f!($($($opts)*)?);
                $crate::checks::capability::pick_decode(&$ctor, small.as_ref(), &k)
            });
        }
    };
}

/// S1, S2 for `SumDecode` adapters (option `small_f`); `mergeable = false` adds the M1 twin.
#[macro_export]
macro_rules! sum_decode_conformance {
    ($suite:ident, $ctor:expr $(, $($opts:tt)*)?) => {
        mod $suite {
            #[allow(unused_imports)]
            use super::*;
            $crate::__kp_case!([$($($opts)*)?], sum_decode, |k| {
                let small = $crate::__kp_find_small_f!($($($opts)*)?);
                $crate::checks::capability::sum_decode(&$ctor, small.as_ref(), &k)
            });
            $crate::__kp_twin!([$($($opts)*)?], $ctor; $($($opts)*)?);
        }
    };
}

/// M1 for `Mergeable` adapters.
#[macro_export]
macro_rules! mergeable_conformance {
    ($suite:ident, $ctor:expr $(, $($opts:tt)*)?) => {
        mod $suite {
            #[allow(unused_imports)]
            use super::*;
            $crate::__kp_case!([$($($opts)*)?], mergeable, |k| $crate::checks::capability::mergeable(&$ctor, &k));
        }
    };
}

/// L1, L2 for `LinearAdapter`s (options `small_f`, `mismatch`, `max_support`).
#[macro_export]
macro_rules! linear_adapter_conformance {
    ($suite:ident, $ctor:expr $(, $($opts:tt)*)?) => {
        mod $suite {
            #[allow(unused_imports)]
            use super::*;
            $crate::__kp_case!([$($($opts)*)?], geometry_and_support, |k| $crate::checks::linear_adapter::geometry_and_support(&$ctor, &k));
            $crate::__kp_case!([$($($opts)*)?], present_decode, |k| $crate::checks::linear_adapter::present_decode(&$ctor, &k));
            $crate::__kp_case!([$($($opts)*)?], absent_fp_rate, |k| {
                let small = $crate::__kp_find_small_f!($($($opts)*)?);
                $crate::checks::linear_adapter::absent_fp_rate(&$ctor, small.as_ref(), &k)
            });
            $crate::__kp_case!([$($($opts)*)?], deterministic, |k| $crate::checks::linear_adapter::deterministic(&$ctor, &k));
            $crate::__kp_case!([$($($opts)*)?], config_mismatch, |k| {
                let other = $crate::__kp_find_mismatch!($($($opts)*)?);
                $crate::checks::linear_adapter::config_mismatch(&$ctor, other.as_ref(), &k)
            });
            $crate::__kp_case!([$($($opts)*)?], plan_matches_build, |k| $crate::checks::linear_adapter::plan_matches_build(&$ctor, &k));
        }
    };
}

/// T1-T4 for `LaneStructure`s; `digest = |lane| bytes` is required (a digest of a lane for T1).
#[macro_export]
macro_rules! lane_structure_conformance {
    ($suite:ident, $ctor:expr, digest = $digest:expr $(, $($opts:tt)*)?) => {
        mod $suite {
            #[allow(unused_imports)]
            use super::*;
            $crate::__kp_case!([$($($opts)*)?], reject_leaves_lane, |k| $crate::checks::lane_structure::reject_leaves_lane(&$ctor, &$digest, &k));
            $crate::__kp_case!([$($($opts)*)?], solve_satisfies, |k| $crate::checks::lane_structure::solve_satisfies(&$ctor, &k));
            $crate::__kp_case!([$($($opts)*)?], first_and_full, |k| $crate::checks::lane_structure::first_and_full(&$ctor, &k));
            $crate::__kp_case!([$($($opts)*)?], order_independent, |k| $crate::checks::lane_structure::order_independent(&$ctor, &k));
        }
    };
}

/// The compilers. `compiler_conformance!(suite, compiled, inner = inner, kind = interleave | stack)` checks that
/// the compiled adapter decodes like the inner one; `kind = onelane, inner_pp = |pp| &pp.inner` also recomputes
/// `x`; `kind = wholerows, stride = |pp| u64::from(pp.stride)` checks that every window fits its row;
/// `kind = laneplacement` checks decoding through the naive product. The compose crate holds the compiler
/// types, so the testkit only needs core traits (D84 (2)).
#[macro_export]
macro_rules! compiler_conformance {
    ($suite:ident, $ctor:expr, inner = $inner:expr, kind = interleave $(, $($opts:tt)*)?) => {
        mod $suite {
            #[allow(unused_imports)]
            use super::*;
            $crate::__kp_case!([$($($opts)*)?], decodes_like_inner, |k| $crate::checks::compiler::decodes_like_inner(&$ctor, &$inner, &k));
        }
    };
    ($suite:ident, $ctor:expr, inner = $inner:expr, kind = stack $(, $($opts:tt)*)?) => {
        mod $suite {
            #[allow(unused_imports)]
            use super::*;
            $crate::__kp_case!([$($($opts)*)?], decodes_like_inner, |k| $crate::checks::compiler::decodes_like_inner(&$ctor, &$inner, &k));
        }
    };
    ($suite:ident, $ctor:expr, inner = $inner:expr, kind = onelane, inner_pp = $f:expr $(, $($opts:tt)*)?) => {
        mod $suite {
            #[allow(unused_imports)]
            use super::*;
            $crate::__kp_case!([$($($opts)*)?], onelane_matches_inner, |k| $crate::checks::compiler::onelane_matches_inner(&$ctor, &$inner, &$f, &k));
            $crate::__kp_case!([$($($opts)*)?], linear_decodes, |k| $crate::checks::compiler::linear_decodes(&$ctor, &k));
        }
    };
    ($suite:ident, $ctor:expr, inner = $inner:expr, kind = wholerows, stride = $f:expr $(, $($opts:tt)*)?) => {
        mod $suite {
            #[allow(unused_imports)]
            use super::*;
            $crate::__kp_case!([$($($opts)*)?], wholerows_window, |k| $crate::checks::compiler::wholerows_window(&$ctor, &$inner, &$f, &k));
            $crate::__kp_case!([$($($opts)*)?], linear_decodes, |k| $crate::checks::compiler::linear_decodes(&$ctor, &k));
        }
    };
    ($suite:ident, $ctor:expr, kind = laneplacement $(, $($opts:tt)*)?) => {
        mod $suite {
            #[allow(unused_imports)]
            use super::*;
            $crate::__kp_case!([$($($opts)*)?], linear_decodes, |k| $crate::checks::compiler::linear_decodes(&$ctor, &k));
        }
    };
}

/// The laws of a keyword PIR (any of the four reductions): `e2e`, `costs_match_wire` (option `counters = |r|
/// r.pir().counters()`), `plan_vs_built`, `bounds_formula` (option `expect = |pp, bounds| Ok(())`),
/// `transcript_deterministic`, `setup_is_pure` (S1), `query_shape_independent`, `client_from_bytes`,
/// `absent_never_panics`. The reductions come from `keyword-pir-compose`, so the suites live in compose's tests.
#[macro_export]
macro_rules! keyword_pir_conformance {
    ($suite:ident, $ctor:expr $(, $($opts:tt)*)?) => {
        mod $suite {
            #[allow(unused_imports)]
            use super::*;
            $crate::__kp_case!([$($($opts)*)?], e2e, |k| $crate::checks::keyword::e2e(&$ctor, &k));
            $crate::__kp_case!([$($($opts)*)?], costs_match_wire, |k| {
                let r = $ctor;
                let c = $crate::__kp_counters!(&r; $($($opts)*)?);
                $crate::checks::keyword::costs_match_wire(&r, &k, c)
            });
            $crate::__kp_case!([$($($opts)*)?], plan_vs_built, |k| $crate::checks::keyword::plan_vs_built(&$ctor, &k));
            $crate::__kp_case!([$($($opts)*)?], bounds_formula, |k| $crate::__kp_bounds!(&$ctor, &k; $($($opts)*)?));
            $crate::__kp_case!([$($($opts)*)?], transcript_deterministic, |k| $crate::checks::keyword::transcript_deterministic(&$ctor, &k));
            $crate::__kp_case!([$($($opts)*)?], setup_is_pure, |k| $crate::checks::keyword::setup_is_pure(&$ctor, &k));
            $crate::__kp_case!([$($($opts)*)?], query_shape_independent, |k| $crate::checks::keyword::query_shape_independent(&$ctor, &k));
            $crate::__kp_case!([$($($opts)*)?], client_from_bytes, |k| $crate::checks::keyword::client_from_bytes(&$ctor, &k));
            $crate::__kp_case!([$($($opts)*)?], absent_never_panics, |k| $crate::checks::keyword::absent_never_panics(&$ctor, &k));
        }
    };
}

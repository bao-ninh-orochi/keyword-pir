//! The `declare_*!` macros (D32, D33): one declaration per plugin type, expanding to a module with
//! `entry()` and `register()` and the four layers that keep capability flags from lying.
//!
//! 1. **Over-claiming is a compile error.** `caps: [Additive]` expands to a bound check
//!    `fn need<T: AdditivePir>()` at the concrete `ty:`.
//! 2. **Under-claiming is a test failure.** The generated test `declared_caps_equal_probed_caps` compares the
//!    declared flags with the autoref probe of the concrete type (`crate::probe`).
//! 3. **Behaviour is tested.** `conformance: [index_pir_conformance as suite, ..]` invokes the named testkit
//!    macros at the call site, which resolves them (the registry itself does not depend on the testkit).
//! 4. **Matrix versus reality** is the catalogue's `matrix_agrees_with_erased_build` (PR 10).
//!
//! The over-claim control for the macro itself: `MockIndexOnly` is only an `IndexPir`, so declaring `Additive`
//! for it does not compile; declaring nothing does.
//!
//! ```
//! use keyword_pir_registry::*;
//! use keyword_pir_testkit::MockIndexOnly;
//! declare_index_pir! {
//!     module: ok_decl, ty: MockIndexOnly,
//!     id: "x", name: "x", maturity: Maturity::InsecureTest, cites: &[], summary: "", notes: "", crate_name: "x",
//!     caps: [], flags: keyword_pir_registry::kp_core::Caps::NONE, serves: ShapeSupport::ALL,
//!     params: &[], plan: |_, _| Err(keyword_pir_registry::kp_core::Error::unsupported("plan")), build: None,
//!     ctor: MockIndexOnly::new(8),
//!     conformance: [],
//! }
//! fn main() {}
//! ```
//!
//! ```compile_fail
//! use keyword_pir_registry::*;
//! use keyword_pir_testkit::MockIndexOnly;
//! declare_index_pir! {
//!     module: bad_decl, ty: MockIndexOnly,
//!     id: "x", name: "x", maturity: Maturity::InsecureTest, cites: &[], summary: "", notes: "", crate_name: "x",
//!     caps: [Additive], flags: keyword_pir_registry::kp_core::Caps::NONE, serves: ShapeSupport::ALL,
//!     params: &[], plan: |_, _| Err(keyword_pir_registry::kp_core::Error::unsupported("plan")), build: None,
//!     ctor: MockIndexOnly::new(8),
//!     conformance: [],
//! }
//! fn main() {}
//! ```
//!
//! A capability name the macro does not know is a clear error, not "no rules expected the token":
//!
//! ```compile_fail
//! use keyword_pir_registry::*;
//! use keyword_pir_testkit::MockIndexOnly;
//! declare_index_pir! {
//!     module: bad_decl, ty: MockIndexOnly,
//!     id: "x", name: "x", maturity: Maturity::InsecureTest, cites: &[], summary: "", notes: "", crate_name: "x",
//!     caps: [Foo], flags: keyword_pir_registry::kp_core::Caps::NONE, serves: ShapeSupport::ALL,
//!     params: &[], plan: |_, _| Err(keyword_pir_registry::kp_core::Error::unsupported("plan")), build: None,
//!     ctor: MockIndexOnly::new(8),
//!     conformance: [],
//! }
//! fn main() {}
//! ```
//!
//! Layer 3 is checked too: the generated test `conformance_covers_declared_caps` asks that every declared
//! capability has its suite in `conformance: [..]` (`partite_conformance`, `sum_decode_conformance`,
//! `additive_conformance`, ..), or is named in the optional `covered_elsewhere: [Cap => "where it runs"]`.
//!
//! The over-claim control for the language rule behind it compiles when the declaration is right and must fail when it is not:
//!
//! ```
//! use keyword_pir_registry::*;
//! use keyword_pir_core::*;
//! fn check<T: AdditivePir>() {}
//! fn right<P: AdditivePir>() { check::<P>() }
//! ```
//!
//! ```compile_fail
//! use keyword_pir_registry::*;
//! use keyword_pir_core::*;
//! // `caps: [Additive]` on a type that is only an IndexPir expands to this bound check:
//! fn need<T: AdditivePir>() {}
//! fn over_claim<P: IndexPir>() { need::<P>() }
//! ```

#[doc(hidden)]
#[macro_export]
macro_rules! __kp_acap {
    (Partite) => {
        $crate::AdapterCaps::PARTITE
    };
    (Windowed) => {
        $crate::AdapterCaps::WINDOWED
    };
    (UnitWindowed) => {
        $crate::AdapterCaps::UNIT_WINDOWED
    };
    (PickDecode) => {
        $crate::AdapterCaps::PICK_DECODE
    };
    (SumDecode) => {
        $crate::AdapterCaps::SUM_DECODE
    };
    (Mergeable) => {
        $crate::AdapterCaps::MERGEABLE
    };
    ($other:tt) => {
        compile_error!(concat!(
            "unknown adapter capability `",
            stringify!($other),
            "`; expected one of Partite, Windowed, UnitWindowed, PickDecode, SumDecode, Mergeable"
        ))
    };
}

/// The testkit suite that covers an adapter capability (layer 3).
#[doc(hidden)]
#[macro_export]
macro_rules! __kp_asuite {
    (Partite) => {
        "partite_conformance"
    };
    (Windowed) => {
        "windowed_conformance"
    };
    (UnitWindowed) => {
        "unit_windowed_conformance"
    };
    (PickDecode) => {
        "pick_decode_conformance"
    };
    (SumDecode) => {
        "sum_decode_conformance"
    };
    (Mergeable) => {
        "mergeable_conformance"
    };
    ($other:tt) => {
        ""
    };
}

#[doc(hidden)]
#[macro_export]
macro_rules! __kp_acaps {
    ($($c:ident),* $(,)?) => { $crate::AdapterCaps::NONE $(.union($crate::__kp_acap!($c)))* };
}

#[doc(hidden)]
#[macro_export]
macro_rules! __kp_acap_bound {
    ($ty:ty, Partite) => {{
        fn need<T: $crate::kp_core::Partite>() {}
        need::<$ty>();
    }};
    ($ty:ty, Windowed) => {{
        fn need<T: $crate::kp_core::Windowed>() {}
        need::<$ty>();
    }};
    ($ty:ty, UnitWindowed) => {{
        fn need<T: $crate::kp_core::UnitWindowed>() {}
        need::<$ty>();
    }};
    ($ty:ty, PickDecode) => {{
        fn need<T: $crate::kp_core::PickDecode>() {}
        need::<$ty>();
    }};
    ($ty:ty, SumDecode) => {{
        fn need<T: $crate::kp_core::SumDecode>() {}
        need::<$ty>();
    }};
    ($ty:ty, Mergeable) => {{
        fn need<T: $crate::kp_core::Mergeable>() {}
        need::<$ty>();
    }};
    ($ty:ty, $other:tt) => {
        compile_error!(concat!(
            "unknown adapter capability `",
            stringify!($other),
            "`; expected one of Partite, Windowed, UnitWindowed, PickDecode, SumDecode, Mergeable"
        ));
    };
}

#[doc(hidden)]
#[macro_export]
macro_rules! __kp_acaps_tt {
    ([$($c:ident),* $(,)?]) => { $crate::__kp_acaps!($($c),*) };
}

#[doc(hidden)]
#[macro_export]
macro_rules! __kp_bounds_all {
    ($ty:ty; [$($c:ident),* $(,)?]) => { $($crate::__kp_acap_bound!($ty, $c);)* };
}

#[doc(hidden)]
#[macro_export]
macro_rules! __kp_pcap {
    (Additive) => {
        $crate::kp_core::Caps::ADDITIVE
    };
    (LinearAnswer) => {
        $crate::kp_core::Caps::LINEAR_ANSWER
    };
    ($other:tt) => {
        compile_error!(concat!(
            "unknown PIR capability `",
            stringify!($other),
            "`; expected one of Additive, LinearAnswer"
        ))
    };
}

/// The testkit suite that covers a PIR capability (layer 3).
#[doc(hidden)]
#[macro_export]
macro_rules! __kp_psuite {
    (Additive) => {
        "additive_conformance"
    };
    (LinearAnswer) => {
        "linear_answer_conformance"
    };
    ($other:tt) => {
        ""
    };
}

#[doc(hidden)]
#[macro_export]
macro_rules! __kp_pcap_bound {
    ($ty:ty, Additive) => {{
        fn need<T: $crate::kp_core::AdditivePir>() {}
        need::<$ty>();
    }};
    ($ty:ty, LinearAnswer) => {{
        fn need<T: $crate::kp_core::LinearAnswerPir>() {}
        need::<$ty>();
    }};
    ($ty:ty, $other:tt) => {
        compile_error!(concat!(
            "unknown PIR capability `",
            stringify!($other),
            "`; expected one of Additive, LinearAnswer"
        ));
    };
}

#[doc(hidden)]
#[macro_export]
macro_rules! __kp_shape {
    (Probe) => {
        $crate::AdapterShape::Probe
    };
    (Linear) => {
        $crate::AdapterShape::Linear
    };
    (LaneStructure) => {
        $crate::AdapterShape::LaneStructure
    };
    ($other:tt) => {
        compile_error!(concat!(
            "unknown adapter shape `",
            stringify!($other),
            "`; expected one of Probe, Linear, LaneStructure"
        ))
    };
}

#[doc(hidden)]
#[macro_export]
macro_rules! __kp_shape_bound {
    ($ty:ty, Probe) => {{
        fn need<T: $crate::kp_core::Adapter>() {}
        need::<$ty>();
    }};
    ($ty:ty, Linear) => {{
        fn need<T: $crate::kp_core::LinearAdapter>() {}
        need::<$ty>();
    }};
    ($ty:ty, LaneStructure) => {{
        fn need<T: $crate::kp_core::lane::LaneStructure>() {}
        need::<$ty>();
    }};
    ($ty:ty, $other:tt) => {
        compile_error!(concat!(
            "unknown adapter shape `",
            stringify!($other),
            "`; expected one of Probe, Linear, LaneStructure"
        ));
    };
}

/// Layer 3, enforced: every declared capability has its conformance suite in the `conformance` list, or is named in
/// `covered_elsewhere` with the place that runs it. `need` holds `(capability, suite)` pairs.
#[doc(hidden)]
#[macro_export]
macro_rules! __kp_conformance_covers {
    ($id:expr, listed: [$($conf:ident),*], elsewhere: [$($ecap:ident => $ewhere:expr),*], need: [$(($cap:expr, $suite:expr)),*]) => {{
        let listed: &[&str] = &[$(stringify!($conf)),*];
        let elsewhere: &[(&str, &str)] = &[$((stringify!($ecap), $ewhere)),*];
        let need: &[(&str, &str)] = &[$(($cap, $suite)),*];
        for &(cap, suite) in need {
            assert!(
                listed.contains(&suite) || elsewhere.iter().any(|(c, w)| *c == cap && !w.is_empty()),
                "`{}` declares `{}` but its conformance list lacks `{}`: add the suite, or name the test that runs \
                 it in `covered_elsewhere: [{} => \"..\"]`",
                $id, cap, suite, cap
            );
        }
        let declared: &[&str] = &[$($cap),*];
        for (cap, _) in elsewhere {
            assert!(
                declared.contains(cap),
                "`{}` lists `{}` in `covered_elsewhere` but does not declare it", $id, cap
            );
        }
    }};
}

/// Declare an index PIR. Expands to `mod $module { pub fn entry() -> PirEntry; pub fn register(&mut Registry) }`
/// plus tests, and emits the compile-time bound check of every capability in `caps`.
///
/// ```ignore
/// declare_index_pir! {
///     module: mock_decl, ty: MockPir,
///     id: "mock", name: "MockPir", maturity: Maturity::InsecureTest, cites: &[],
///     summary: "exact insecure PIR", notes: "", crate_name: "keyword-pir-testkit",
///     caps: [Additive, LinearAnswer], flags: Caps::NONE, serves: ShapeSupport::ALL,
///     params: &[], plan: |p, s| ..., build: Some(|p| ...),
///     ctor: MockPir::new(8),
///     conformance: [index_pir_conformance as mock_idx],
/// }
/// ```
#[macro_export]
macro_rules! declare_index_pir {
    (
        module: $m:ident, ty: $ty:ty,
        id: $id:expr, name: $name:expr, maturity: $mat:expr, cites: $cites:expr,
        summary: $sum:expr, notes: $notes:expr, crate_name: $cn:expr,
        caps: [$($cap:ident),* $(,)?], flags: $flags:expr, serves: $serves:expr,
        params: $params:expr, plan: $plan:expr, build: $build:expr,
        ctor: $ctor:expr,
        conformance: [$($conf:ident as $suite:ident),* $(,)?]
        $(, covered_elsewhere: [$($ecap:ident => $ewhere:expr),* $(,)?])? $(,)?
    ) => {
        #[doc = concat!("The declaration of `", $id, "`.")]
        #[allow(unused_imports, dead_code)]
        pub mod $m {
            use super::*;

            fn layer1_bounds() {
                { fn need<T: $crate::kp_core::IndexPir>() {} need::<$ty>(); }
                $($crate::__kp_pcap_bound!($ty, $cap);)*
            }

            /// The declared entry.
            pub fn entry() -> $crate::PirEntry {
                $crate::PirEntry {
                    meta: $crate::EntryMeta {
                        id: $id, name: $name, kind: $crate::EntryKind::Pir, maturity: $mat, cites: $cites,
                        summary: $sum, notes: $notes, crate_name: $cn,
                    },
                    caps: $crate::kp_core::Caps::NONE $(.union($crate::__kp_pcap!($cap)))*.union($flags),
                    serves: $serves,
                    params: $params,
                    plan: $plan,
                    build: $build,
                }
            }

            /// Add the entry to a registry.
            pub fn register(r: &mut $crate::Registry) -> $crate::kp_core::Result<()> {
                r.register_pir(entry())
            }

            #[cfg(test)]
            mod layers {
                use super::*;

                #[test]
                fn declared_caps_equal_probed_caps() {
                    if let Err(e) = $crate::check::pir_caps_agree($id, entry().caps, $crate::probe_pir_caps!($ty)) {
                        panic!("{e}");
                    }
                }

                #[test]
                fn conformance_covers_declared_caps() {
                    $crate::__kp_conformance_covers!(
                        $id,
                        listed: [$($conf),*],
                        elsewhere: [$($($ecap => $ewhere),*)?],
                        need: [("IndexPir", "index_pir_conformance") $(, (stringify!($cap), $crate::__kp_psuite!($cap)))*]
                    );
                }

                #[test]
                fn info_caps_equal_declared_caps() {
                    assert_eq!($crate::kp_core::IndexPir::info(&$ctor).caps, entry().caps, "{}", $id);
                }

                #[test]
                fn plan_and_build_are_wired() {
                    let e = entry();
                    let p = $crate::ParamMap::defaults(e.params).expect("every parameter of a PIR needs a default for the conformance instance");
                    let shape = $crate::kp_core::DbShape {
                        cells: 64, width: 2, space: $crate::kp_core::IndexPir::plain_space(&$ctor),
                    };
                    (e.plan)(&p, &shape).expect("plan with default parameters");
                    if let Some(build) = e.build {
                        let d = build(&p).expect("build with default parameters");
                        assert_eq!(d.has_additive(), e.caps.contains($crate::kp_core::Caps::ADDITIVE), "{}", $id);
                        assert_eq!(d.has_linear(), e.caps.contains($crate::kp_core::Caps::LINEAR_ANSWER), "{}", $id);
                        assert_eq!($crate::kp_core::IndexPir::info(&d).caps, e.caps, "{}", $id);
                    }
                }
            }

            #[cfg(test)]
            mod conformance {
                use super::*;
                $($conf!($suite, $ctor);)*
            }
        }
    };
}

/// Declare a leaf adapter (`shape: Probe | Linear | LaneStructure`). Expands to
/// `pub mod $module { pub fn entry() -> AdapterEntry; pub fn register(..) }` plus the layer-1 bound checks (the
/// shape trait and every capability in `caps`) and the layer-2 tests `declared_caps_equal_probed_caps` and
/// `declared_shape_equals_probed_shape`. `flags` carries metadata-only flags (`AdapterCaps::NEEDS_MAP`).
#[macro_export]
macro_rules! declare_adapter {
    (
        module: $m:ident, ty: $ty:ty, shape: $shape:ident,
        id: $id:expr, name: $name:expr, maturity: $mat:expr, cites: $cites:expr,
        summary: $sum:expr, notes: $notes:expr, crate_name: $cn:expr,
        caps: [$($cap:ident),* $(,)?], flags: $flags:expr, lane_twin: $twin:expr,
        decode: $decode:expr, typical_e: $te:expr, pp_r: $pp:expr, probes: $probes:expr, tau: $tau:expr,
        params: $params:expr, build: $build:expr,
        ctor: $ctor:expr,
        conformance: [$($conf:ident as $suite:ident),* $(,)?]
        $(, covered_elsewhere: [$($ecap:ident => $ewhere:expr),* $(,)?])? $(,)?
    ) => {
        #[doc = concat!("The declaration of `", $id, "`.")]
        #[allow(unused_imports, dead_code)]
        pub mod $m {
            use super::*;

            fn layer1_bounds() {
                $crate::__kp_shape_bound!($ty, $shape);
                $($crate::__kp_acap_bound!($ty, $cap);)*
            }

            /// The declared entry.
            pub fn entry() -> $crate::AdapterEntry {
                $crate::AdapterEntry {
                    meta: $crate::EntryMeta {
                        id: $id, name: $name, kind: $crate::EntryKind::Adapter, maturity: $mat, cites: $cites,
                        summary: $sum, notes: $notes, crate_name: $cn,
                    },
                    shape: $crate::__kp_shape!($shape),
                    caps: $crate::__kp_acaps!($($cap),*).union($flags),
                    decode: $decode,
                    typical_e: $te,
                    pp_r: $pp,
                    probes: $probes,
                    tau: $tau,
                    lane_twin: $twin,
                    params: $params,
                    build: $build,
                }
            }

            /// Add the entry to a registry.
            pub fn register(r: &mut $crate::Registry) -> $crate::kp_core::Result<()> {
                r.register_adapter(entry())
            }

            #[cfg(test)]
            mod layers {
                use super::*;

                #[test]
                fn declared_caps_equal_probed_caps() {
                    if let Err(e) = $crate::check::adapter_caps_agree($id, entry().caps, $crate::probe_adapter_caps!($ty)) {
                        panic!("{e}");
                    }
                }

                #[test]
                fn conformance_covers_declared_caps() {
                    $crate::__kp_conformance_covers!(
                        $id,
                        listed: [$($conf),*],
                        elsewhere: [$($($ecap => $ewhere),*)?],
                        need: [$((stringify!($cap), $crate::__kp_asuite!($cap))),*]
                    );
                }

                #[test]
                fn declared_shape_equals_probed_shape() {
                    assert_eq!(Some(entry().shape), $crate::probe_adapter_shape!($ty), "{}", $id);
                }

                #[test]
                fn build_matches_declared() {
                    let e = entry();
                    let p = $crate::ParamMap::defaults(e.params).expect("every parameter needs a default for the conformance instance");
                    let built = (e.build)(&p).expect("build with default parameters");
                    match built {
                        $crate::kp_erased::DynAdapterAny::Probe(a) => {
                            assert_eq!(e.shape, $crate::AdapterShape::Probe);
                            assert_eq!(a.caps().difference($crate::AdapterCaps::NEEDS_MAP), e.caps.difference($crate::AdapterCaps::NEEDS_MAP), "{}", $id);
                            // the declared probe rule and decode kind describe the built adapter
                            assert_eq!(e.probes.eval(&p).map(|d| d as usize), Some(a.erased().probes()), "{}: ProbeRule", $id);
                            match e.decode {
                                $crate::DecodeKind::Pick => assert!(a.caps().contains($crate::AdapterCaps::PICK_DECODE), "{}: DecodeKind::Pick", $id),
                                $crate::DecodeKind::Sum => assert!(a.caps().contains($crate::AdapterCaps::SUM_DECODE), "{}: DecodeKind::Sum", $id),
                                $crate::DecodeKind::LaneSumPick => {}
                            }
                        }
                        $crate::kp_erased::DynAdapterAny::Linear(_) => assert_eq!(e.shape, $crate::AdapterShape::Linear),
                        $crate::kp_erased::DynAdapterAny::Lane(_) => assert_eq!(e.shape, $crate::AdapterShape::LaneStructure),
                    }
                    let _ = &$ctor;
                }
            }

            #[cfg(test)]
            mod conformance {
                use super::*;
                $($conf!($suite, $ctor);)*
            }
        }
    };
}

/// Declare a compiler. `witnesses: [In => Out, ..]` are concrete typed pairs (the compiler applied to a witness
/// adapter). Layer 1: every `In` has the input shape and the `requires` capabilities, every `Out` has the output
/// shape and the `provides` capabilities. Layer 2: for every pair, the probed capabilities of `Out` equal
/// `(probed(In) & preserves) | provides` (the functor rule), and the probed shapes equal `input` and `output`.
#[macro_export]
macro_rules! declare_compiler {
    (
        module: $m:ident,
        id: $id:expr, name: $name:expr, maturity: $mat:expr, cites: $cites:expr,
        summary: $sum:expr, notes: $notes:expr, crate_name: $cn:expr,
        input: $input:ident, output: $output:ident,
        requires: $req:tt, provides: $prov:tt, preserves: $pres:tt,
        predicates: $preds:expr, params: $params:expr, refine: $refine:expr,
        witnesses: [$($win:ty => $wout:ty),+ $(,)?] $(,)?
    ) => {
        #[doc = concat!("The declaration of `", $id, "`.")]
        #[allow(unused_imports, dead_code)]
        pub mod $m {
            use super::*;

            fn layer1_bounds() {
                $(
                    $crate::__kp_shape_bound!($win, $input);
                    $crate::__kp_bounds_all!($win; $req);
                    $crate::__kp_shape_bound!($wout, $output);
                    $crate::__kp_bounds_all!($wout; $prov);
                )+
            }

            /// The declared entry.
            pub fn entry() -> $crate::CompilerEntry {
                $crate::CompilerEntry {
                    meta: $crate::EntryMeta {
                        id: $id, name: $name, kind: $crate::EntryKind::Compiler, maturity: $mat, cites: $cites,
                        summary: $sum, notes: $notes, crate_name: $cn,
                    },
                    sig: $crate::CompilerSig {
                        input: $crate::__kp_shape!($input),
                        requires: $crate::__kp_acaps_tt!($req),
                        predicates: $preds,
                        output: $crate::__kp_shape!($output),
                        provides: $crate::__kp_acaps_tt!($prov),
                        preserves: $crate::__kp_acaps_tt!($pres),
                    },
                    params: $params,
                    refine: $refine,
                }
            }

            /// Add the entry to a registry.
            pub fn register(r: &mut $crate::Registry) -> $crate::kp_core::Result<()> {
                r.register_compiler(entry())
            }

            #[cfg(test)]
            mod layers {
                use super::*;

                #[test]
                fn signature_matches_probed_witnesses() {
                    let sig = entry().sig;
                    $(
                        if let Err(e) = $crate::check::compiler_agrees(
                            $id,
                            &sig,
                            ($crate::probe_adapter_shape!($win), $crate::probe_adapter_caps!($win)),
                            ($crate::probe_adapter_shape!($wout), $crate::probe_adapter_caps!($wout)),
                        ) {
                            panic!("{e} (witness {})", stringify!($win));
                        }
                    )+
                }
            }
        }
    };
}

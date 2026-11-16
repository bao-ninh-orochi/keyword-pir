//! The autoref probe of D33 layer 2 (spike (b), `crates/tools/erased/tests/spike_autoref.rs`): a probe struct per
//! capability has an inherent `const IS: bool = true` under `impl<T: Cap>`, and a fallback trait implemented for
//! the probe struct gives `false`. For a concrete type, `<ProbeX<T>>::IS` is `true` exactly when `T: X`. The
//! `declare_*!` macros expand it at the concrete `ty:`.
use std::marker::PhantomData;

macro_rules! probe {
    ($probe:ident, $fallback:ident, $cap:path) => {
        #[doc = concat!("Probe for `", stringify!($cap), "`.")]
        pub struct $probe<T>(PhantomData<T>);
        impl<T> std::fmt::Debug for $probe<T> {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str(stringify!($probe))
            }
        }
        #[doc = concat!("Fallback of [`", stringify!($probe), "`]: `IS` is `false`.")]
        pub trait $fallback {
            /// False unless the inherent constant shadows it.
            const IS: bool = false;
        }
        impl<T> $fallback for $probe<T> {}
        impl<T: $cap> $probe<T> {
            /// True: the bound holds.
            pub const IS: bool = true;
        }
    };
}

probe!(ProbePartite, NotPartite, keyword_pir_core::Partite);
probe!(ProbeWindowed, NotWindowed, keyword_pir_core::Windowed);
probe!(
    ProbeUnitWindowed,
    NotUnitWindowed,
    keyword_pir_core::UnitWindowed
);
probe!(ProbePickDecode, NotPickDecode, keyword_pir_core::PickDecode);
probe!(ProbeSumDecode, NotSumDecode, keyword_pir_core::SumDecode);
probe!(ProbeMergeable, NotMergeable, keyword_pir_core::Mergeable);
probe!(ProbeAdapter, NotAdapter, keyword_pir_core::Adapter);
probe!(
    ProbeLinearAdapter,
    NotLinearAdapter,
    keyword_pir_core::LinearAdapter
);
probe!(
    ProbeLaneStructure,
    NotLaneStructure,
    keyword_pir_core::lane::LaneStructure
);
probe!(ProbeAdditive, NotAdditive, keyword_pir_core::AdditivePir);
probe!(
    ProbeLinearAnswer,
    NotLinearAnswer,
    keyword_pir_core::LinearAnswerPir
);

/// The marker capabilities the concrete type `$ty` implements, as an [`AdapterCaps`](crate::AdapterCaps).
#[macro_export]
macro_rules! probe_adapter_caps {
    ($ty:ty) => {{
        #[allow(unused_imports)]
        use $crate::probe::*;
        $crate::AdapterCaps::NONE
            .union($crate::AdapterCaps::when(
                <ProbePartite<$ty>>::IS,
                $crate::AdapterCaps::PARTITE,
            ))
            .union($crate::AdapterCaps::when(
                <ProbeWindowed<$ty>>::IS,
                $crate::AdapterCaps::WINDOWED,
            ))
            .union($crate::AdapterCaps::when(
                <ProbeUnitWindowed<$ty>>::IS,
                $crate::AdapterCaps::UNIT_WINDOWED,
            ))
            .union($crate::AdapterCaps::when(
                <ProbePickDecode<$ty>>::IS,
                $crate::AdapterCaps::PICK_DECODE,
            ))
            .union($crate::AdapterCaps::when(
                <ProbeSumDecode<$ty>>::IS,
                $crate::AdapterCaps::SUM_DECODE,
            ))
            .union($crate::AdapterCaps::when(
                <ProbeMergeable<$ty>>::IS,
                $crate::AdapterCaps::MERGEABLE,
            ))
    }};
}

/// The shape of the concrete type `$ty`: `Some` iff exactly one of `Adapter`, `LinearAdapter`, `LaneStructure`.
#[macro_export]
macro_rules! probe_adapter_shape {
    ($ty:ty) => {{
        #[allow(unused_imports)]
        use $crate::probe::*;
        $crate::AdapterShape::from_probes(
            <ProbeAdapter<$ty>>::IS,
            <ProbeLinearAdapter<$ty>>::IS,
            <ProbeLaneStructure<$ty>>::IS,
        )
    }};
}

/// The additive and linear-answer capabilities of the concrete PIR type `$ty`, as core `Caps`.
#[macro_export]
macro_rules! probe_pir_caps {
    ($ty:ty) => {{
        #[allow(unused_imports)]
        use $crate::probe::*;
        let mut c = $crate::kp_core::Caps::NONE;
        if <ProbeAdditive<$ty>>::IS {
            c = c.union($crate::kp_core::Caps::ADDITIVE);
        }
        if <ProbeLinearAnswer<$ty>>::IS {
            c = c.union($crate::kp_core::Caps::LINEAR_ANSWER);
        }
        c
    }};
}

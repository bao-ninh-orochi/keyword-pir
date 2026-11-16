//! Erased adapters (D33a, D63): [`DynAdapter`] implements only [`Adapter`]; each marker
//! capability is a **checked newtype** with a `try_new` that verifies the capability bits.
//!
//! An erased object that implemented every marker trait would have to panic, or claim a property it cannot check.
//! The newtypes close that gap: `DynMergeable::try_new(a)` succeeds only if the typed adapter behind `a` was
//! declared `Mergeable` on the builder, and the builder method that declares it has the `where A: Mergeable`
//! clause, so the declaration itself is compile-time checked.
//!
//! The typed adapter traits are infallible, while the erased calls can meet a public that is unbound or belongs to
//! another adapter. Those calls degrade, they never panic: `locate` pushes no probes, `decode` and `check` return
//! `None`, `geometry` is empty, bounds are the trivial `1`. Bind a `Public` with
//! [`DynAdapter::bind_public`] before use; adapters built by [`DynAdapter::encode`] already carry a bound one.
use crate::wire::{DynPublic, bind_as};
use keyword_pir_core::{
    Adapter, AdapterBounds, AdapterPlan, Basis, BuildCtx, EncodeReport, Encoded, Error, Geometry,
    KvSource, Log2Prob, Mergeable, Partite, PayloadCodec, PickDecode, PlainSpace, Probe, RelaxedDb,
    Result, StoreShape, SumDecode, UnitWindowed, Window, Windowed,
};
use std::any::Any;
use std::ops::BitOr;
use std::sync::Arc;

/// `Private` of an erased adapter.
pub type PrivateBox = Box<dyn Any + Send + Sync>;

/// Capability flags of an erased adapter. They mirror the marker traits; the builder sets the implied ones
/// (`UNIT_WINDOWED` implies `WINDOWED`, `MERGEABLE` implies `SUM_DECODE`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub struct AdapterCaps(u32);

impl AdapterCaps {
    /// No capability.
    pub const NONE: AdapterCaps = AdapterCaps(0);
    /// [`Partite`].
    pub const PARTITE: AdapterCaps = AdapterCaps(1);
    /// [`Windowed`].
    pub const WINDOWED: AdapterCaps = AdapterCaps(2);
    /// [`UnitWindowed`].
    pub const UNIT_WINDOWED: AdapterCaps = AdapterCaps(4);
    /// [`PickDecode`].
    pub const PICK_DECODE: AdapterCaps = AdapterCaps(8);
    /// [`SumDecode`].
    pub const SUM_DECODE: AdapterCaps = AdapterCaps(16);
    /// [`Mergeable`].
    pub const MERGEABLE: AdapterCaps = AdapterCaps(32);
    /// The adapter ships a map in `pp_R` that grows with the store (catalogue metadata; the erased layer never
    /// sets or checks it).
    pub const NEEDS_MAP: AdapterCaps = AdapterCaps(64);

    const NAMES: [(AdapterCaps, &'static str); 7] = [
        (AdapterCaps::PARTITE, "partite"),
        (AdapterCaps::WINDOWED, "windowed"),
        (AdapterCaps::UNIT_WINDOWED, "unit-windowed"),
        (AdapterCaps::PICK_DECODE, "pick-decode"),
        (AdapterCaps::SUM_DECODE, "sum-decode"),
        (AdapterCaps::MERGEABLE, "mergeable"),
        (AdapterCaps::NEEDS_MAP, "needs-map"),
    ];

    /// True if every flag of `o` is set.
    pub const fn contains(self, o: AdapterCaps) -> bool {
        self.0 & o.0 == o.0
    }

    /// Flag union, usable in `const` context.
    #[must_use]
    pub const fn union(self, o: AdapterCaps) -> AdapterCaps {
        AdapterCaps(self.0 | o.0)
    }

    /// Flags of `self` that `o` does not have.
    #[must_use]
    pub const fn difference(self, o: AdapterCaps) -> AdapterCaps {
        AdapterCaps(self.0 & !o.0)
    }

    /// Flags that both have.
    #[must_use]
    pub const fn intersection(self, o: AdapterCaps) -> AdapterCaps {
        AdapterCaps(self.0 & o.0)
    }

    /// `caps` if `cond`, else no flag (`const`-friendly building block of the registry's probe macros).
    pub const fn when(cond: bool, caps: AdapterCaps) -> AdapterCaps {
        if cond { caps } else { AdapterCaps::NONE }
    }

    /// True if no flag is set.
    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    /// The name of the first flag of `required` that `self` lacks, or `None` if all are present.
    pub fn first_missing(self, required: AdapterCaps) -> Option<&'static str> {
        Self::NAMES
            .iter()
            .find(|(f, _)| required.contains(*f) && !self.contains(*f))
            .map(|(_, n)| *n)
    }

    /// The names of every flag, in the order of [`AdapterCaps::names`].
    pub fn all_names() -> Vec<&'static str> {
        Self::NAMES.iter().map(|(_, n)| *n).collect()
    }

    /// The names of the set flags, in a fixed order.
    pub fn names(self) -> Vec<&'static str> {
        Self::NAMES
            .iter()
            .filter(|(f, _)| self.contains(*f))
            .map(|(_, n)| *n)
            .collect()
    }
}

impl BitOr for AdapterCaps {
    type Output = AdapterCaps;
    fn bitor(self, o: AdapterCaps) -> AdapterCaps {
        self.union(o)
    }
}

/// What an erased `encode` returns.
pub struct ErasedEncoded {
    /// The relaxed database.
    pub db: RelaxedDb,
    /// `pp_R`, bound.
    pub public: DynPublic,
    /// Server-only data.
    pub private: PrivateBox,
    /// Attempts and counters.
    pub report: EncodeReport,
}

impl std::fmt::Debug for ErasedEncoded {
    /// The public and the report; the database and the server-only data are not printed.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ErasedEncoded")
            .field("public", &self.public)
            .field("report", &self.report)
            .finish_non_exhaustive()
    }
}

/// Generic-free twin of [`Adapter`] and the marker methods.
///
/// The marker methods (`window`, `candidate_slots`, `coefficients`, `check`, `merge`) return
/// `Unsupported{capability}` when the capability was not declared.
pub trait ErasedAdapter: Send + Sync {
    /// [`Adapter::name`].
    fn name(&self) -> String;
    /// The declared capabilities.
    fn caps(&self) -> AdapterCaps;
    /// [`Adapter::probes`].
    fn probes(&self) -> usize;
    /// [`Adapter::fingerprint_bits`].
    fn fingerprint_bits(&self) -> u32;
    /// [`Adapter::cell_width`].
    fn cell_width(&self, codec: &PayloadCodec) -> u32;
    /// [`Adapter::encode`].
    ///
    /// # Errors
    /// As [`Adapter::encode`].
    fn encode(
        &self,
        kv: &dyn KvSource,
        codec: &PayloadCodec,
        ctx: &mut BuildCtx,
    ) -> Result<ErasedEncoded>;
    /// Decode and validate the inner encoding of a `pp_R` once.
    ///
    /// # Errors
    /// [`Error::Wire`] for a corrupt or truncated encoding, [`Error::Mismatch`] for one of another type.
    fn bind_public(&self, bytes: &[u8]) -> Result<DynPublic>;
    /// [`Adapter::codec`].
    ///
    /// # Errors
    /// As [`Adapter::codec`], and [`Error::Mismatch`] for a public of another type.
    fn codec(&self, pp: &DynPublic) -> Result<PayloadCodec>;
    /// [`Adapter::geometry`].
    ///
    /// # Errors
    /// As [`Adapter::geometry`], and [`Error::Mismatch`] for a public of another type.
    fn geometry(&self, pp: &DynPublic) -> Result<Geometry>;
    /// [`Adapter::part_len`].
    ///
    /// # Errors
    /// As [`Adapter::part_len`], and [`Error::Mismatch`] for a public of another type.
    fn part_len(&self, pp: &DynPublic, part: u32) -> Result<u64>;
    /// [`Adapter::locate`].
    ///
    /// # Errors
    /// As [`Adapter::locate`], and [`Error::Mismatch`] for a public of another type.
    fn locate(&self, pp: &DynPublic, key: &[u8], out: &mut Vec<Probe>) -> Result<()>;
    /// [`Adapter::decode`].
    ///
    /// # Errors
    /// As [`Adapter::decode`], and [`Error::Mismatch`] for a public of another type.
    fn decode(&self, pp: &DynPublic, key: &[u8], cells: &[&[u16]]) -> Result<Option<Vec<u8>>>;
    /// [`Adapter::bounds`].
    ///
    /// # Errors
    /// As [`Adapter::bounds`], and [`Error::Mismatch`] for a public of another type.
    fn bounds(&self, pp: &DynPublic) -> Result<AdapterBounds>;
    /// [`Adapter::plan`].
    fn plan(&self, shape: StoreShape, codec: &PayloadCodec) -> AdapterPlan;
    /// [`Windowed::window`].
    ///
    /// # Errors
    /// As [`Windowed::window`], and [`Error::Mismatch`] for a public of another type.
    fn window(&self, pp: &DynPublic) -> Result<Window>;
    /// [`PickDecode::candidate_slots`].
    ///
    /// # Errors
    /// As [`PickDecode::candidate_slots`], and [`Error::Mismatch`] for a public of another type.
    fn candidate_slots(&self, pp: &DynPublic) -> Result<usize>;
    /// [`SumDecode::coefficients`].
    ///
    /// # Errors
    /// As [`SumDecode::coefficients`], and [`Error::Mismatch`] for a public of another type.
    fn coefficients(&self, pp: &DynPublic, key: &[u8], out: &mut [u16]) -> Result<()>;
    /// [`SumDecode::check`].
    ///
    /// # Errors
    /// As [`SumDecode::check`], and [`Error::Mismatch`] for a public of another type.
    fn check(&self, pp: &DynPublic, key: &[u8], merged: &[u16]) -> Result<Option<Vec<u8>>>;
    /// [`Mergeable::merge`].
    ///
    /// # Errors
    /// As [`Mergeable::merge`], and [`Error::Mismatch`] for a public of another type.
    fn merge(&self, pp: &DynPublic, cells: &[&[u16]], out: &mut [u16]) -> Result<()>;
    /// [`Mergeable::slot_aligned`]; `false` without the capability.
    fn slot_aligned(&self) -> bool;
}

type CoefficientsFn<A> = fn(&A, &<A as Adapter>::Public, &[u8], &mut [u16]);
type CheckFn<A> = fn(&A, &<A as Adapter>::Public, &[u8], &[u16]) -> Option<Vec<u8>>;
type MergeFn<A> = fn(&A, &<A as Adapter>::Public, &[&[u16]], &mut [u16]);

struct SumVt<A: Adapter> {
    coefficients: CoefficientsFn<A>,
    check: CheckFn<A>,
}

struct MergeVt<A: Adapter> {
    merge: MergeFn<A>,
    slot_aligned: fn(&A) -> bool,
}

/// Binds the `DynPublic`s that a freshly decoded `A::Public` nests (see [`AdapterBuilder::bind_parts`]).
pub type BindParts<A> = fn(&A, &mut <A as Adapter>::Public) -> Result<()>;

/// Builder returned by [`erase_adapter`]. Each method has the `where` clause that proves the trait it declares.
pub struct AdapterBuilder<A: Adapter> {
    a: A,
    caps: AdapterCaps,
    parts: Option<BindParts<A>>,
    window: Option<fn(&A, &A::Public) -> Window>,
    pick: Option<fn(&A, &A::Public) -> usize>,
    sum: Option<SumVt<A>>,
    merge: Option<MergeVt<A>>,
}

impl<A: Adapter> std::fmt::Debug for AdapterBuilder<A> {
    /// The adapter's name and the capabilities declared so far.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AdapterBuilder")
            .field("adapter", &self.a.name())
            .field("caps", &self.caps)
            .finish_non_exhaustive()
    }
}

/// Erase a typed adapter. Declare its marker capabilities on the returned builder, then `.finish()`.
#[must_use]
pub fn erase_adapter<A: Adapter>(a: A) -> AdapterBuilder<A> {
    AdapterBuilder {
        a,
        caps: AdapterCaps::NONE,
        parts: None,
        window: None,
        pick: None,
        sum: None,
        merge: None,
    }
}

impl<A: Adapter> AdapterBuilder<A> {
    /// Declare [`Partite`].
    #[must_use]
    pub fn partite(mut self) -> Self
    where
        A: Partite,
    {
        self.caps = self.caps | AdapterCaps::PARTITE;
        self
    }

    /// Declare [`Windowed`].
    #[must_use]
    pub fn windowed(mut self) -> Self
    where
        A: Windowed,
    {
        self.caps = self.caps | AdapterCaps::WINDOWED;
        self.window = Some(keyword_pir_core::Windowed::window);
        self
    }

    /// Declare [`UnitWindowed`] (implies windowed).
    #[must_use]
    pub fn unit_windowed(mut self) -> Self
    where
        A: UnitWindowed,
    {
        self.caps = self.caps | AdapterCaps::UNIT_WINDOWED;
        self.windowed()
    }

    /// Declare [`PickDecode`].
    #[must_use]
    pub fn pick_decode(mut self) -> Self
    where
        A: PickDecode,
    {
        self.caps = self.caps | AdapterCaps::PICK_DECODE;
        self.pick = Some(keyword_pir_core::PickDecode::candidate_slots);
        self
    }

    /// Declare [`SumDecode`].
    #[must_use]
    pub fn sum_decode(mut self) -> Self
    where
        A: SumDecode,
    {
        self.caps = self.caps | AdapterCaps::SUM_DECODE;
        self.sum = Some(SumVt {
            coefficients: |a, pp, key, out| a.coefficients(pp, key, out),
            check: |a, pp, key, merged| a.check(pp, key, merged),
        });
        self
    }

    /// Declare [`Mergeable`] (implies sum decode).
    #[must_use]
    pub fn mergeable(mut self) -> Self
    where
        A: Mergeable,
    {
        self.caps = self.caps | AdapterCaps::MERGEABLE;
        self.merge = Some(MergeVt {
            merge: |a, pp, cells, out| a.merge(pp, cells, out),
            slot_aligned: |a| a.slot_aligned(),
        });
        self.sum_decode()
    }

    /// Declare how to bind the `DynPublic`s that `A::Public` nests. A compiler over an erased adapter has such a
    /// public (`Interleave<DynWindowedMergeable>` has the inner adapter's `DynPublic`, `Stack<..>` a struct that
    /// holds one): `Wire::decode` leaves them [`DynPublic::Raw`], so `bind_public` must bind them with the inner
    /// adapter before it validates the public. Without the hook a public with nested raw parts is rejected.
    #[must_use]
    pub fn bind_parts(mut self, f: BindParts<A>) -> Self {
        self.parts = Some(f);
        self
    }

    /// Finish the erased adapter.
    #[must_use]
    pub fn finish(self) -> DynAdapter {
        DynAdapter(Arc::new(self))
    }
}

impl<A: Adapter> ErasedAdapter for AdapterBuilder<A> {
    fn name(&self) -> String {
        self.a.name()
    }
    fn caps(&self) -> AdapterCaps {
        self.caps
    }
    fn probes(&self) -> usize {
        self.a.probes()
    }
    fn fingerprint_bits(&self) -> u32 {
        self.a.fingerprint_bits()
    }
    fn cell_width(&self, codec: &PayloadCodec) -> u32 {
        self.a.cell_width(codec)
    }
    fn encode(
        &self,
        kv: &dyn KvSource,
        codec: &PayloadCodec,
        ctx: &mut BuildCtx,
    ) -> Result<ErasedEncoded> {
        let Encoded {
            db,
            public,
            private,
            report,
        } = self.a.encode(kv, codec, ctx)?;
        Ok(ErasedEncoded {
            db,
            public: DynPublic::bound(public),
            private: Box::new(private),
            report,
        })
    }
    fn bind_public(&self, bytes: &[u8]) -> Result<DynPublic> {
        bind_as::<A::Public>(
            bytes,
            |pp| self.parts.map_or(Ok(()), |f| f(&self.a, pp)),
            |pp| {
                // A public that does not describe a database of this adapter fails here, not later.
                let g = self.a.geometry(pp);
                if g.total_cells() == 0 || g.cell_width == 0 {
                    return Err(Error::Mismatch {
                        what: "public parameters describe no cells",
                    });
                }
                if self.caps.contains(AdapterCaps::PARTITE) && g.parts() != self.a.probes() {
                    return Err(Error::Mismatch {
                        what: "a partite public must have one part per probe",
                    });
                }
                Ok(())
            },
        )
    }
    fn codec(&self, pp: &DynPublic) -> Result<PayloadCodec> {
        Ok(self.a.codec(pp.borrow::<A::Public>()?))
    }
    fn geometry(&self, pp: &DynPublic) -> Result<Geometry> {
        Ok(self.a.geometry(pp.borrow::<A::Public>()?))
    }
    fn part_len(&self, pp: &DynPublic, part: u32) -> Result<u64> {
        Ok(self.a.part_len(pp.borrow::<A::Public>()?, part))
    }
    fn locate(&self, pp: &DynPublic, key: &[u8], out: &mut Vec<Probe>) -> Result<()> {
        self.a.locate(pp.borrow::<A::Public>()?, key, out);
        Ok(())
    }
    fn decode(&self, pp: &DynPublic, key: &[u8], cells: &[&[u16]]) -> Result<Option<Vec<u8>>> {
        Ok(self.a.decode(pp.borrow::<A::Public>()?, key, cells))
    }
    fn bounds(&self, pp: &DynPublic) -> Result<AdapterBounds> {
        Ok(self.a.bounds(pp.borrow::<A::Public>()?))
    }
    fn plan(&self, shape: StoreShape, codec: &PayloadCodec) -> AdapterPlan {
        self.a.plan(shape, codec)
    }
    fn window(&self, pp: &DynPublic) -> Result<Window> {
        let f = self.window.ok_or(Error::unsupported("windowed"))?;
        Ok(f(&self.a, pp.borrow::<A::Public>()?))
    }
    fn candidate_slots(&self, pp: &DynPublic) -> Result<usize> {
        let f = self.pick.ok_or(Error::unsupported("pick-decode"))?;
        Ok(f(&self.a, pp.borrow::<A::Public>()?))
    }
    fn coefficients(&self, pp: &DynPublic, key: &[u8], out: &mut [u16]) -> Result<()> {
        let s = self.sum.as_ref().ok_or(Error::unsupported("sum-decode"))?;
        (s.coefficients)(&self.a, pp.borrow::<A::Public>()?, key, out);
        Ok(())
    }
    fn check(&self, pp: &DynPublic, key: &[u8], merged: &[u16]) -> Result<Option<Vec<u8>>> {
        let s = self.sum.as_ref().ok_or(Error::unsupported("sum-decode"))?;
        Ok((s.check)(&self.a, pp.borrow::<A::Public>()?, key, merged))
    }
    fn merge(&self, pp: &DynPublic, cells: &[&[u16]], out: &mut [u16]) -> Result<()> {
        let m = self.merge.as_ref().ok_or(Error::unsupported("mergeable"))?;
        (m.merge)(&self.a, pp.borrow::<A::Public>()?, cells, out);
        Ok(())
    }
    fn slot_aligned(&self) -> bool {
        self.merge
            .as_ref()
            .is_some_and(|m| (m.slot_aligned)(&self.a))
    }
}

/// An erased adapter that is only an [`Adapter`]. Marker capabilities come as the checked newtypes of this module.
#[derive(Clone)]
pub struct DynAdapter(Arc<dyn ErasedAdapter>);

impl DynAdapter {
    /// The declared capabilities.
    pub fn caps(&self) -> AdapterCaps {
        self.0.caps()
    }

    /// Decode and validate the inner encoding of a `pp_R` and cache it.
    ///
    /// # Errors
    /// [`Error::Wire`] for a corrupt or truncated encoding, [`Error::Mismatch`] for one of another type.
    pub fn bind_public(&self, bytes: &[u8]) -> Result<DynPublic> {
        self.0.bind_public(bytes)
    }

    /// Bind a public that arrived as raw bytes: its declared `payload_len` must equal the bound value's. A bound
    /// public must be of this adapter and is returned as is (shared).
    ///
    /// # Errors
    /// [`Error::Wire`] when the declared `payload_len` differs from the bound value's, [`Error::Mismatch`] for a
    /// bound public of another type.
    pub fn bind(&self, pp: &DynPublic) -> Result<DynPublic> {
        pp.bind_with(
            |bytes| self.bind_public(bytes),
            |bound| self.0.geometry(bound).map(drop),
        )
    }

    /// The erased trait object, for callers that want the `Result`-returning calls.
    pub fn erased(&self) -> &dyn ErasedAdapter {
        &*self.0
    }
}

impl std::fmt::Debug for DynAdapter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "DynAdapter({}, {:?})",
            self.0.name(),
            self.0.caps().names()
        )
    }
}

/// Access to the inner [`DynAdapter`] of every adapter newtype.
pub trait AsDynAdapter {
    /// The wrapped erased adapter.
    fn dyn_adapter(&self) -> &DynAdapter;
}

impl AsDynAdapter for DynAdapter {
    fn dyn_adapter(&self) -> &DynAdapter {
        self
    }
}

/// The fallback codec of a degraded call: 1 fingerprint bit, empty value, `kappa = 1`.
pub(crate) fn fallback_codec() -> PayloadCodec {
    PlainSpace::pow2(1)
        .and_then(|s| PayloadCodec::new(1, 0, s))
        .expect("constant parameters 1/0/1 are valid")
}

fn fallback_bounds() -> AdapterBounds {
    AdapterBounds {
        log2_delta: Log2Prob::ONE,
        log2_xi: Log2Prob::ONE,
        basis: Basis::Empirical,
    }
}

macro_rules! delegate_adapter {
    ($t:ty) => {
        impl Adapter for $t {
            type Public = DynPublic;
            type Private = PrivateBox;

            fn name(&self) -> String {
                self.dyn_adapter().0.name()
            }
            fn probes(&self) -> usize {
                self.dyn_adapter().0.probes()
            }
            fn fingerprint_bits(&self) -> u32 {
                self.dyn_adapter().0.fingerprint_bits()
            }
            fn cell_width(&self, codec: &PayloadCodec) -> u32 {
                self.dyn_adapter().0.cell_width(codec)
            }
            fn encode(
                &self,
                kv: &dyn KvSource,
                codec: &PayloadCodec,
                ctx: &mut BuildCtx,
            ) -> Result<Encoded<Self>> {
                let e = self.dyn_adapter().0.encode(kv, codec, ctx)?;
                Ok(Encoded {
                    db: e.db,
                    public: e.public,
                    private: e.private,
                    report: e.report,
                })
            }
            fn codec(&self, pp: &DynPublic) -> PayloadCodec {
                self.dyn_adapter()
                    .0
                    .codec(pp)
                    .unwrap_or_else(|_| fallback_codec())
            }
            fn geometry(&self, pp: &DynPublic) -> Geometry {
                self.dyn_adapter()
                    .0
                    .geometry(pp)
                    .unwrap_or_else(|_| Geometry {
                        part_lens: Vec::new(),
                        cell_width: 0,
                    })
            }
            fn part_len(&self, pp: &DynPublic, part: u32) -> u64 {
                self.dyn_adapter().0.part_len(pp, part).unwrap_or(0)
            }
            fn locate(&self, pp: &DynPublic, key: &[u8], out: &mut Vec<Probe>) {
                out.clear();
                if self.dyn_adapter().0.locate(pp, key, out).is_err() {
                    out.clear();
                }
            }
            fn decode(&self, pp: &DynPublic, key: &[u8], cells: &[&[u16]]) -> Option<Vec<u8>> {
                self.dyn_adapter().0.decode(pp, key, cells).ok().flatten()
            }
            fn bounds(&self, pp: &DynPublic) -> AdapterBounds {
                self.dyn_adapter()
                    .0
                    .bounds(pp)
                    .unwrap_or_else(|_| fallback_bounds())
            }
            fn plan(&self, shape: StoreShape, codec: &PayloadCodec) -> AdapterPlan {
                self.dyn_adapter().0.plan(shape, codec)
            }
        }
    };
}

macro_rules! marker_impl {
    (Partite, $t:ty) => {
        impl Partite for $t {}
    };
    (UnitWindowed, $t:ty) => {
        impl UnitWindowed for $t {}
    };
    (Windowed, $t:ty) => {
        impl Windowed for $t {
            fn window(&self, pp: &DynPublic) -> Window {
                self.dyn_adapter().0.window(pp).unwrap_or(Window {
                    segments: 0,
                    tau: 0,
                    d: 0,
                })
            }
        }
    };
    (PickDecode, $t:ty) => {
        impl PickDecode for $t {
            fn candidate_slots(&self, pp: &DynPublic) -> usize {
                self.dyn_adapter().0.candidate_slots(pp).unwrap_or(0)
            }
        }
    };
    (SumDecode, $t:ty) => {
        impl SumDecode for $t {
            fn coefficients(&self, pp: &DynPublic, key: &[u8], out: &mut [u16]) {
                if self.dyn_adapter().0.coefficients(pp, key, out).is_err() {
                    out.fill(0);
                }
            }
            fn check(&self, pp: &DynPublic, key: &[u8], merged: &[u16]) -> Option<Vec<u8>> {
                self.dyn_adapter().0.check(pp, key, merged).ok().flatten()
            }
        }
    };
    (Mergeable, $t:ty) => {
        impl Mergeable for $t {
            fn merge(&self, pp: &DynPublic, cells: &[&[u16]], out: &mut [u16]) {
                if self.dyn_adapter().0.merge(pp, cells, out).is_err() {
                    out.fill(0);
                }
            }
            fn slot_aligned(&self) -> bool {
                self.dyn_adapter().0.slot_aligned()
            }
        }
    };
}

delegate_adapter!(DynAdapter);

/// Generates one checked newtype: the struct, `try_new`, the `Adapter` delegation and the marker impls.
macro_rules! checked_newtype {
    ($(#[$m:meta])* $name:ident, requires $req:expr, markers [$($mk:ident),*]) => {
        $(#[$m])*
        #[derive(Clone, Debug)]
        pub struct $name(DynAdapter);

        impl $name {
            /// The capabilities `try_new` checks.
            pub const REQUIRED: AdapterCaps = $req;

            /// Checked conversion of an erased adapter.
            ///
            /// # Errors
            /// [`Error::Unsupported`] naming the first missing capability.
            pub fn try_new(a: DynAdapter) -> Result<Self> {
                match a.caps().first_missing(Self::REQUIRED) {
                    None => Ok($name(a)),
                    Some(capability) => Err(Error::Unsupported { capability }),
                }
            }

            /// The wrapped adapter.
            pub fn into_inner(self) -> DynAdapter {
                self.0
            }
        }

        impl AsDynAdapter for $name {
            fn dyn_adapter(&self) -> &DynAdapter {
                &self.0
            }
        }

        delegate_adapter!($name);
        $(marker_impl!($mk, $name);)*
    };
}

checked_newtype!(
    /// A [`DynAdapter`] known to be [`Partite`].
    DynPartite, requires AdapterCaps::PARTITE, markers [Partite]
);
checked_newtype!(
    /// [`Partite`] and [`PickDecode`].
    DynPartitePick,
    requires AdapterCaps::PARTITE.union(AdapterCaps::PICK_DECODE),
    markers [Partite, PickDecode]
);
checked_newtype!(
    /// [`Partite`] and [`Mergeable`] (hence [`SumDecode`]).
    DynPartiteMergeable,
    requires AdapterCaps::PARTITE.union(AdapterCaps::MERGEABLE).union(AdapterCaps::SUM_DECODE),
    markers [Partite, SumDecode, Mergeable]
);
checked_newtype!(
    /// [`Windowed`].
    DynWindowed, requires AdapterCaps::WINDOWED, markers [Windowed]
);
checked_newtype!(
    /// [`Windowed`] and [`PickDecode`].
    DynWindowedPick,
    requires AdapterCaps::WINDOWED.union(AdapterCaps::PICK_DECODE),
    markers [Windowed, PickDecode]
);
checked_newtype!(
    /// [`Windowed`] and [`SumDecode`].
    DynWindowedSum,
    requires AdapterCaps::WINDOWED.union(AdapterCaps::SUM_DECODE),
    markers [Windowed, SumDecode]
);
checked_newtype!(
    /// [`Windowed`] and [`Mergeable`] (hence [`SumDecode`]).
    DynWindowedMergeable,
    requires AdapterCaps::WINDOWED.union(AdapterCaps::MERGEABLE).union(AdapterCaps::SUM_DECODE),
    markers [Windowed, SumDecode, Mergeable]
);
checked_newtype!(
    /// [`UnitWindowed`] (hence [`Windowed`]) and [`PickDecode`].
    DynUnitWindowedPick,
    requires AdapterCaps::WINDOWED.union(AdapterCaps::UNIT_WINDOWED).union(AdapterCaps::PICK_DECODE),
    markers [Windowed, UnitWindowed, PickDecode]
);
checked_newtype!(
    /// [`UnitWindowed`] (hence [`Windowed`]) and [`SumDecode`].
    DynUnitWindowedSum,
    requires AdapterCaps::WINDOWED.union(AdapterCaps::UNIT_WINDOWED).union(AdapterCaps::SUM_DECODE),
    markers [Windowed, UnitWindowed, SumDecode]
);
checked_newtype!(
    /// [`SumDecode`].
    DynSum, requires AdapterCaps::SUM_DECODE, markers [SumDecode]
);
checked_newtype!(
    /// [`Mergeable`] (hence [`SumDecode`]).
    DynMergeable,
    requires AdapterCaps::MERGEABLE.union(AdapterCaps::SUM_DECODE),
    markers [SumDecode, Mergeable]
);

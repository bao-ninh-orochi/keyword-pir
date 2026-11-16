//! The adapter family: [`Adapter`], the capability traits and [`LinearAdapter`].
//!
//! Each capability trait carries `#[diagnostic::on_unimplemented]` text that names the fix, so a combination the
//! compatibility matrix rejects reads as an instruction, not as a trait-solver dump.
use crate::cells::{CellMatrix, Geometry, Probe, QueryVector, RelaxedDb};
use crate::codec::PayloadCodec;
use crate::ctx::BuildCtx;
use crate::error::Result;
use crate::kv::KvSource;
use crate::plan::{AdapterBounds, AdapterPlan, LinearPlan, StoreShape};
use crate::report::EncodeReport;
use crate::wire::Wire;

/// The window of a windowed adapter (paper Def. 4): `S` segments of `tau` cells, `d` consecutive probes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Window {
    /// Segments `S`.
    pub segments: u64,
    /// Cells per segment `tau`.
    pub tau: u64,
    /// Probes `d`.
    pub d: u32,
}

/// Geometry of a linear adapter's matrix: `rho`, `L`, `w`; `omega = L*w`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LinearGeometry {
    /// Rows `rho`.
    pub rows: u32,
    /// Lanes `L`.
    pub lanes: u32,
    /// Elements per cell `w`.
    pub cell_width: u32,
}

/// What [`Adapter::encode`] returns.
pub struct Encoded<A: Adapter + ?Sized> {
    /// The relaxed database.
    pub db: RelaxedDb,
    /// `pp_R`.
    pub public: A::Public,
    /// Server-only data (`()` unless noted).
    pub private: A::Private,
    /// Attempts and counters.
    pub report: EncodeReport,
}

/// Prints the report only: `Public`/`Private` carry no `Debug` bound, and the server data must not leak into logs.
impl<A: Adapter + ?Sized> std::fmt::Debug for Encoded<A> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Encoded")
            .field("report", &self.report)
            .finish_non_exhaustive()
    }
}

/// What [`LinearAdapter::encode`] returns.
pub struct LinearEncoded<A: LinearAdapter + ?Sized> {
    /// The `rho x L x w` matrix.
    pub db: CellMatrix,
    /// `pp_R`.
    pub public: A::Public,
    /// Server-only data, e.g. the any-lane map `mu(k)`; never sent.
    pub private: A::Private,
    /// Attempts and counters.
    pub report: EncodeReport,
}

/// Prints the report only (the any-lane map in `private` is server-only and never printed).
impl<A: LinearAdapter + ?Sized> std::fmt::Debug for LinearEncoded<A> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LinearEncoded")
            .field("report", &self.report)
            .finish_non_exhaustive()
    }
}

/// A key-value-to-cells adapter (paper Def. 2).
///
/// Rules. **R1** Anything that changes decoding (`d`, beta, window, arity, bucket size, lane rule, codec) is stored
/// in `Public` and re-checked in `decode`/`locate`; a mismatch returns `None`, never a wrong value. **R2** `locate`
/// and `decode` read only `&self`, `pp`, `key`, `cells`. **R3** `Public` holds derived public seeds only, never the
/// master seed. **R4** `locate` is total: it lists the whole window; there are no dummy probes.
#[diagnostic::on_unimplemented(
    message = "`{Self}` is not an adapter",
    note = "implement `Adapter` (encode, locate, decode, bounds, plan); a `LinearAdapter` such as `OneLane<_>` is a separate trait"
)]
pub trait Adapter: Send + Sync + 'static {
    /// `pp_R`. Embeds the codec parameters and every decode-relevant setting.
    type Public: Wire + Clone + 'static + Send + Sync;
    /// Server only; `()` unless noted.
    type Private: 'static + Send + Sync;

    /// Expression spelling, e.g. `bff{arity=3,f=64}`.
    fn name(&self) -> String;
    /// `d`, fixed per configuration.
    fn probes(&self) -> usize;
    /// `f`.
    fn fingerprint_bits(&self) -> u32;
    /// Elements per cell: `w`, or `b*w` for bucket adapters.
    fn cell_width(&self, codec: &PayloadCodec) -> u32;

    /// `Encode`: build the relaxed database and `pp_R`. Records phases with `ctx.phase` (zero-argument closure;
    /// derive any seed before the closure) or `ctx.phase_with` for nested phases.
    fn encode(
        &self,
        kv: &dyn KvSource,
        codec: &PayloadCodec,
        ctx: &mut BuildCtx,
    ) -> Result<Encoded<Self>>;

    /// The codec read from the parameters embedded in `pp`.
    fn codec(&self, pp: &Self::Public) -> PayloadCodec;
    /// Public geometry, derived from `pp` alone.
    fn geometry(&self, pp: &Self::Public) -> Geometry;
    /// Cells of one part; adapters override for O(1).
    fn part_len(&self, pp: &Self::Public, part: u32) -> u64 {
        self.geometry(pp)
            .part_lens
            .get(part as usize)
            .copied()
            .unwrap_or(0)
    }
    /// Clears `out`, then pushes exactly `probes()` probes in decode order. Total: defined for absent keys. Never
    /// panics on a malformed `pp`; out-of-range values surface as positions the PIR rejects.
    fn locate(&self, pp: &Self::Public, key: &[u8], out: &mut Vec<Probe>);
    /// `cells.len() == probes()`; cell `j` was fetched at probe `j`.
    fn decode(&self, pp: &Self::Public, key: &[u8], cells: &[&[u16]]) -> Option<Vec<u8>>;

    /// `delta_R`, `xi_R` of a built instance.
    fn bounds(&self, pp: &Self::Public) -> AdapterBounds;
    /// Analytic plan, no `Encode`.
    fn plan(&self, shape: StoreShape, codec: &PayloadCodec) -> AdapterPlan;
}

/// Probe `j` lies in part `j`; `geometry().parts() == probes()`.
#[diagnostic::on_unimplemented(
    message = "`{Self}` is not d-partite",
    note = "wrap a windowed adapter in `Interleave<_>`, or use a natively partite adapter such as `Scf`"
)]
pub trait Partite: Adapter {}

/// One part; `N = S*tau`; the `d` probes lie in `d` consecutive segments.
#[diagnostic::on_unimplemented(
    message = "`{Self}` is not d-windowed",
    note = "the d probes must lie in d consecutive segments of one array"
)]
pub trait Windowed: Adapter {
    /// The window parameters, read from `pp`.
    fn window(&self, pp: &Self::Public) -> Window;
}

/// `tau == 1`: the probes are the cells `[s, s+d)` in some order.
#[diagnostic::on_unimplemented(
    message = "`{Self}` has segments longer than one cell",
    note = "WholeRows needs tau = 1 (Pla, Ribbon, HashBins, Mphf); a BFF cannot be laid out in whole rows"
)]
pub trait UnitWindowed: Windowed {}

/// Decodes by picking one candidate slot.
#[diagnostic::on_unimplemented(
    message = "`{Self}` does not decode by a pick",
    note = "implement `PickDecode` (Scf, Pla, HashBins, Mphf), or use a sum-decoding construction"
)]
pub trait PickDecode: Adapter {
    /// `d * slots per cell`; enters `xi_R`.
    fn candidate_slots(&self, pp: &Self::Public) -> usize;
}

/// `decode = check(sum_j coef_j(k) * c_j)`. Every implementor writes `decode` as [`sum_decode`].
#[diagnostic::on_unimplemented(
    message = "`{Self}` does not decode by a sum",
    note = "pick decoders (Scf, Pla) cannot use OneLane or Sigma_hom; use WholeRows or Sigma_part"
)]
pub trait SumDecode: Adapter {
    /// `out.len() == probes()`; coefficients mod `2^kappa`.
    fn coefficients(&self, pp: &Self::Public, key: &[u8], out: &mut [u16]);
    /// Validate the merged cell and extract the value (`None` is the paper's bottom).
    fn check(&self, pp: &Self::Public, key: &[u8], merged: &[u16]) -> Option<Vec<u8>>;
}

/// All coefficients are 1; `Merge` is key-free (paper Def. 5).
///
/// **Contract: `Merge` is the coordinatewise sum mod `2^kappa`.** The paper's Def. 5 allows a general key-free `Merge`;
/// v1 restricts it to the sum (D16), because `HomomorphicReduction` never calls [`Mergeable::merge`]: the PIR adds the
/// answers (`AdditivePir::recover_sum`) and the client applies [`SumDecode::check`] to that sum. An implementor that
/// overrides `merge` with anything but the sum compiles and decodes wrongly under Sigma_hom, so the override may only
/// forward to the sum (as `Interleave` does). Checked by the testkit's `mergeable` (M1: `merge` equals the sum, and
/// `decode == check . merge`), whose negative control is a toy with a non-sum `merge`; not checked at compile time.
#[diagnostic::on_unimplemented(
    message = "`{Self}` is not mergeable",
    note = "Sigma_hom needs a key-free Merge (Def. 5: all coefficients 1, as in `Bff`); use `PartiteReduction` for adapters with key-dependent coefficients such as `Ribbon`"
)]
pub trait Mergeable: SumDecode {
    /// Coordinatewise sum mod `2^kappa`, written to `out`. Every cell must have `out.len()` elements; if one does
    /// not, `out` is set to all zeros (the erased layer does the same on an error), so a wrong-length input can
    /// never leave a partial sum behind. `check` then rejects the result except with probability `2^-f`.
    fn merge(&self, pp: &Self::Public, cells: &[&[u16]], out: &mut [u16]) {
        let mask = self.codec(pp).space().mask();
        out.fill(0);
        if cells.iter().any(|c| c.len() != out.len()) {
            return;
        }
        for cell in cells {
            for (o, v) in out.iter_mut().zip(*cell) {
                *o = o.wrapping_add(*v) & mask;
            }
        }
    }

    /// True iff all `d` probes of every key land in one slot of a multi-record answer (D57). Always `false` in v1;
    /// `true` for the deferred `HashedSlots`.
    fn slot_aligned(&self) -> bool {
        false
    }
}

/// The sum decode as a free function (prototype C5): a subtrait cannot default a supertrait method, and a blanket
/// `impl<A: SumDecode> Adapter for A` is E0210. `kappa` comes from the codec in `pp`. Returns `None` if the cells
/// are ragged or empty, or if their number differs from `a.probes()`.
pub fn sum_decode<A: SumDecode>(
    a: &A,
    pp: &A::Public,
    key: &[u8],
    cells: &[&[u16]],
) -> Option<Vec<u8>> {
    let mask = u64::from(a.codec(pp).space().mask());
    let first = cells.first()?;
    if cells.len() != a.probes() || cells.iter().any(|c| c.len() != first.len()) {
        return None;
    }
    let mut coef = vec![0u16; cells.len()];
    a.coefficients(pp, key, &mut coef);
    let mut acc = vec![0u64; first.len()];
    for (c, cell) in coef.iter().zip(cells) {
        for (x, v) in acc.iter_mut().zip(*cell) {
            *x = x.wrapping_add(u64::from(*c) * u64::from(*v));
        }
    }
    let merged: Vec<u16> = acc
        .into_iter()
        .map(|x| u16::try_from(x & mask).unwrap_or(0))
        .collect();
    a.check(pp, key, &merged)
}

/// Deferred (`HashedLanes` / `HashedSlots`): an adapter whose geometry is a function of the capacity only.
pub trait FixedGeometry: Adapter {
    /// Encode into a geometry fixed by `max_keys`.
    fn encode_fixed(
        &self,
        kv: &dyn KvSource,
        codec: &PayloadCodec,
        max_keys: u64,
        ctx: &mut BuildCtx,
    ) -> Result<Encoded<Self>>;
    /// Part sizes as a function of capacity only.
    fn cells_for(&self, max_keys: u64) -> Vec<u64>;
}

/// A linear adapter (paper Def. 8): `locate` returns a vector `x`, `decode` reads `y = x . DB`.
///
/// Not a subtrait of [`Adapter`] (P6): `OneLane<A>` is not an `Adapter`, so `Stack<OneLane<_>>` does not
/// type-check, which is correct.
#[diagnostic::on_unimplemented(
    message = "`{Self}` is not a linear adapter",
    note = "Sigma_lane needs `LinearAdapter` (e.g. `OneLane<_>` or `LanePlacement<_>`); an `Adapter` has probes, not a query vector"
)]
pub trait LinearAdapter: Send + Sync + 'static {
    /// `pp_R`.
    type Public: Wire + Clone + 'static + Send + Sync;
    /// Server only, e.g. the any-lane map `mu(k)`; never sent.
    type Private: 'static + Send + Sync;

    /// Expression spelling.
    fn name(&self) -> String;
    /// `f`.
    fn fingerprint_bits(&self) -> u32;
    /// Elements per cell.
    fn cell_width(&self, codec: &PayloadCodec) -> u32;
    /// `Encode`.
    fn encode(
        &self,
        kv: &dyn KvSource,
        codec: &PayloadCodec,
        ctx: &mut BuildCtx,
    ) -> Result<LinearEncoded<Self>>;
    /// The codec read from `pp`.
    fn codec(&self, pp: &Self::Public) -> PayloadCodec;
    /// `rho`, `L`, `w` from `pp`.
    fn geometry(&self, pp: &Self::Public) -> LinearGeometry;
    /// `x in Z_p^rho`.
    fn locate(&self, pp: &Self::Public, key: &[u8]) -> QueryVector;
    /// `y = x . DB`, length `L*w`.
    fn decode(&self, pp: &Self::Public, key: &[u8], y: &[u16]) -> Option<Vec<u8>>;
    /// `delta_R`, `xi_R`.
    fn bounds(&self, pp: &Self::Public) -> AdapterBounds;
    /// Analytic plan.
    fn plan(&self, shape: StoreShape, codec: &PayloadCodec) -> LinearPlan;
}

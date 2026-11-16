//! Pass-through adapters that change one fact about the adapter they wrap.
use super::*;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

fn pass_encode<A: Adapter, W: Adapter<Public = A::Public, Private = A::Private>>(
    inner: &A,
    kv: &dyn KvSource,
    codec: &PayloadCodec,
    ctx: &mut BuildCtx,
) -> Result<Encoded<W>> {
    let e = inner.encode(kv, codec, ctx)?;
    Ok(Encoded {
        db: e.db,
        public: e.public,
        private: e.private,
        report: e.report,
    })
}

/// Injects a known `delta_R`: `decode` (and `check`) return `None` for a key iff
/// `hash(pp, key) < delta * 2^64`, and `bounds()` reports it. Independence across trials comes from varying the
/// setup seed (many tiny setups), not from repeating one key.
#[derive(Clone, Debug)]
pub struct Lossy<A> {
    inner: A,
    delta: f64,
    claim: f64,
    encodes: Arc<AtomicU64>,
}

impl<A> Lossy<A> {
    /// Wrap `inner`; a present key is lost with probability `delta`, and `bounds` says so.
    pub fn new(inner: A, delta: f64) -> Self {
        Lossy {
            inner,
            delta,
            claim: delta,
            encodes: Arc::new(AtomicU64::new(0)),
        }
    }

    /// The same adapter reporting `claim` as its `delta_R` while still losing keys at the injected rate: an
    /// adapter whose bound is too optimistic (negative control of `present_decode`).
    #[doc(hidden)]
    #[must_use]
    pub fn claiming(mut self, claim: f64) -> Self {
        self.claim = claim;
        self
    }

    /// Calls of `encode` so far (clones share the count): how many setups a check built.
    pub fn encodes(&self) -> u64 {
        self.encodes.load(Ordering::Relaxed)
    }

    /// The wrapped adapter.
    pub fn inner(&self) -> &A {
        &self.inner
    }

    /// The injected `delta_R`.
    pub fn delta(&self) -> f64 {
        self.delta
    }
}

impl<A: Adapter> Lossy<A> {
    fn lost(&self, pp: &A::Public, key: &[u8]) -> bool {
        if self.delta <= 0.0 {
            return false;
        }
        let mut msg = pp.to_bytes();
        msg.extend_from_slice(key);
        let h = h64("testkit/lossy", &[0u8; 32], 0, &msg);
        // delta < 1 is checked at construction use; the cast saturates at u64::MAX.
        h < (self.delta.min(1.0) * 18_446_744_073_709_551_616.0) as u64
    }
}

impl<A: Adapter> Adapter for Lossy<A> {
    type Public = A::Public;
    type Private = A::Private;

    forward_adapter!();

    fn encode(
        &self,
        kv: &dyn KvSource,
        codec: &PayloadCodec,
        ctx: &mut BuildCtx,
    ) -> Result<Encoded<Self>> {
        self.encodes.fetch_add(1, Ordering::Relaxed);
        pass_encode(&self.inner, kv, codec, ctx)
    }

    fn decode(&self, pp: &Self::Public, key: &[u8], cells: &[&[u16]]) -> Option<Vec<u8>> {
        if self.lost(pp, key) {
            None
        } else {
            self.inner.decode(pp, key, cells)
        }
    }

    fn bounds(&self, pp: &Self::Public) -> AdapterBounds {
        let b = self.inner.bounds(pp);
        let extra = if self.claim > 0.0 {
            log2_prob(self.claim.log2())
        } else {
            Log2Prob::ZERO
        };
        AdapterBounds {
            log2_delta: b.log2_delta.union(extra),
            ..b
        }
    }
}

impl<A: Partite> Partite for Lossy<A> {}

impl<A: Windowed> Windowed for Lossy<A> {
    fn window(&self, pp: &Self::Public) -> Window {
        self.inner.window(pp)
    }
}

impl<A: UnitWindowed> UnitWindowed for Lossy<A> {}

impl<A: PickDecode> PickDecode for Lossy<A> {
    fn candidate_slots(&self, pp: &Self::Public) -> usize {
        self.inner.candidate_slots(pp)
    }
}

impl<A: SumDecode> SumDecode for Lossy<A> {
    fn coefficients(&self, pp: &Self::Public, key: &[u8], out: &mut [u16]) {
        self.inner.coefficients(pp, key, out);
    }

    fn check(&self, pp: &Self::Public, key: &[u8], merged: &[u16]) -> Option<Vec<u8>> {
        if self.lost(pp, key) {
            None
        } else {
            self.inner.check(pp, key, merged)
        }
    }
}

impl<A: Mergeable> Mergeable for Lossy<A> {
    fn slot_aligned(&self) -> bool {
        self.inner.slot_aligned()
    }
}

/// Claims `slot_aligned()`: the lie that lets rules A1 and A2 of Sigma_hom pass so that the per-key check A3 is
/// reachable on a packing mock.
#[derive(Clone, Debug)]
pub struct ClaimSlotAligned<A> {
    inner: A,
}

impl<A> ClaimSlotAligned<A> {
    /// Wrap `inner`.
    pub fn new(inner: A) -> Self {
        ClaimSlotAligned { inner }
    }
}

impl<A: Adapter> Adapter for ClaimSlotAligned<A> {
    type Public = A::Public;
    type Private = A::Private;

    forward_adapter!();

    fn encode(
        &self,
        kv: &dyn KvSource,
        codec: &PayloadCodec,
        ctx: &mut BuildCtx,
    ) -> Result<Encoded<Self>> {
        pass_encode(&self.inner, kv, codec, ctx)
    }

    fn decode(&self, pp: &Self::Public, key: &[u8], cells: &[&[u16]]) -> Option<Vec<u8>> {
        self.inner.decode(pp, key, cells)
    }

    fn bounds(&self, pp: &Self::Public) -> AdapterBounds {
        self.inner.bounds(pp)
    }
}

impl<A: Partite> Partite for ClaimSlotAligned<A> {}

impl<A: SumDecode> SumDecode for ClaimSlotAligned<A> {
    fn coefficients(&self, pp: &Self::Public, key: &[u8], out: &mut [u16]) {
        self.inner.coefficients(pp, key, out);
    }

    fn check(&self, pp: &Self::Public, key: &[u8], merged: &[u16]) -> Option<Vec<u8>> {
        self.inner.check(pp, key, merged)
    }
}

impl<A: Mergeable> Mergeable for ClaimSlotAligned<A> {
    fn merge(&self, pp: &Self::Public, cells: &[&[u16]], out: &mut [u16]) {
        self.inner.merge(pp, cells, out);
    }

    fn slot_aligned(&self) -> bool {
        true
    }
}

/// Implements `UnitWindowed` for any windowed adapter, whatever its segment length: the lie behind the
/// `unit_windowed` negative control (`FakeUnit<ToyBff>` has `tau = 8`).
#[derive(Clone, Debug)]
pub struct FakeUnit<A> {
    inner: A,
}

impl<A> FakeUnit<A> {
    /// Wrap `inner`.
    pub fn new(inner: A) -> Self {
        FakeUnit { inner }
    }
}

impl<A: Adapter> Adapter for FakeUnit<A> {
    type Public = A::Public;
    type Private = A::Private;

    forward_adapter!();

    fn encode(
        &self,
        kv: &dyn KvSource,
        codec: &PayloadCodec,
        ctx: &mut BuildCtx,
    ) -> Result<Encoded<Self>> {
        pass_encode(&self.inner, kv, codec, ctx)
    }

    fn decode(&self, pp: &Self::Public, key: &[u8], cells: &[&[u16]]) -> Option<Vec<u8>> {
        self.inner.decode(pp, key, cells)
    }

    fn bounds(&self, pp: &Self::Public) -> AdapterBounds {
        self.inner.bounds(pp)
    }
}

impl<A: Windowed> Windowed for FakeUnit<A> {
    fn window(&self, pp: &Self::Public) -> Window {
        self.inner.window(pp)
    }
}

impl<A: Windowed> UnitWindowed for FakeUnit<A> {}

impl<A: SumDecode> SumDecode for FakeUnit<A> {
    fn coefficients(&self, pp: &Self::Public, key: &[u8], out: &mut [u16]) {
        self.inner.coefficients(pp, key, out);
    }

    fn check(&self, pp: &Self::Public, key: &[u8], merged: &[u16]) -> Option<Vec<u8>> {
        self.inner.check(pp, key, merged)
    }
}

/// Deliberate bugs of [`FlawedLinear`]. Not part of the stable API.
#[doc(hidden)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LinearFlaw {
    /// `geometry` reports one row too many (`linear_adapter` L1).
    LyingGeometry,
    /// `decode` loses a fifth of the keys (`present_decode`).
    BrokenDecode,
    /// `decode` accepts garbage for one key in eight, far above the claimed `xi_R` (`absent_fp_rate`).
    AcceptsGarbage,
    /// `locate` differs between two calls (`deterministic`).
    NondeterministicLocate,
    /// `plan` reports a wrong lane count (`plan_matches_build`).
    BadPlan,
}

/// A linear adapter with one deliberate bug, generic over the adapter it wraps (negative controls of
/// `linear_adapter_conformance!`).
#[doc(hidden)]
#[derive(Debug)]
pub struct FlawedLinear<L> {
    inner: L,
    flaw: LinearFlaw,
    tick: std::sync::atomic::AtomicU64,
}

impl<L> FlawedLinear<L> {
    /// Wrap `inner`.
    pub fn new(inner: L, flaw: LinearFlaw) -> Self {
        FlawedLinear {
            inner,
            flaw,
            tick: std::sync::atomic::AtomicU64::new(0),
        }
    }
}

impl<L: LinearAdapter> LinearAdapter for FlawedLinear<L> {
    type Public = L::Public;
    type Private = L::Private;

    fn name(&self) -> String {
        format!("flawed-{}", self.inner.name())
    }
    fn fingerprint_bits(&self) -> u32 {
        self.inner.fingerprint_bits()
    }
    fn cell_width(&self, codec: &PayloadCodec) -> u32 {
        self.inner.cell_width(codec)
    }
    fn encode(
        &self,
        kv: &dyn KvSource,
        codec: &PayloadCodec,
        ctx: &mut BuildCtx,
    ) -> Result<LinearEncoded<Self>> {
        let e = self.inner.encode(kv, codec, ctx)?;
        Ok(LinearEncoded {
            db: e.db,
            public: e.public,
            private: e.private,
            report: e.report,
        })
    }
    fn codec(&self, pp: &Self::Public) -> PayloadCodec {
        self.inner.codec(pp)
    }
    fn geometry(&self, pp: &Self::Public) -> LinearGeometry {
        let mut g = self.inner.geometry(pp);
        if self.flaw == LinearFlaw::LyingGeometry {
            g.rows += 1;
        }
        g
    }
    fn locate(&self, pp: &Self::Public, key: &[u8]) -> QueryVector {
        let x = self.inner.locate(pp, key);
        if self.flaw == LinearFlaw::NondeterministicLocate
            && self.tick.fetch_add(1, std::sync::atomic::Ordering::Relaxed) % 2 == 1
        {
            if let QueryVector::Unit(r) = x {
                return QueryVector::Unit(r.saturating_sub(1));
            }
            if let QueryVector::Sparse(mut s) = x {
                s.pop();
                return QueryVector::Sparse(s);
            }
        }
        x
    }
    fn decode(&self, pp: &Self::Public, key: &[u8], y: &[u16]) -> Option<Vec<u8>> {
        let h = h64("testkit/flawed-linear", &[0u8; 32], 0, key);
        match self.flaw {
            LinearFlaw::BrokenDecode if h % 5 == 0 => None,
            LinearFlaw::AcceptsGarbage if h % 8 == 0 => {
                Some(vec![0; self.inner.codec(pp).value_bytes() as usize])
            }
            _ => self.inner.decode(pp, key, y),
        }
    }
    fn bounds(&self, pp: &Self::Public) -> AdapterBounds {
        self.inner.bounds(pp)
    }
    fn plan(&self, shape: StoreShape, codec: &PayloadCodec) -> LinearPlan {
        let mut p = self.inner.plan(shape, codec);
        if self.flaw == LinearFlaw::BadPlan {
            p.lanes += 1;
        }
        p
    }
}

//! `Interleave<A: Windowed>` (paper Proposition 1; the compiler is Fig. 9, Appendix D): turns a windowed adapter into a `d`-partite one
//! without changing the expansion or the error terms.
//!
//! Segment `b` of the array goes to part `b mod d` at segment `b / d`; a window of `d` consecutive segments
//! therefore has exactly one probe in each part. Part `j` holds `ceil((S - j) / d)` segments, so the parts have
//! natural unequal sizes when `d` does not divide `S` (D28); padding for equal-part PIRs is the construction's job.
use keyword_pir_core::*;

/// The permutation `pi` of Proposition 1 for a window `(S, tau, d)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InterleaveMap {
    s: u64,
    tau: u64,
    d: u32,
}

impl InterleaveMap {
    /// The map of a window; `None` unless `d >= 1`, `tau >= 1`, `S >= d` and `S * tau` fits `u64`.
    #[must_use]
    pub fn new(s: u64, tau: u64, d: u32) -> Option<Self> {
        if d == 0 || tau == 0 || s < u64::from(d) || s.checked_mul(tau).is_none() {
            return None;
        }
        Some(InterleaveMap { s, tau, d })
    }

    /// The map of a [`Window`].
    #[must_use]
    pub fn of_window(w: &Window) -> Option<Self> {
        Self::new(w.segments, w.tau, w.d)
    }

    /// Number of partitions `d`.
    #[must_use]
    pub fn parts(&self) -> u32 {
        self.d
    }

    /// Cells of the array, `S * tau`; equal to the sum of the part lengths.
    #[must_use]
    pub fn cells(&self) -> u64 {
        self.s * self.tau
    }

    /// Cells of part `j`: `ceil((S - j) / d) * tau`; `0` for `j >= d`.
    #[must_use]
    pub fn part_len(&self, j: u32) -> u64 {
        if j >= self.d {
            return 0;
        }
        (self.s - u64::from(j)).div_ceil(u64::from(self.d)) * self.tau
    }

    /// `pi(i)`: the part and the position in it of array cell `i`; `None` past the array.
    #[must_use]
    pub fn forward(&self, i: u64) -> Option<(u32, u64)> {
        if i >= self.cells() {
            return None;
        }
        let (b, o) = (i / self.tau, i % self.tau);
        let d = u64::from(self.d);
        let part = u32::try_from(b % d).ok()?;
        Some((part, (b / d) * self.tau + o))
    }

    /// The part of array cell `i`.
    #[must_use]
    pub fn part_of(&self, i: u64) -> Option<u32> {
        self.forward(i).map(|x| x.0)
    }

    /// `pi^-1`: the array cell stored at `(part, pos)`; `None` outside the parts.
    #[must_use]
    pub fn inverse(&self, part: u32, pos: u64) -> Option<u64> {
        if pos >= self.part_len(part) {
            return None;
        }
        let (q, o) = (pos / self.tau, pos % self.tau);
        let b = q * u64::from(self.d) + u64::from(part);
        Some(b * self.tau + o)
    }

    /// Scatter an array into its parts (segment `b` to part `b mod d`).
    #[allow(clippy::needless_pass_by_value)] // by value on purpose: `src` is freed inside the timed `interleave` phase of Setup
    pub fn scatter(&self, src: CellArray) -> Result<Vec<CellArray>> {
        if src.len() != self.cells() {
            return Err(Error::ShapeMismatch {
                what: "interleave source cells",
                expected: self.cells(),
                got: src.len(),
            });
        }
        let (space, width) = (src.space(), src.width());
        let seg = usize::try_from(self.tau)
            .ok()
            .and_then(|t| t.checked_mul(width as usize))
            .ok_or_else(|| Error::invalid("segment too large"))?;
        // Part lengths are known, so no part is reallocated while it grows.
        let mut data: Vec<Vec<u16>> = (0..self.d)
            .map(|j| {
                usize::try_from(self.part_len(j))
                    .ok()
                    .and_then(|c| c.checked_mul(width as usize))
                    .map(Vec::with_capacity)
                    .ok_or_else(|| Error::invalid("part too large"))
            })
            .collect::<Result<_>>()?;
        for (b, chunk) in src.as_slice().chunks(seg).enumerate() {
            data[b % self.d as usize].extend_from_slice(chunk);
        }
        data.into_iter()
            .map(|v| CellArray::new_trusted(space, width, v))
            .collect()
    }
}

/// Probe value for a position the map cannot place: rejected by the PIR (R4: no dummy probes).
const NOWHERE: Probe = Probe {
    part: u32::MAX,
    pos: u64::MAX,
};

/// The compiler `Interleave`. `Public` is the inner `Public`: `pi` is a function of `window(pp)`.
#[derive(Clone, Debug)]
pub struct Interleave<A> {
    inner: A,
}

impl<A: Windowed> Interleave<A> {
    /// Wrap a windowed adapter. The bound is on this impl block, so `Interleave::new(non_windowed)` reads as
    /// "`X` is not d-windowed" with the fix named.
    #[must_use]
    pub fn new(inner: A) -> Self {
        Interleave { inner }
    }

    /// The wrapped adapter.
    pub fn inner(&self) -> &A {
        &self.inner
    }

    fn map(&self, pp: &A::Public) -> Option<InterleaveMap> {
        let w = self.inner.window(pp);
        if w.d as usize != self.inner.probes() {
            return None;
        }
        InterleaveMap::of_window(&w)
    }
}

impl<A: Windowed> Adapter for Interleave<A> {
    type Public = A::Public;
    type Private = A::Private;

    fn name(&self) -> String {
        format!("interleave({})", self.inner.name())
    }

    fn probes(&self) -> usize {
        self.inner.probes()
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
    ) -> Result<Encoded<Self>> {
        let Encoded {
            db,
            public,
            private,
            report,
        } = self.inner.encode(kv, codec, ctx)?;
        let map = self
            .map(&public)
            .ok_or(Error::invariant("Interleave needs a window with S >= d"))?;
        // A third-party windowed adapter that does not list d consecutive segments is a bug, not an input.
        let mut probes = Vec::new();
        let mut key = Vec::new();
        for i in 0..kv.len().min(256) {
            kv.key_into(i, &mut key)?;
            self.inner.locate(&public, &key, &mut probes);
            let mut residues: Vec<u64> = probes
                .iter()
                .map(|p| (p.pos / map.tau) % u64::from(map.d))
                .collect();
            residues.sort_unstable();
            residues.dedup();
            if residues.len() != map.d as usize {
                return Err(Error::invariant(
                    "a window does not cover d distinct residues of its segments",
                ));
            }
        }
        let mut parts = db.into_parts();
        let (Some(src), true) = (parts.pop(), parts.is_empty()) else {
            return Err(Error::invariant("Interleave needs a single-part adapter"));
        };
        let parts = ctx.phase("interleave", || map.scatter(src))?;
        Ok(Encoded {
            db: RelaxedDb::new(parts)?,
            public,
            private,
            report,
        })
    }

    fn codec(&self, pp: &Self::Public) -> PayloadCodec {
        self.inner.codec(pp)
    }

    fn geometry(&self, pp: &Self::Public) -> Geometry {
        let cell_width = self.inner.geometry(pp).cell_width;
        let part_lens = self
            .map(pp)
            .map(|m| (0..m.d).map(|j| m.part_len(j)).collect())
            .unwrap_or_default();
        Geometry {
            part_lens,
            cell_width,
        }
    }

    fn part_len(&self, pp: &Self::Public, part: u32) -> u64 {
        self.map(pp).map_or(0, |m| m.part_len(part))
    }

    fn locate(&self, pp: &Self::Public, key: &[u8], out: &mut Vec<Probe>) {
        out.clear();
        out.resize(self.probes(), NOWHERE);
        let Some(map) = self.map(pp) else { return };
        let mut raw = Vec::with_capacity(self.probes());
        self.inner.locate(pp, key, &mut raw);
        for p in &raw {
            if let Some((nu, y)) = map.forward(p.pos) {
                if let Some(slot) = out.get_mut(nu as usize) {
                    *slot = Probe { part: nu, pos: y };
                }
            }
        }
    }

    fn decode(&self, pp: &Self::Public, key: &[u8], cells: &[&[u16]]) -> Option<Vec<u8>> {
        let map = self.map(pp)?;
        if cells.len() != self.probes() {
            return None;
        }
        let mut raw = Vec::with_capacity(self.probes());
        self.inner.locate(pp, key, &mut raw);
        let ordered: Option<Vec<&[u16]>> = raw
            .iter()
            .map(|p| {
                map.part_of(p.pos)
                    .and_then(|nu| cells.get(nu as usize).copied())
            })
            .collect();
        self.inner.decode(pp, key, &ordered?)
    }

    fn bounds(&self, pp: &Self::Public) -> AdapterBounds {
        self.inner.bounds(pp)
    }

    fn plan(&self, shape: StoreShape, codec: &PayloadCodec) -> AdapterPlan {
        let mut plan = self.inner.plan(shape, codec);
        // An unusable window (`S < d`, or none) is an unbuildable layout: an empty shape, which every PIR's
        // `plan` refuses, so the keyword-level plan fails where `encode` does (D107).
        plan.parts = match plan.window.as_ref().and_then(InterleaveMap::of_window) {
            Some(m) => (0..m.d).map(|j| m.part_len(j)).collect(),
            None => vec![0; plan.d as usize],
        };
        plan.window = None;
        plan
    }
}

impl<A: Windowed> Partite for Interleave<A> {}

impl<A: Windowed + PickDecode> PickDecode for Interleave<A> {
    fn candidate_slots(&self, pp: &Self::Public) -> usize {
        self.inner.candidate_slots(pp)
    }
}

impl<A: Windowed + SumDecode> SumDecode for Interleave<A> {
    /// The coefficients are permuted with the cells (pitfall P3): our probe order is partition order, the inner
    /// adapter's is window order. An all-ones adapter would hide a missing permutation.
    fn coefficients(&self, pp: &Self::Public, key: &[u8], out: &mut [u16]) {
        out.fill(0);
        let Some(map) = self.map(pp) else { return };
        let mut raw = Vec::with_capacity(self.probes());
        self.inner.locate(pp, key, &mut raw);
        let mut c = vec![0u16; raw.len()];
        self.inner.coefficients(pp, key, &mut c);
        for (p, &coef) in raw.iter().zip(&c) {
            if let Some(slot) = map.part_of(p.pos).and_then(|nu| out.get_mut(nu as usize)) {
                *slot = coef;
            }
        }
    }

    fn check(&self, pp: &Self::Public, key: &[u8], merged: &[u16]) -> Option<Vec<u8>> {
        self.inner.check(pp, key, merged)
    }
}

impl<A: Windowed + Mergeable> Mergeable for Interleave<A> {
    fn merge(&self, pp: &Self::Public, cells: &[&[u16]], out: &mut [u16]) {
        // Merge is a plain sum, so the order does not matter; hand the cells to the inner merge unchanged.
        self.inner.merge(pp, cells, out);
    }

    fn slot_aligned(&self) -> bool {
        self.inner.slot_aligned()
    }
}

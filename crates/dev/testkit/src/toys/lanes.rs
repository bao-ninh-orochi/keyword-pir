//! Two toy [`LaneStructure`]s: the banded `F_2` elimination of the Ribbon ([`ToyRibbonLane`], 8-bit band) and a
//! rank-one structure whose item is a unit vector ([`ToyLaneStruct`]). The second keeps
//! `lane_structure_conformance!` from being Ribbon-specific.
use super::*;
use keyword_pir_core::lane::{Insertion, LaneStructure};
use keyword_pir_core::rand_core::{Rng, SeedableRng};
use rand_chacha::ChaCha20Rng;

/// Seed labels of the toy lane structures (open registry, D12): the public band seed and the free rows of each.
const RIBBON_BAND_LABEL: &str = "toy-ribbon/band";
const RIBBON_FREE_LABEL: &str = "toy-ribbon/free";
const STRUCT_FREE_LABEL: &str = "toy-lane-struct/free";

/// Default band width `beta` of [`ToyRibbonLane`] (the width the lane tests and pins assume).
const BETA: u32 = 8;

/// Deliberate bugs of the toy lane structures. Not part of the stable API.
#[doc(hidden)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LaneFlaw {
    /// A rejected insertion changes the lane (`T1`).
    RejectMutates,
    /// The first offer into an empty lane is rejected (`T3`).
    RejectsFirst,
    /// A full lane accepts again (`T3`).
    FullAccepts,
    /// `solve` breaks the first equation (`T2`).
    SolveWrong,
    /// The free rows depend on the order of the items (`T4`).
    OrderDependentSolve,
}

/// A band: ones at rows `start + j` for the set bits `j` of `bits` (bit 0 is always set).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RBand {
    /// First row.
    pub start: u32,
    /// Coefficient bits.
    pub bits: u32,
}

/// One lane under construction: the echelon pivots over `F_2`, the number of accepted bands, and a counter of
/// rejections (always 0 unless the `RejectMutates` bug is on).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RLane {
    pivots: Vec<u32>,
    count: u32,
    rejects: u32,
}

/// Seeds and `beta` shared by every lane of a [`ToyRibbonLane`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RibPublic {
    /// The band seed.
    pub seed: [u8; 32],
    /// The band width.
    pub beta: u32,
}
wire_struct!(RibPublic { seed, beta });

/// The toy Ribbon lane structure: items are `beta`-bit bands (8 unless [`ToyRibbonLane::with_beta`] says
/// otherwise), solving is `kappa` passes of banded elimination over `F_2`. A band of `beta` bits places about
/// `2^(beta/4)` keys in one lane before a dependent band appears, so the single-array adapter widens it.
#[derive(Clone, Debug)]
pub struct ToyRibbonLane {
    flaw: Option<LaneFlaw>,
    beta: u32,
}

impl Default for ToyRibbonLane {
    fn default() -> Self {
        ToyRibbonLane::new()
    }
}

impl ToyRibbonLane {
    /// The honest structure.
    pub fn new() -> Self {
        ToyRibbonLane {
            flaw: None,
            beta: BETA,
        }
    }

    /// The same structure with band width `beta` in `2..=32`.
    #[must_use]
    pub fn with_beta(mut self, beta: u32) -> Self {
        self.beta = beta.clamp(2, 32);
        self
    }

    /// The same structure with one deliberate bug.
    #[doc(hidden)]
    #[must_use]
    pub fn with_flaw(mut self, f: LaneFlaw) -> Self {
        self.flaw = Some(f);
        self
    }

    fn has(&self, f: LaneFlaw) -> bool {
        self.flaw == Some(f)
    }

    /// Insert `band` into the pivot table, returning the elimination steps, or `None` if it is dependent. Only
    /// writes the table when the band is independent.
    fn eliminate(pivots: &mut [u32], band: &RBand) -> core::result::Result<(u64, usize), u64> {
        let (mut s, mut b, mut steps) = (band.start as usize, band.bits, 0u64);
        loop {
            steps += 1;
            match pivots.get(s) {
                None => return Err(steps),
                Some(0) => return Ok((steps, s)),
                Some(&p) => {
                    b ^= p;
                    if b == 0 {
                        return Err(steps);
                    }
                    let tz = b.trailing_zeros();
                    b >>= tz;
                    s += tz as usize;
                }
            }
        }
    }
}

impl LaneStructure for ToyRibbonLane {
    type Public = RibPublic;
    type Item = RBand;
    type Lane = RLane;

    fn name(&self) -> String {
        "toy-ribbon-lane".into()
    }

    fn derive_public(&self, seed: &Seed) -> RibPublic {
        RibPublic {
            seed: *seed.derive(RIBBON_BAND_LABEL).as_bytes(),
            beta: self.beta,
        }
    }

    fn min_rows(&self) -> u32 {
        self.beta
    }

    fn item(&self, pp: &RibPublic, rho: u32, key: &[u8]) -> RBand {
        let span = u64::from(rho.saturating_sub(self.beta)) + 1;
        let start = below("toy-ribbon/start", &pp.seed, 0, key, span);
        let low =
            u32::try_from(h64("toy-ribbon/bits", &pp.seed, 0, key) & 0xffff_ffff).unwrap_or(0);
        let bits = (low & (u32::MAX >> (32 - self.beta))) | 1;
        RBand {
            start: u32::try_from(start).unwrap_or(0),
            bits,
        }
    }

    fn query_of(&self, item: &RBand) -> QueryVector {
        QueryVector::Sparse(
            (0..self.beta)
                .filter(|j| (item.bits >> j) & 1 == 1)
                .map(|j| (item.start + j, 1))
                .collect(),
        )
    }

    fn lane_hash(&self, pp: &RibPublic, key: &[u8], lanes: u32) -> u32 {
        u32::try_from(below("toy-ribbon/lane", &pp.seed, 0, key, u64::from(lanes))).unwrap_or(0)
    }

    fn new_lane(&self, rho: u32) -> Result<RLane> {
        if rho < self.beta {
            return Err(Error::invalid("ToyRibbonLane needs rho >= beta"));
        }
        Ok(RLane {
            pivots: vec![0; rho as usize],
            count: 0,
            rejects: 0,
        })
    }

    fn try_insert(&self, lane: &mut RLane, item: &RBand, _id: u32) -> Insertion {
        if self.has(LaneFlaw::RejectsFirst) && lane.count == 0 {
            return Insertion::Rejected { steps: 0 };
        }
        match Self::eliminate(&mut lane.pivots, item) {
            Ok((steps, at)) => {
                // Eliminate again to learn the normalised band; the table is written only now.
                let (mut s, mut b) = (item.start as usize, item.bits);
                while s < at {
                    b ^= lane.pivots[s];
                    let tz = b.trailing_zeros();
                    b >>= tz;
                    s += tz as usize;
                }
                lane.pivots[at] = b;
                lane.count += 1;
                Insertion::Accepted { steps }
            }
            Err(steps) => {
                if self.has(LaneFlaw::RejectMutates) {
                    lane.rejects += 1;
                }
                Insertion::Rejected { steps }
            }
        }
    }

    fn is_full(&self, lane: &RLane) -> bool {
        lane.count as usize >= lane.pivots.len()
    }

    fn solve(
        &self,
        pp: &RibPublic,
        rho: u32,
        items: &[RBand],
        recs: &dyn LaneRecords,
        seed: &Seed,
    ) -> Result<Vec<u16>> {
        if pp.beta != self.beta || rho < self.beta {
            return Err(Error::invalid("ToyRibbonLane: bad beta or rho"));
        }
        if items.len() != recs.len() {
            return Err(Error::ShapeMismatch {
                what: "lane records",
                expected: items.len() as u64,
                got: recs.len() as u64,
            });
        }
        let (rho, w) = (rho as usize, recs.record_cells() as usize);
        let space = recs.space();
        let kappa = space.kappa();
        let mask = space.mask();
        let total = rho
            .checked_mul(w)
            .filter(|&t| t <= (1 << 28))
            .ok_or(Error::TooLarge {
                what: "toy lane solution",
                words: u64::MAX,
                max: 1 << 28,
            })?;
        // Replay the bands to find the pivot rows.
        let mut pivots = vec![0u32; rho];
        for band in items {
            let (_, at) = Self::eliminate(&mut pivots, band)
                .map_err(|_| Error::invariant("a dependent band was handed to solve"))?;
            let (mut s, mut b) = (band.start as usize, band.bits);
            while s < at {
                b ^= pivots[s];
                let tz = b.trailing_zeros();
                b >>= tz;
                s += tz as usize;
            }
            pivots[at] = b;
        }
        let mut x = vec![0u16; total];
        let mut rng = seed.derive(RIBBON_FREE_LABEL).expand::<ChaCha20Rng>();
        for r in (0..rho).filter(|&r| pivots[r] == 0) {
            for v in &mut x[r * w..(r + 1) * w] {
                *v = u16::try_from(rng.next_u64() & u64::from(mask)).unwrap_or(0);
            }
        }
        if self.has(LaneFlaw::OrderDependentSolve) {
            if let (Some(first), Some(r)) = (items.first(), (0..rho).find(|&r| pivots[r] == 0)) {
                x[r * w] =
                    x[r * w].wrapping_add(u16::try_from(first.bits & 0xffff).unwrap_or(0)) & mask;
            }
        }
        let mut rec = vec![0u16; items.len() * w];
        for (i, chunk) in rec.chunks_mut(w.max(1)).enumerate() {
            recs.write_record(i, chunk);
        }
        for t in 0..kappa {
            let (mut pbits, mut prhs) = (vec![0u32; rho], vec![Vec::<u8>::new(); rho]);
            for (i, band) in items.iter().enumerate() {
                let mut rhs: Vec<u8> = (0..w)
                    .map(|e| {
                        let mut r = i64::from(rec[i * w + e]);
                        for j in (0..self.beta).filter(|j| (band.bits >> j) & 1 == 1) {
                            r -= i64::from(x[(band.start as usize + j as usize) * w + e]);
                        }
                        u8::try_from((r.rem_euclid(1i64 << kappa) >> t) & 1).unwrap_or(0)
                    })
                    .collect();
                let (mut s, mut b) = (band.start as usize, band.bits);
                loop {
                    if pbits[s] == 0 {
                        pbits[s] = b;
                        prhs[s] = rhs;
                        break;
                    }
                    b ^= pbits[s];
                    for (a, p) in rhs.iter_mut().zip(&prhs[s]) {
                        *a ^= p;
                    }
                    if b == 0 {
                        break;
                    }
                    let tz = b.trailing_zeros();
                    b >>= tz;
                    s += tz as usize;
                }
            }
            let mut y = vec![0u8; total];
            for s in (0..rho).rev().filter(|&s| pbits[s] != 0) {
                let mut v = prhs[s].clone();
                for j in (1..self.beta as usize).filter(|j| (pbits[s] >> j) & 1 == 1) {
                    if let Some(row) = y.get((s + j) * w..(s + j + 1) * w) {
                        for (a, b) in v.iter_mut().zip(row) {
                            *a ^= b;
                        }
                    }
                }
                y[s * w..(s + 1) * w].copy_from_slice(&v);
            }
            for (a, &b) in x.iter_mut().zip(&y) {
                *a |= u16::from(b) << t;
            }
        }
        if self.has(LaneFlaw::SolveWrong) {
            if let Some(first) = items.first() {
                let at = first.start as usize * w;
                x[at] = x[at].wrapping_add(1) & mask;
            }
        }
        Ok(x)
    }
}

/// One lane of [`ToyLaneStruct`]: which rows hold an item.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ULane {
    used: Vec<bool>,
    n: u32,
}

/// A rank-one structure: the item of a key is the unit vector `e_{h(key) mod rho}`; a lane accepts an item iff
/// its row is free and is full after `rho` items; the solution places the records.
#[derive(Clone, Debug, Default)]
pub struct ToyLaneStruct {
    flaw: Option<LaneFlaw>,
}

impl ToyLaneStruct {
    /// The honest structure.
    pub fn new() -> Self {
        ToyLaneStruct { flaw: None }
    }

    /// The same structure with one deliberate bug.
    #[doc(hidden)]
    #[must_use]
    pub fn with_flaw(mut self, f: LaneFlaw) -> Self {
        self.flaw = Some(f);
        self
    }
}

impl LaneStructure for ToyLaneStruct {
    type Public = ();
    type Item = u32;
    type Lane = ULane;

    fn name(&self) -> String {
        "toy-lane-struct".into()
    }

    fn derive_public(&self, _seed: &Seed) {}

    fn min_rows(&self) -> u32 {
        2
    }

    fn item(&self, _pp: &(), rho: u32, key: &[u8]) -> u32 {
        u32::try_from(below(
            "toy-lane-struct/row",
            &[0; 32],
            0,
            key,
            u64::from(rho),
        ))
        .unwrap_or(0)
    }

    fn query_of(&self, item: &u32) -> QueryVector {
        QueryVector::Unit(*item)
    }

    fn lane_hash(&self, _pp: &(), key: &[u8], lanes: u32) -> u32 {
        u32::try_from(below(
            "toy-lane-struct/lane",
            &[0; 32],
            0,
            key,
            u64::from(lanes),
        ))
        .unwrap_or(0)
    }

    fn new_lane(&self, rho: u32) -> Result<ULane> {
        if rho < 2 {
            return Err(Error::invalid("ToyLaneStruct needs rho >= 2"));
        }
        Ok(ULane {
            used: vec![false; rho as usize],
            n: 0,
        })
    }

    fn try_insert(&self, lane: &mut ULane, item: &u32, _id: u32) -> Insertion {
        let full = lane.n as usize >= lane.used.len();
        if self.flaw == Some(LaneFlaw::FullAccepts) && full {
            return Insertion::Accepted { steps: 0 };
        }
        match lane.used.get_mut(*item as usize) {
            Some(u) if !*u => {
                *u = true;
                lane.n += 1;
                Insertion::Accepted { steps: 1 }
            }
            _ => Insertion::Rejected { steps: 1 },
        }
    }

    fn is_full(&self, lane: &ULane) -> bool {
        lane.n as usize >= lane.used.len()
    }

    fn solve(
        &self,
        _pp: &(),
        rho: u32,
        items: &[u32],
        recs: &dyn LaneRecords,
        seed: &Seed,
    ) -> Result<Vec<u16>> {
        if items.len() != recs.len() {
            return Err(Error::ShapeMismatch {
                what: "lane records",
                expected: items.len() as u64,
                got: recs.len() as u64,
            });
        }
        let (rho, w) = (rho as usize, recs.record_cells() as usize);
        let mask = recs.space().mask();
        let mut x = vec![0u16; rho * w];
        let mut taken = vec![false; rho];
        for (i, &r) in items.iter().enumerate() {
            let r = r as usize;
            if r >= rho || taken[r] {
                return Err(Error::invariant("a dependent item was handed to solve"));
            }
            taken[r] = true;
            recs.write_record(i, &mut x[r * w..(r + 1) * w]);
        }
        let mut rng = seed.derive(STRUCT_FREE_LABEL).expand::<ChaCha20Rng>();
        for r in (0..rho).filter(|&r| !taken[r]) {
            for v in &mut x[r * w..(r + 1) * w] {
                *v = u16::try_from(rng.next_u64() & u64::from(mask)).unwrap_or(0);
            }
        }
        Ok(x)
    }
}

// `ChaCha20Rng: SeedableRng` is needed for `Seed::expand`.
const _: fn() = || {
    fn needs<R: SeedableRng<Seed = [u8; 32]>>() {}
    needs::<ChaCha20Rng>();
};

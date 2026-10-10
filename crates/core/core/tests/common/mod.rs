//! A toy banded lane structure shared by the lane-placement tests: a 32-bit band over F2 with
//! the elimination walk of the Ribbon (`beta = 32`), so the placement policies run against real
//! rank behaviour without depending on the ribbon crate (core cannot dev-depend on it).
#![allow(dead_code)]

use keyword_pir_core::lane::{Insertion, LaneRecords, LaneStructure};
use keyword_pir_core::{Error, QueryVector, Result, Seed};
use rand_chacha::ChaCha20Rng;
use rand_core::{Rng, SeedableRng};
use std::collections::HashMap;

/// Band width of the toy.
pub const BETA: u32 = 32;

/// A band: start row and a 32-bit coefficient word with bit 0 set.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TBand {
    pub start: u32,
    pub bits: u32,
}

/// One lane: the pivot table (row to reduced word, 0 = no pivot).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TLane {
    pub pivots: Vec<u32>,
    pub count: u32,
}

pub struct Toy;

impl LaneStructure for Toy {
    type Public = ();
    type Item = TBand;
    type Lane = TLane;

    fn name(&self) -> String {
        "toy-band32".into()
    }
    fn derive_public(&self, _seed: &Seed) {}
    fn min_rows(&self) -> u32 {
        BETA
    }
    fn item(&self, _pp: &(), rho: u32, key: &[u8]) -> TBand {
        let h = keyword_pir_hash::hash_u64("toy/band", &[0; 32], 0, key);
        let span = u64::from(rho.saturating_sub(BETA)) + 1;
        TBand {
            start: u32::try_from(h % span).unwrap(),
            bits: u32::try_from((h >> 24) & 0xffff_ffff).unwrap() | 1,
        }
    }
    fn query_of(&self, item: &TBand) -> QueryVector {
        QueryVector::Sparse(
            (0..BETA)
                .filter(|j| (item.bits >> j) & 1 == 1)
                .map(|j| (item.start + j, 1))
                .collect(),
        )
    }
    fn lane_hash(&self, _pp: &(), key: &[u8], lanes: u32) -> u32 {
        u32::try_from(keyword_pir_hash::hash_u64("toy/lane", &[0; 32], 0, key) % u64::from(lanes))
            .unwrap()
    }
    fn new_lane(&self, rho: u32) -> Result<TLane> {
        if rho < BETA {
            return Err(Error::invalid("rho below beta"));
        }
        Ok(TLane {
            pivots: vec![0; rho as usize],
            count: 0,
        })
    }
    fn try_insert(&self, lane: &mut TLane, item: &TBand, _id: u32) -> Insertion {
        let (mut s, mut c, mut steps) = (item.start as usize, item.bits, 0u64);
        loop {
            let p = lane.pivots[s];
            if p == 0 {
                lane.pivots[s] = c;
                lane.count += 1;
                return Insertion::Accepted { steps };
            }
            steps += 1;
            c ^= p;
            if c == 0 {
                return Insertion::Rejected { steps };
            }
            let tz = c.trailing_zeros();
            s += tz as usize;
            c >>= tz;
        }
    }
    fn is_full(&self, lane: &TLane) -> bool {
        lane.count as usize == lane.pivots.len()
    }
    fn solve(
        &self,
        _pp: &(),
        rho: u32,
        _items: &[TBand],
        recs: &dyn LaneRecords,
        _seed: &Seed,
    ) -> Result<Vec<u16>> {
        Ok(vec![0; rho as usize * recs.record_cells() as usize])
    }
}

/// A literal port of the original simulation's `insert` (independent oracle for the toy).
pub fn oracle_insert(piv: &mut HashMap<u32, u32>, mut s: u32, mut c: u32) -> bool {
    while c != 0 {
        let tz = c.trailing_zeros();
        s += tz;
        c >>= tz;
        match piv.get(&s) {
            None => {
                piv.insert(s, c);
                return true;
            }
            Some(&p) => c ^= p,
        }
    }
    false
}

/// A fresh valid band for `rho` rows, drawn like the Python studies:
/// `s0 = randrange(0, rho - beta + 1); c0 = getrandbits(beta) | 1`.
pub fn random_band(rng: &mut ChaCha20Rng, rho: u32) -> TBand {
    let span = u64::from(rho - BETA) + 1;
    TBand {
        start: u32::try_from(rng.next_u64() % span).unwrap(),
        bits: rng.next_u32() | 1,
    }
}

pub fn rng(seed: u64) -> ChaCha20Rng {
    ChaCha20Rng::seed_from_u64(seed)
}

/// The band `(0, 1 | 1 << i)` for `i >= 1` (and `(0, 1)` for `i = 0`): `BETA` of them, offered in
/// order to one empty lane, are accepted one after another and fill it when `rho == BETA`.
pub fn filler(i: u32) -> TBand {
    TBand {
        start: 0,
        bits: if i == 0 { 1 } else { 1 | (1u32 << i) },
    }
}

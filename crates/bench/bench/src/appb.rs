// PORTED-FROM: LanePIR crates/lanepir-bench/src/bff_alignment.rs @ 13b6a5a4cc3f17970893baf998638be9bd0509ad (Apache-2.0)
// Changed: only the count of keys whose probes share a lane (and a row) is kept (`appb-servable`, App. B); probes come from `keyword_pir_bff::positions` under the attempt-0 seed `Seed::from_u64(seed).derive_indexed("bff/attempt", 0)`; the F2 rank tally, the record layouts and the old CSV header are dropped; rows go to `appb.csv` through `RowBuilder`.

//! `appb`: the Appendix B count. A BFF over `m` keys has `N = array_len` cells; laid out row-major on `L` lanes
//! (cell `i` sits in row `i / L` and lane `i mod L`), a key is servable by one linear answer when its `arity`
//! probes share a lane. With `L = 69` and `m = 10^6` the paper expects about 210 such keys.
//!
//! A key's start segment `s` is uniform over `segment_count` values and its probe `j` is uniform and independent
//! over segment `s + j`, whose cells are `(s + j) * sl + u` with `u` uniform in `[0, sl)`. Hence
//! `P[one lane] = (1 / segment_count) * sum_s sum_l prod_j p_{s+j}(l)` with
//! `p_t(l) = #{u : (t sl + u) mod L = l} / sl` ([`expected_one_lane`], exact).

use keyword_pir_bff::{ATTEMPT_LABEL, BffGeometry, positions};
use keyword_pir_core::Seed;
use keyword_pir_recipe::ResolvedRecipe;

use crate::csv::{Kind, RowBuilder};
use crate::env::{RunMeta, SetupMode};
use crate::error::BenchError;
use crate::workload::key_bytes;

/// Counts over a key set for one `(geometry, lanes)`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Tally {
    /// Keys examined.
    pub keys: u64,
    /// Keys whose probes share one lane.
    pub one_lane: u64,
    /// Keys whose probes share one row.
    pub one_row: u64,
    /// Keys with a shared lane or a shared row.
    pub lane_or_row: u64,
}

/// The probe cells of every key `le64(0..keys)` under `geometry` and the attempt-0 seed of `seed`.
#[must_use]
pub fn probe_cells(geometry: &BffGeometry, seed: u64, keys: u64) -> Vec<[u32; 4]> {
    let attempt = *Seed::from_u64(seed)
        .derive_indexed(ATTEMPT_LABEL, 0)
        .as_bytes();
    (0..keys)
        .map(|i| positions(geometry, &attempt, &key_bytes(i)).slots)
        .collect()
}

/// Tally the first `arity` probes of each key on a row-major layout of `lanes` lanes.
#[must_use]
pub fn tally(cells: &[[u32; 4]], arity: usize, lanes: u32) -> Tally {
    let k = lanes.max(1);
    let mut t = Tally::default();
    for c in cells {
        let probes = &c[..arity.min(4)];
        let lane0 = probes[0] % k;
        let row0 = probes[0] / k;
        let one_lane = probes.iter().all(|&i| i % k == lane0);
        let one_row = probes.iter().all(|&i| i / k == row0);
        t.keys += 1;
        t.one_lane += u64::from(one_lane);
        t.one_row += u64::from(one_row);
        t.lane_or_row += u64::from(one_lane || one_row);
    }
    t
}

/// Exact `P[all probes in one lane]` for `lanes` lanes (module docs).
#[must_use]
pub fn expected_one_lane(geometry: &BffGeometry, lanes: u32) -> f64 {
    if lanes <= 1 {
        return 1.0;
    }
    let sl = u64::from(geometry.segment_len());
    let k64 = u64::from(lanes);
    let arity = geometry.arity() as usize;
    let segs = u64::from(geometry.num_blocks());
    let (q, r) = (sl / k64, sl % k64);
    // p[t][l]: probability that a cell uniform in segment t has lane l (counts are far below 2^53).
    #[allow(clippy::cast_precision_loss)]
    let p: Vec<Vec<f64>> = (0..segs)
        .map(|t| {
            let base = (t * sl) % k64;
            let mut row = vec![q as f64 / sl as f64; lanes as usize];
            for off in 0..r {
                let l = usize::try_from((base + off) % k64).unwrap_or(0);
                row[l] = (q + 1) as f64 / sl as f64;
            }
            row
        })
        .collect();
    let starts = geometry.segment_count() as usize;
    let mut total = 0.0;
    for s in 0..starts {
        for l in 0..lanes as usize {
            total += (0..arity).map(|j| p[s + j][l]).product::<f64>();
        }
    }
    total / starts as f64
}

/// The point of the `(lanes, seed)` grid one `appb.csv` row is measured at, with its wall time.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GridPoint {
    /// Lane count `L`.
    pub lanes: u32,
    /// The attempt-0 seed of the probe cells.
    pub seed: u64,
    /// Probe time of the seed plus the time of this tally, in seconds.
    pub wall_s: f64,
}

/// One `appb.csv` row.
///
/// # Errors
/// [`BenchError::Schema`] / [`BenchError::CsvField`] from the row.
pub fn row_of(
    t: &Tally,
    geometry: &BffGeometry,
    at: GridPoint,
    meta: &RunMeta,
    r: &ResolvedRecipe,
    table: &str,
) -> Result<RowBuilder, BenchError> {
    let GridPoint {
        lanes,
        seed,
        wall_s,
    } = at;
    let mut row = RowBuilder::new(Kind::Appb);
    row.set("bench", "appb")?;
    row.set("recipe", r.base_id())?;
    row.set("variant", format!("{}@L{lanes}", r.base_id()))?;
    row.set("config", r.hash().short())?;
    row.set("schema", Kind::Appb.schema_id())?;
    row.set("table", table)?;
    row.set("run_id", &meta.run_id)?;
    row.set("git_commit", &meta.git_commit)?;
    row.set("machine", &meta.machine)?;
    row.set("rustc", &meta.rustc)?;
    row.set("rustflags", &meta.rustflags)?;
    row.set("target_features", &meta.target_features)?;
    row.set("setup_mode", SetupMode::None)?;
    row.set("profile", r.profile.as_str())?;
    row.set("path", "typed")?;
    row.set("insecure", 0)?;
    row.set("m", t.keys)?;
    row.set("arity", geometry.arity())?;
    row.set("seed", seed)?;
    row.set("array_len", geometry.array_len())?;
    row.blank("w")?;
    row.set("lanes", lanes)?;
    row.set("same_lane", t.one_lane)?;
    #[allow(clippy::cast_precision_loss)]
    row.set(
        "expected_same_lane",
        expected_one_lane(geometry, lanes) * t.keys as f64,
    )?;
    row.set("same_row", t.one_row)?;
    row.set("lane_or_row", t.lane_or_row)?;
    row.set("wall_s", wall_s)?;
    row.set("jobs", 1)?;
    Ok(row)
}

/// Run the count for every `(lanes, seed)`.
///
/// # Errors
/// [`BenchError::InvalidArgs`] for an unusable arity or `m`.
pub fn run(
    m: u64,
    arity: u32,
    lanes: &[u32],
    seeds: &[u64],
    meta: &RunMeta,
    r: &ResolvedRecipe,
    table: &str,
) -> Result<Vec<RowBuilder>, BenchError> {
    let geometry = BffGeometry::for_keys(arity, m).map_err(|e| BenchError::InvalidArgs {
        what: format!("appb: BFF geometry for m = {m}, arity {arity}: {e}"),
    })?;
    let mut rows = Vec::new();
    for &seed in seeds {
        let t0 = std::time::Instant::now();
        let cells = probe_cells(&geometry, seed, m);
        let cells_s = t0.elapsed().as_secs_f64();
        for &l in lanes {
            // The wall time of a row is the probe cells of its seed plus its own tally, not the tallies of the
            // lane counts before it (F-BENA-30 (6)).
            let t_tally = std::time::Instant::now();
            let t = tally(&cells, arity as usize, l);
            let wall_s = cells_s + t_tally.elapsed().as_secs_f64();
            eprintln!(
                "appb: L={l} seed={seed}: {} of {m} keys share a lane (expected {:.1})",
                t.one_lane,
                expected_one_lane(&geometry, l) * m as f64
            );
            let at = GridPoint {
                lanes: l,
                seed,
                wall_s,
            };
            rows.push(row_of(&t, &geometry, at, meta, r, table)?);
        }
    }
    Ok(rows)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_lane_is_certain_with_one_lane_and_rare_with_many() {
        let g = BffGeometry::for_keys(3, 20_000).unwrap();
        assert!((expected_one_lane(&g, 1) - 1.0).abs() < f64::EPSILON);
        let e = expected_one_lane(&g, 7);
        // About 1/L^2 = 0.0204 (exact when L divides the segment length).
        assert!((0.015..0.03).contains(&e), "{e}");
    }

    #[test]
    fn the_tally_matches_the_expectation_within_sampling_noise() {
        let m = 20_000;
        let g = BffGeometry::for_keys(3, m).unwrap();
        let cells = probe_cells(&g, 1, m);
        let t = tally(&cells, 3, 7);
        assert_eq!(t.keys, m);
        let expected = expected_one_lane(&g, 7) * m as f64;
        let sd = expected.sqrt();
        assert!(
            (t.one_lane as f64 - expected).abs() < 6.0 * sd,
            "{} vs {expected}",
            t.one_lane
        );
        assert!(t.lane_or_row >= t.one_lane && t.lane_or_row >= t.one_row);
    }

    #[test]
    fn one_lane_layout_serves_every_key() {
        let g = BffGeometry::for_keys(3, 1_000).unwrap();
        let t = tally(&probe_cells(&g, 2, 1_000), 3, 1);
        assert_eq!(t.one_lane, 1_000);
    }
}

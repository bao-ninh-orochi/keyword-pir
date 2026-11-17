//! The memory model of the pre-flight (`docs/bench.md`): the peak live bytes of an untimed preamble, in four phases,
//! from the plan's cost columns alone (no filter is built, no database allocated).
//!
//! The model follows the one of `ibff-bench` (`analytic.rs`). With `m` keys, value length `l`, `N` cells of width
//! `w`, `S` the bytes the server holds and `K` the bytes the client holds while `A` is resident:
//!
//! 1. *Build* (store, adapter, peeling or placement scratch): `m (l + 48) + 4 N w + 4 m w + 24 N + 32 m`.
//! 2. *Cut* (the relaxed database into the PIR's matrices): `4 N w + S`.
//! 3. *PIR setup*: the records `S`, the PIR's database `S`, the client views `K` and the hints.
//! 4. *Steady*: the databases `S`, the hints and the pool of 64 queries; while the pool is built the client views `K` are
//!    still alive.
//!
//! The peak is the largest. It is an upper-bound estimate, not a measurement: `scripts/lib.sh` records the real
//! peak RSS of every step so the two can be compared and the model recalibrated.

use keyword_pir_core::CostReport;

/// The pool of the Answer bench: 64 keyword queries.
pub const POOL_QUERIES: u64 = 64;

/// The modelled peak live memory of each phase, in bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MemEstimate {
    /// Store, adapter and scratch.
    pub build_bytes: u64,
    /// Relaxed database plus the matrices cut from it.
    pub cut_bytes: u64,
    /// Records, databases, client views and hints during PIR setup.
    pub setup_bytes: u64,
    /// Databases plus the query pool (the timed region).
    pub steady_bytes: u64,
    /// Steady state plus the client views while the pool is built.
    pub pool_bytes: u64,
    /// The largest of the above.
    pub peak_bytes: u64,
}

/// Model the peak memory of a run from its planned cost report.
#[must_use]
pub fn memory_estimate(c: &CostReport) -> MemEstimate {
    let (m, l) = (c.m, u64::from(c.value_bytes));
    let (n, w) = (c.n_cells, u64::from(c.w));
    let s = c.server_storage_bytes;
    let k = c.client_key_bytes;
    let sat = |a: u64, b: u64| a.saturating_add(b);
    let mul = |a: u64, b: u64| a.saturating_mul(b);
    let build = sat(
        sat(mul(m, sat(l, 48)), mul(mul(4, n), w)),
        sat(sat(mul(mul(4, m), w), mul(24, n)), mul(32, m)),
    );
    let cut = sat(mul(mul(4, n), w), s);
    let setup = sat(sat(mul(2, s), k), c.hint_bytes);
    let pool = mul(
        POOL_QUERIES,
        mul(
            u64::from(c.queries),
            c.query_bytes / u64::from(c.queries.max(1)),
        ),
    );
    // The hint (the public parameters) is alive next to the databases while the Answer is timed.
    let steady = sat(sat(s, c.hint_bytes), pool);
    let pool_phase = sat(steady, k);
    let peak = [build, cut, setup, steady, pool_phase]
        .into_iter()
        .max()
        .unwrap_or(0);
    MemEstimate {
        build_bytes: build,
        cut_bytes: cut,
        setup_bytes: setup,
        steady_bytes: steady,
        pool_bytes: pool_phase,
        peak_bytes: peak,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use keyword_pir_core::{ConstructionKind, CostOrigin, PlanBasis};

    fn cost() -> CostReport {
        CostReport {
            schema: 1,
            construction: ConstructionKind::Generic,
            pir: "frodo".into(),
            adapter: "bff".into(),
            origin: CostOrigin::Planned {
                shape_basis: PlanBasis::Model,
            },
            m: 1_000_000,
            value_bytes: 1024,
            kappa: 9,
            w: 918,
            instances: 1,
            queries: 4,
            answers: 4,
            n_cells: 1_130_496,
            expansion: 1.13,
            rho: Some(1_130_496),
            lanes: Some(1),
            answer_cells: 4 * 1_130_496,
            work_multiple: 4.0,
            server_extra_ops: 0,
            padding_cells: 0,
            query_bytes: 4 * 4_521_984,
            answer_bytes: 4 * 3_672,
            hint_bytes: 4 * 1566 * 918,
            pir_public_bytes: 52,
            client_key_bytes: 4 * 1_130_496 * 1566,
            upload_bytes: 0,
            adapter_seed_bytes: 40,
            client_map_bytes: 0,
            server_storage_bytes: 4 * 1_130_496 * 918,
        }
    }

    #[test]
    fn the_peak_is_the_largest_phase_and_grows_with_the_client_view() {
        let e = memory_estimate(&cost());
        let all = [
            e.build_bytes,
            e.cut_bytes,
            e.setup_bytes,
            e.steady_bytes,
            e.pool_bytes,
        ];
        assert_eq!(e.peak_bytes, all.into_iter().max().unwrap());
        // The A matrix of the d = 4, 1 kB, tall case is about 7.1 GB (`REPRODUCIBILITY.md`).
        assert!(e.setup_bytes > 7_000_000_000, "{e:?}");
        assert!(e.peak_bytes < 30_000_000_000, "{e:?}");
        let mut c = cost();
        c.client_key_bytes *= 2;
        assert!(memory_estimate(&c).peak_bytes > e.peak_bytes);
    }

    /// F-BENA-30 (8): the hint is alive during the timed phase, so it is in the steady estimate.
    #[test]
    fn the_steady_phase_holds_the_hint() {
        let mut c = cost();
        let base = memory_estimate(&c).steady_bytes;
        c.hint_bytes += 1_000;
        assert_eq!(memory_estimate(&c).steady_bytes, base + 1_000);
    }

    #[test]
    fn a_tiny_run_needs_megabytes() {
        let mut c = cost();
        c.m = 2_000;
        c.n_cells = 2_260;
        c.w = 36;
        c.query_bytes = 4 * 4 * 2_260;
        c.server_storage_bytes = 4 * 2_260 * 36;
        c.client_key_bytes = 4 * 2_260 * 1566;
        c.hint_bytes = 4 * 1566 * 36;
        assert!(memory_estimate(&c).peak_bytes < 100_000_000);
    }
}

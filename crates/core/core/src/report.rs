//! Build reports (D55). Plain data, built by adapters and constructions, so exhaustive (D73).
use crate::ctx::PhaseRecord;

/// Counters an adapter's `encode` reports next to its phases (attempts of a reseeding build, lanes opened, ...).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct EncodeReport {
    /// Reseeding attempts used: 1 when the first build succeeded (the in-tree adapters' convention; 0 is also allowed).
    pub attempts: u32,
    /// Named counters.
    pub metrics: Vec<(&'static str, f64)>,
}

/// What `KeywordPir::setup` returns: all phase records (absorbed children included) plus the adapter's counters.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SetupReport {
    /// Phase log.
    pub phases: Vec<PhaseRecord>,
    /// Reseeding attempts of the adapter.
    pub attempts: u32,
    /// Named counters.
    pub metrics: Vec<(&'static str, f64)>,
}

impl SetupReport {
    /// `SetupReport::new(ctx.take_phases(), encode_report)`.
    #[must_use]
    pub fn new(phases: Vec<PhaseRecord>, enc: EncodeReport) -> Self {
        SetupReport {
            phases,
            attempts: enc.attempts,
            metrics: enc.metrics,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn merges_counters() {
        let enc = EncodeReport {
            attempts: 2,
            metrics: vec![("lanes", 33.0)],
        };
        let r = SetupReport::new(
            vec![PhaseRecord {
                name: "peel",
                index: None,
                nanos: 1,
            }],
            enc,
        );
        assert_eq!(
            (r.attempts, r.phases.len(), r.metrics[0].0),
            (2, 1, "lanes")
        );
    }
}

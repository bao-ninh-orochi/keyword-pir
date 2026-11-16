// PORTED-FROM: RisePIR crates/segmented-cuckoo/src/filter.rs @ fcfb2b540c1cfa92c2de5ec818db3aa9fc817395 (Apache-2.0)
// Note (header only): the PORTED-FROM line names `filter.rs`; `next_power_of_2` comes from `util.rs` of the same source (NOTICE.md lists both).
// Changed: only `MAX_KICKS_DEFAULT`, the `MAX_LOAD_FACTOR` table and `target_load_factor` (clamped to arity 4 for arities above 4, which the source does not tabulate) are taken; `next_power_of_2` comes from `util.rs` (returns `None` instead of panicking above 2^63). `SegmentRule::Pow2AtMostLoad` is new (D79): the source has only the `from_num_items` rule.

//! Segment sizing: how many buckets each of the `arity` segments gets (D45, D66).
use keyword_pir_core::{Error, Result};

/// Kick budget per insertion (RisePIR's `MAX_KICKS_DEFAULT`).
pub const MAX_KICKS: u32 = 500;

/// Largest segment length (buckets per segment). Keeps every segment-local index below
/// `2^30` and the total below `8 * 2^30` buckets.
pub const MAX_SEGMENT: u64 = 1 << 30;

/// Conservative target load factors of RisePIR's `from_num_items` (0.95 times the mean
/// empirical maximum load): rows are arity 2, 3, 4; columns bucket size 1 to 4.
const MAX_LOAD_FACTOR: [[f64; 4]; 3] = [
    [0.48, 0.83, 0.89, 0.91],
    [0.85, 0.93, 0.94, 0.94],
    [0.91, 0.94, 0.95, 0.95],
];

/// The `from_num_items` load target. Arities above 4 are not tabulated in the source and use
/// the arity-4 row, which is conservative (a higher arity reaches a higher load).
pub(crate) fn target_load_factor(arity: u32, bucket: u32) -> f64 {
    let row = usize::try_from(arity.clamp(2, 4) - 2).unwrap_or(0);
    let col = usize::try_from(bucket.clamp(1, 4) - 1).unwrap_or(0);
    MAX_LOAD_FACTOR
        .get(row)
        .and_then(|r| r.get(col))
        .copied()
        .unwrap_or(0.5)
}

/// Smallest power of two `>= x` (`x = 0` gives 1); `None` above `2^63`.
pub(crate) fn next_power_of_2(x: u64) -> Option<u64> {
    x.max(1).checked_next_power_of_two()
}

/// How a table picks its segment length. There is no default: the constructor of
/// [`crate::Scf`] takes the rule, so a table of twice the needed size cannot appear silently.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SegmentRule {
    /// The smallest power-of-two segment length `s` with `m / (arity * s * bucket) <= load`.
    /// At `m = 10^6`, arity 4, bucket 1 and `load = 0.96` this is `s = 2^18`, a table of
    /// `4 * 2^18` slots and expansion `1.0486` (the RisePIR paper point).
    Pow2AtMostLoad(f64),
    /// RisePIR's `from_num_items`: the smallest power of two that keeps the load at most the
    /// conservative empirical target (0.91 at arity 4, bucket 1). At the paper point this
    /// doubles the table (expansion about `2.10`).
    FromNumItems,
}

impl SegmentRule {
    /// Reject a load outside `(0, 1]`.
    pub(crate) fn validate(&self) -> Result<()> {
        match *self {
            SegmentRule::Pow2AtMostLoad(l) if !(l > 0.0 && l <= 1.0) => {
                Err(Error::invalid("pow2_load must be in (0, 1]"))
            }
            _ => Ok(()),
        }
    }

    /// The load target for an `(arity, bucket)` table.
    fn target(&self, arity: u32, bucket: u32) -> f64 {
        match *self {
            SegmentRule::Pow2AtMostLoad(l) => l,
            SegmentRule::FromNumItems => target_load_factor(arity, bucket),
        }
    }

    /// Buckets per segment for `m` items.
    pub(crate) fn segment(&self, m: u64, arity: u32, bucket: u32) -> Result<u64> {
        let slots_per_segment = u64::from(arity) * u64::from(bucket);
        let mut seg = next_power_of_2(m.div_ceil(slots_per_segment)).unwrap_or(u64::MAX);
        let target = self.target(arity, bucket);
        // `m / (arity * seg * bucket)` in f64; a ratio of two integers below 2^53 here.
        while seg <= MAX_SEGMENT && (m as f64) / ((seg * slots_per_segment) as f64) > target {
            seg *= 2;
        }
        if seg > MAX_SEGMENT {
            return Err(Error::TooLarge {
                what: "scf segment length",
                words: seg,
                max: MAX_SEGMENT,
            });
        }
        Ok(seg)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seg(rule: SegmentRule, m: u64) -> u64 {
        rule.segment(m, 4, 1).unwrap()
    }

    /// The paper point and the factor-2 steps of the expansion (port map 2.5).
    #[test]
    fn pow2_load_steps() {
        let r = SegmentRule::Pow2AtMostLoad(0.96);
        let e = |m: u64| (4 * seg(r, m)) as f64 / m as f64;
        assert_eq!(seg(r, 1_000_000), 1 << 18);
        assert!((e(1_000_000) - 1.048576).abs() < 1e-9);
        for (m, want) in [
            (65_536u64, 2.0),
            (100_000, 1.3107),
            (200_000, 1.3107),
            (500_000, 1.0486),
            (786_432, 1.3333),
            (1_048_576, 2.0),
            (10_000_000, 1.6777),
        ] {
            assert!((e(m) - want).abs() < 1e-4, "m={m}: {}", e(m));
        }
    }

    #[test]
    fn from_num_items_doubles_the_paper_point() {
        let s = seg(SegmentRule::FromNumItems, 1_000_000);
        assert_eq!(s, 1 << 19);
        assert!(((4 * s) as f64 / 1e6 - 2.0972).abs() < 1e-4);
        // bucket 2 has the same slot count under pow2_load and twice as many under from_num_items
        let p = SegmentRule::Pow2AtMostLoad(0.96)
            .segment(1_000_000, 4, 2)
            .unwrap();
        assert_eq!(4 * p * 2, 1 << 20);
        let q = SegmentRule::FromNumItems.segment(1_000_000, 4, 2).unwrap();
        assert_eq!(4 * q * 2, 1 << 21);
    }

    #[test]
    fn tiny_and_huge_stores() {
        assert_eq!(seg(SegmentRule::Pow2AtMostLoad(0.96), 0), 1);
        assert_eq!(seg(SegmentRule::Pow2AtMostLoad(0.96), 1), 1);
        assert_eq!(seg(SegmentRule::Pow2AtMostLoad(1.0), 4), 1);
        assert_eq!(seg(SegmentRule::Pow2AtMostLoad(0.96), 4), 2);
        assert!(SegmentRule::FromNumItems.segment(u64::MAX, 4, 1).is_err());
        assert!(
            SegmentRule::Pow2AtMostLoad(0.5)
                .segment(1 << 40, 8, 4)
                .is_err()
        );
    }

    #[test]
    fn validation_and_power_of_two() {
        assert!(SegmentRule::Pow2AtMostLoad(0.0).validate().is_err());
        assert!(SegmentRule::Pow2AtMostLoad(1.1).validate().is_err());
        assert!(SegmentRule::Pow2AtMostLoad(f64::NAN).validate().is_err());
        assert!(SegmentRule::Pow2AtMostLoad(1.0).validate().is_ok());
        assert_eq!(next_power_of_2(0), Some(1));
        assert_eq!(next_power_of_2(3), Some(4));
        assert_eq!(next_power_of_2(1 << 63), Some(1 << 63));
        assert_eq!(next_power_of_2((1 << 63) + 1), None);
        assert_eq!(target_load_factor(4, 1), 0.91);
        assert_eq!(target_load_factor(8, 4), 0.95);
        assert_eq!(target_load_factor(2, 1), 0.48);
    }
}

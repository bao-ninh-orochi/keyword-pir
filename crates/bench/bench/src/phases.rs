//! Setup phases (`docs/bench.md`, D13, D55): the records adapters and PIRs log through `BuildCtx::phase` mapped to the
//! columns of `setup.csv`.
//!
//! `fit` is every rho candidate of the fit, `place` the placement at the chosen rho, `solve` what an adapter logs
//! under that name (the Ribbon solve; for `LanePlacement` the kappa-pass solve of the lanes only, because its
//! fingerprints and record encoding run before it, outside every phase; the cell fill of `HashBins` and `Mphf`),
//! `peel` the BFF peeling, and `hint` the PIR's database lift, its public-matrix expansion and the product
//! `A . D` (the three records `lift`, `expand`, `hint`). `encode_s` is `fit + place + solve + peel`; `total_s` is
//! one `Instant` around the whole call and is measured by the caller (D121: the phase names and what they cover
//! are the published ones).
//!
//! Time that no phase covers is not in a column: it is `total_s` minus the named phases (the paper's "other"
//! column). A phase an adapter logs under another name (`interleave`, `assemble`, `digest`, ...) is summed into
//! [`PhaseSeconds::other`], which `setup.csv` has no column for (schema v1 is frozen); the setup bench writes it,
//! per trial, as `other_s` of the run's record in `run.json`, so for an `ibff-*` row the named phases plus
//! `other_s` account for `total_s` up to the work outside every phase (the fingerprints and record encoding, the
//! duplicate-key pass).

use keyword_pir_core::SetupReport;

/// Seconds per setup phase, summed over instances (`part` j, `lane` mu).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PhaseSeconds {
    /// Every rho candidate of the fit.
    pub fit: f64,
    /// Placement at the chosen rho.
    pub place: f64,
    /// What the adapter logs as `solve` (see the module docs).
    pub solve: f64,
    /// BFF peeling.
    pub peel: f64,
    /// PIR: lift, matrix expansion and hint.
    pub hint: f64,
    /// Any phase under another name; written to `run.json` as `other_s`, not to `setup.csv`.
    pub other: f64,
}

impl PhaseSeconds {
    /// `fit + place + solve + peel`.
    #[must_use]
    pub fn encode(&self) -> f64 {
        self.fit + self.place + self.solve + self.peel
    }
}

#[allow(clippy::cast_precision_loss)] // nanoseconds of a phase are far below 2^53
fn secs(nanos: u64) -> f64 {
    nanos as f64 * 1e-9
}

/// Sum the phase log of a setup report by phase name.
#[must_use]
pub fn summarize(report: &SetupReport) -> PhaseSeconds {
    let mut p = PhaseSeconds::default();
    for r in &report.phases {
        let s = secs(r.nanos);
        match r.name {
            "fit" => p.fit += s,
            "place" => p.place += s,
            "solve" => p.solve += s,
            "peel" => p.peel += s,
            "lift" | "expand" | "hint" => p.hint += s,
            _ => p.other += s,
        }
    }
    p
}

#[cfg(test)]
mod tests {
    use super::*;
    use keyword_pir_core::PhaseRecord;

    fn rec(name: &'static str, index: Option<u32>, nanos: u64) -> PhaseRecord {
        PhaseRecord { name, index, nanos }
    }

    #[test]
    fn phases_are_summed_by_name_across_instances() {
        let report = SetupReport {
            phases: vec![
                rec("fit", None, 2_000_000_000),
                rec("place", None, 1_000_000_000),
                rec("solve", None, 500_000_000),
                rec("lift", Some(0), 100_000_000),
                rec("expand", Some(0), 200_000_000),
                rec("hint", Some(0), 300_000_000),
                rec("hint", Some(1), 400_000_000),
                rec("peel", None, 250_000_000),
                rec("interleave", None, 50_000_000),
            ],
            attempts: 1,
            metrics: Vec::new(),
        };
        let p = summarize(&report);
        assert!((p.fit - 2.0).abs() < 1e-9);
        assert!((p.hint - 1.0).abs() < 1e-9);
        assert!((p.other - 0.05).abs() < 1e-9);
        assert!((p.encode() - 3.75).abs() < 1e-9);
    }
}

//! `CostReport`: the paper's cost columns as a value. `compose_costs` lives in
//! `keyword-pir-compose`; the plain data and its views live here.
use crate::plan::{ConstructionKind, PlanBasis};

/// Where a cost report's numbers come from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum CostOrigin {
    /// From plans, before setup.
    Planned {
        /// Whether the adapter shape was modelled or fitted.
        shape_basis: PlanBasis,
    },
    /// From a built `pp`.
    Built,
}

/// The Table I/II/III columns of one construction instance. Byte columns are **payload** bytes (D51).
#[derive(Clone, Debug, PartialEq)]
pub struct CostReport {
    /// Schema version of the CSV columns.
    pub schema: u32,
    /// Which reduction.
    pub construction: ConstructionKind,
    /// PIR id.
    pub pir: String,
    /// Adapter name.
    pub adapter: String,
    /// Planned or built.
    pub origin: CostOrigin,
    /// Pairs `m`.
    pub m: u64,
    /// Bytes per value.
    pub value_bytes: u32,
    /// Bits per element.
    pub kappa: u32,
    /// Elements per record.
    pub w: u32,
    /// PIR instances.
    pub instances: u32,
    /// Queries per lookup.
    pub queries: u32,
    /// Answers per lookup.
    pub answers: u32,
    /// Cells `N` of the relaxed database.
    pub n_cells: u64,
    /// `N / m`.
    pub expansion: f64,
    /// Rows `rho`, for matrix-shaped PIRs.
    pub rho: Option<u32>,
    /// Lanes `L`, for matrix-shaped PIRs.
    pub lanes: Option<u32>,
    /// Cells processed by Answer over all runs.
    pub answer_cells: u64,
    /// `answer_cells / N`.
    pub work_multiple: f64,
    /// Extra server operations outside Answer (Agg).
    pub server_extra_ops: u64,
    /// Zero cells added as padding.
    pub padding_cells: u64,
    /// Query bytes.
    pub query_bytes: u64,
    /// Answer bytes.
    pub answer_bytes: u64,
    /// Hint bytes.
    pub hint_bytes: u64,
    /// PIR public bytes other than the hint.
    pub pir_public_bytes: u64,
    /// Client key bytes.
    pub client_key_bytes: u64,
    /// Adapter seed bytes in `pp_R`.
    pub adapter_seed_bytes: u64,
    /// Adapter map bytes in `pp_R`.
    pub client_map_bytes: u64,
    /// Server storage bytes.
    pub server_storage_bytes: u64,
}

/// The communication and cell columns of paper Table II (the final paper's `tab:steps`) and the cells' work multiple.
///
/// `work` is [`CostReport::work_multiple`], cells processed over `N`, not the paper's "work (M)" column (the elements
/// of `Z_p` that Answer multiplies, in millions): that one is [`CostReport::work_elements`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Table2Row {
    /// Cells processed over `N` (`work_multiple`).
    pub work: f64,
    /// Queries.
    pub queries: u32,
    /// Answers.
    pub answers: u32,
    /// `N` in millions.
    pub cells_m: f64,
    /// Query kB (1000 bytes).
    pub query_kb: f64,
    /// Answer kB.
    pub answer_kb: f64,
    /// Hint MB (10^6 bytes).
    pub hint_mb: f64,
}

/// The communication columns of paper Table III (`tab:eval-full`) and the client map the table caption quotes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Table3Row {
    /// Query kB.
    pub query_kb: f64,
    /// Answer kB.
    pub answer_kb: f64,
    /// Hint MB.
    pub hint_mb: f64,
    /// Client map in kB, printed as an integer (D40).
    pub map_kb: u64,
    /// Expansion `e`.
    pub e: f64,
}

/// `sim/cost.py`'s relative columns against an ideal.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RelativeCost {
    /// Cells processed relative to the ideal.
    pub compute: f64,
    /// Query plus answer bytes relative to the ideal.
    pub comm: f64,
    /// Hint bytes relative to the ideal.
    pub hint: f64,
}

/// How exactly a planned column is expected to match the built one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum DriftClass {
    /// Must be equal.
    Exact,
    /// Reported next to the plan, no gate.
    Reported,
    /// Depends on a model or fit; a tolerance applies.
    Model,
}

/// One planned-versus-built column.
#[derive(Clone, Debug, PartialEq)]
pub struct Drift {
    /// Column name.
    pub column: &'static str,
    /// Planned value.
    pub planned: f64,
    /// Built value.
    pub built: f64,
    /// `|built - planned| / max(planned, 1)`.
    pub rel: f64,
    /// Expected exactness.
    pub class: DriftClass,
}

fn ratio(a: f64, b: f64) -> f64 {
    if b == 0.0 {
        if a == 0.0 { 1.0 } else { f64::INFINITY }
    } else {
        a / b
    }
}

// u64 -> f64 rounds above 2^53 bytes (9 PB); irrelevant for reporting columns.
#[allow(clippy::cast_precision_loss)]
fn f(x: u64) -> f64 {
    x as f64
}

/// Bytes to whole kB (1 kB = 1000 B), ties to even: the same integer the report printer shows for the map
/// (`{:.0}` of the kB value, D40).
fn round_kb(bytes: u64) -> u64 {
    let (q, r) = (bytes / 1000, bytes % 1000);
    q + u64::from(r > 500 || (r == 500 && q % 2 == 1))
}

impl CostReport {
    /// The Table II view (communication and cells; the paper's "work (M)" column is [`CostReport::work_elements`]).
    #[must_use]
    pub fn table2_row(&self) -> Table2Row {
        Table2Row {
            work: self.work_multiple,
            queries: self.queries,
            answers: self.answers,
            cells_m: f(self.n_cells) / 1e6,
            query_kb: f(self.query_bytes) / 1e3,
            answer_kb: f(self.answer_bytes) / 1e3,
            hint_mb: f(self.hint_bytes) / 1e6,
        }
    }

    /// The Table III view.
    #[must_use]
    pub fn table3_row(&self) -> Table3Row {
        Table3Row {
            query_kb: f(self.query_bytes) / 1e3,
            answer_kb: f(self.answer_bytes) / 1e3,
            hint_mb: f(self.hint_bytes) / 1e6,
            map_kb: round_kb(self.client_map_bytes),
            e: self.expansion,
        }
    }

    /// The server work of the paper's tables: the elements of `Z_p` that the runs of Answer multiply for one keyword
    /// query, `answer_runs * rho * omega` (divide by `1e6` for the "work (M)" columns of Tables II and III).
    ///
    /// This is the definition of the bench report (`docs/paper-numbers.md`, `report::model`), so the CLI `estimate`
    /// and the report agree: `answer_runs = max(queries, 1)`, `rho = query_bytes / (4 * queries)` and
    /// `omega = answer_bytes / (4 * answers)`, each rounded, where 4 is the width in bytes of one element of `Z_q`
    /// (both LWE flavours; a PIR with another element width has no such reading). `None` when the report has no
    /// query or no answer. The CSV schema stays as it is (D120): there is no column for it, the report derives it
    /// from the same columns.
    #[must_use]
    pub fn work_elements(&self) -> Option<f64> {
        if self.queries == 0 || self.answers == 0 {
            return None;
        }
        let rho = (f(self.query_bytes) / 4.0 / f(u64::from(self.queries))).round();
        let omega = (f(self.answer_bytes) / 4.0 / f(u64::from(self.answers))).round();
        Some(f(u64::from(self.queries)) * rho * omega)
    }

    /// Ratios against an ideal report (`sim/cost.py`): compute is cells processed, comm is query plus answer.
    #[must_use]
    pub fn relative(&self, ideal: &CostReport) -> RelativeCost {
        RelativeCost {
            compute: ratio(f(self.answer_cells), f(ideal.answer_cells)),
            comm: ratio(
                f(self.query_bytes.saturating_add(self.answer_bytes)),
                f(ideal.query_bytes.saturating_add(ideal.answer_bytes)),
            ),
            hint: ratio(f(self.hint_bytes), f(ideal.hint_bytes)),
        }
    }

    /// Compare this (planned) report with the built one, column by column. Byte columns are `Exact` (payload bytes
    /// are asserted equal by the testkit); counts that depend on the adapter's shape estimate are `Model`; the
    /// expansion is `Reported`.
    #[must_use]
    pub fn drift(&self, built: &CostReport) -> Vec<Drift> {
        let col = |column: &'static str, planned: f64, b: f64, class: DriftClass| Drift {
            column,
            planned,
            built: b,
            rel: (b - planned).abs() / planned.abs().max(1.0),
            class,
        };
        let exact = |c: &'static str, p: u64, b: u64| col(c, f(p), f(b), DriftClass::Exact);
        vec![
            exact("query_bytes", self.query_bytes, built.query_bytes),
            exact("answer_bytes", self.answer_bytes, built.answer_bytes),
            exact("hint_bytes", self.hint_bytes, built.hint_bytes),
            col(
                "n_cells",
                f(self.n_cells),
                f(built.n_cells),
                DriftClass::Model,
            ),
            col(
                "answer_cells",
                f(self.answer_cells),
                f(built.answer_cells),
                DriftClass::Model,
            ),
            col(
                "client_map_bytes",
                f(self.client_map_bytes),
                f(built.client_map_bytes),
                DriftClass::Model,
            ),
            col(
                "expansion",
                self.expansion,
                built.expansion,
                DriftClass::Reported,
            ),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{PayloadCodec, PlainSpace};

    pub(crate) fn lanepir_s() -> CostReport {
        CostReport {
            schema: 1,
            construction: ConstructionKind::Linear,
            pir: "simple".into(),
            adapter: "onelane".into(),
            origin: CostOrigin::Built,
            m: 1_000_000,
            value_bytes: 256,
            kappa: 9,
            w: 235,
            instances: 1,
            queries: 1,
            answers: 1,
            n_cells: 1_008_612,
            expansion: 1.0086,
            rho: Some(15_282),
            lanes: Some(66),
            answer_cells: 1_008_612,
            work_multiple: 1.0,
            server_extra_ops: 0,
            padding_cells: 0,
            query_bytes: 4 * 15_282,
            answer_bytes: 4 * 15_510,
            hint_bytes: 1275 * 15_510 * 4,
            pir_public_bytes: 52,
            client_key_bytes: 0,
            adapter_seed_bytes: 64,
            client_map_bytes: 0,
            server_storage_bytes: 0,
        }
    }

    #[test]
    fn work_elements_is_runs_times_rho_times_omega() {
        // One run on a 15 282 x 15 510 matrix: the elements Answer multiplies, as the bench report derives them.
        let mut r = lanepir_s();
        assert_eq!(r.work_elements(), Some(15_282.0 * 15_510.0));
        // d runs on d matrices of the same shape: d times as many.
        r.queries = 3;
        r.answers = 3;
        r.query_bytes *= 3;
        r.answer_bytes *= 3;
        assert_eq!(r.work_elements(), Some(3.0 * 15_282.0 * 15_510.0));
        // no query or no answer: no reading
        r.answers = 0;
        assert_eq!(r.work_elements(), None);
    }

    #[test]
    fn table_views_match_the_paper_row() {
        let r = lanepir_s();
        let t2 = r.table2_row();
        assert_eq!((t2.query_kb * 10.0).round() / 10.0, 61.1);
        assert_eq!((t2.answer_kb * 10.0).round() / 10.0, 62.0);
        assert_eq!((t2.hint_mb * 10.0).round() / 10.0, 79.1);
        assert_eq!(r.table3_row().map_kb, 0);
        // the map rounds like the report printer: 310.6 kB prints "311", and ties go to even
        for (bytes, kb) in [
            (310_600, 311),
            (310_499, 310),
            (310_500, 310),
            (311_500, 312),
            (u64::MAX, 18_446_744_073_709_552),
        ] {
            let m = CostReport {
                client_map_bytes: bytes,
                ..lanepir_s()
            };
            assert_eq!(m.table3_row().map_kb, kb, "{bytes}");
        }
        // 256 B values at kappa = 9 need w = 235 elements (1024 B would need 918)
        assert_eq!(
            PayloadCodec::new(64, 256, PlainSpace::pow2(9).unwrap())
                .unwrap()
                .width(),
            r.w
        );
        // absurd byte counts saturate instead of overflowing
        let huge = CostReport {
            query_bytes: u64::MAX,
            answer_bytes: u64::MAX,
            ..lanepir_s()
        };
        assert!(huge.relative(&r).comm.is_finite());
        let rel = r.relative(&r);
        assert_eq!((rel.compute, rel.comm, rel.hint), (1.0, 1.0, 1.0));
        assert!(r.drift(&r).iter().all(|d| d.rel == 0.0));
    }
}

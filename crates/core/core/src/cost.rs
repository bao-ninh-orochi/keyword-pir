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
    /// One-time client upload at setup (evaluation keys), bytes; 0 for PIRs without `Caps::CLIENT_KEYS` (D144). Not a
    /// CSV column (schema v1 is frozen): `run.json` and the CLI report it when it is not 0.
    pub upload_bytes: u64,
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

// u64 -> f64 rounds above 2^53 bytes (9 PB); irrelevant for reporting columns.
fn f(x: u64) -> f64 {
    x as f64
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

    /// Compare this (planned) report with the built one, column by column. Byte columns are `Exact` (payload bytes
    /// are asserted equal by the testkit, and so is `upload_bytes`, listed only for a client-keyed PIR); counts that
    /// depend on the adapter's shape estimate are `Model`; the expansion is `Reported`.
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
        let mut out = vec![
            exact("query_bytes", self.query_bytes, built.query_bytes),
            exact("answer_bytes", self.answer_bytes, built.answer_bytes),
            exact("hint_bytes", self.hint_bytes, built.hint_bytes),
        ];
        // D144: the upload is an `Exact` size like the others, but the column exists only for a client-keyed PIR
        // (either side non-zero), so the drift of every other PIR, and the `run.json` that lists it, is unchanged.
        if self.upload_bytes != 0 || built.upload_bytes != 0 {
            out.push(exact("upload_bytes", self.upload_bytes, built.upload_bytes));
        }
        out.extend([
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
        ]);
        out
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
            upload_bytes: 0,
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
        // 256 B values at kappa = 9 need w = 235 elements (1024 B would need 918)
        assert_eq!(
            PayloadCodec::new(64, 256, PlainSpace::pow2(9).unwrap())
                .unwrap()
                .width(),
            r.w
        );
        assert!(r.drift(&r).iter().all(|d| d.rel == 0.0));
    }

    #[test]
    fn upload_bytes_is_an_exact_drift_column_only_for_a_keyed_pir() {
        let col = |d: Vec<Drift>| d.into_iter().find(|d| d.column == "upload_bytes");
        // No upload on either side: the drift columns of every other PIR are unchanged.
        let r = lanepir_s();
        assert!(col(r.drift(&r)).is_none());
        // A keyed PIR: the column is there, Exact, and a wrong upload size drifts.
        let mut planned = lanepir_s();
        planned.upload_bytes = 5_046_304;
        let d = col(planned.drift(&planned)).expect("column for a keyed PIR");
        assert_eq!((d.class, d.rel), (DriftClass::Exact, 0.0));
        let mut built = planned.clone();
        built.upload_bytes += 8;
        let d = col(planned.drift(&built)).expect("column");
        assert_eq!(d.class, DriftClass::Exact);
        assert!(d.rel > 0.0);
        // A plan with no upload against a build with one still drifts (it is not hidden).
        assert!(col(lanepir_s().drift(&built)).expect("column").rel > 1.0e-3);
    }
}

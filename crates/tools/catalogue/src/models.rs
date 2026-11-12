//! Plan-only models (`06` section 6.7, D64): the two PIR families of `sim/cost.py` as catalogue entries with
//! `build = None`, and the plan-only adapter `index`. They have no `Setup`; `show` and the estimator read their
//! `plan`. Their unit is one 4-byte element, with the LWE dimension taken as 1, so the columns are comparable
//! relative costs and not byte counts of a real scheme.
//!
//! - `model-sqrt` (the `SimplePIR` family): a near-square matrix; query, answer and hint grow with `sqrt(N)`.
//! - `model-linear` (the `FrodoPIR` family): one record per row; the query grows with the rows, the answer with one
//!   record, and the hint is one record per database.
//! - `index`: keys are indices, `d = 1`, `e = 1`; the ideal baseline of `estimate --relative`.
use keyword_pir_core::Caps;
use keyword_pir_core::{
    BoundForm, DbShape, Error, Log2Prob, MatrixShape, PirBounds, Plan, Result, Sizes, Work,
};
use keyword_pir_erased::AdapterCaps;
use keyword_pir_registry::{
    AdapterEntry, AdapterShape, DecodeKind, EntryKind, EntryMeta, ExpansionInfo, Maturity,
    ParamMap, ParamSpec, PirEntry, PpRClass, ProbeRule, Registry, ShapeSupport, TauRule,
};

const ELEMENT_BYTES: u64 = 4;
const NOPARAMS: &[ParamSpec] = &[];

fn bounds() -> PirBounds {
    // A model has no failure probability: delta = 0, i.e. log2 = -infinity.
    PirBounds {
        paper: BoundForm {
            label: "model",
            delta: Log2Prob::ZERO,
            delta_lin: Log2Prob::ZERO,
        },
        alt: None,
    }
}

fn to_u32(x: u64, what: &'static str) -> Result<u32> {
    u32::try_from(x).map_err(|_| Error::TooLarge {
        what,
        words: x,
        max: u64::from(u32::MAX),
    })
}

/// Product of `factors`, or [`Error::TooLarge`] on `u64` overflow (release builds have overflow checks off).
fn product(factors: &[u64], what: &'static str) -> Result<u64> {
    factors
        .iter()
        .try_fold(1u64, |acc, &f| acc.checked_mul(f))
        .ok_or(Error::TooLarge {
            what,
            words: u64::MAX,
            max: u64::MAX,
        })
}

fn ceil_sqrt(n: u64) -> u64 {
    // n is a cell count far below 2^53 in every use; the float root is corrected below.
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        clippy::cast_precision_loss
    )]
    let mut r = (n as f64).sqrt() as u64;
    while r.saturating_mul(r) < n {
        r += 1;
    }
    while r > 0 && (r - 1).saturating_mul(r - 1) >= n {
        r -= 1;
    }
    r
}

fn plan_sqrt(_: &ParamMap, s: &DbShape) -> Result<Plan> {
    if s.cells == 0 || s.width == 0 {
        return Err(Error::invalid("a database needs cells and a width"));
    }
    let rows = ceil_sqrt(s.cells);
    let lanes = s.cells.div_ceil(rows);
    let w = u64::from(s.width);
    let query = product(&[rows, ELEMENT_BYTES], "model-sqrt query bytes")?;
    let answer = product(&[lanes, w, ELEMENT_BYTES], "model-sqrt answer bytes")?;
    let hint = answer;
    let server_resident = product(&[rows, lanes, w, ELEMENT_BYTES], "model-sqrt server bytes")?;
    let macs = product(&[rows, lanes, w], "model-sqrt macs")?;
    Ok(Plan {
        sizes: Sizes {
            query,
            answer,
            partial: answer,
            hint,
            public: hint,
            client_resident: hint,
            server_resident,
        },
        work: Work {
            macs,
            cells_processed: product(&[rows, lanes], "model-sqrt cells")?,
        },
        bounds: bounds(),
        arrangement: MatrixShape {
            rows: to_u32(rows, "model-sqrt rows")?,
            lanes: to_u32(lanes, "model-sqrt lanes")?,
            width: s.width,
            space: s.space,
        },
    })
}

fn plan_linear(_: &ParamMap, s: &DbShape) -> Result<Plan> {
    if s.cells == 0 || s.width == 0 {
        return Err(Error::invalid("a database needs cells and a width"));
    }
    let w = u64::from(s.width);
    let query = product(&[s.cells, ELEMENT_BYTES], "model-linear query bytes")?;
    let answer = product(&[w, ELEMENT_BYTES], "model-linear answer bytes")?;
    let hint = answer;
    let server_resident = product(&[s.cells, w, ELEMENT_BYTES], "model-linear server bytes")?;
    let macs = product(&[s.cells, w], "model-linear macs")?;
    Ok(Plan {
        sizes: Sizes {
            query,
            answer,
            partial: answer,
            hint,
            public: hint,
            client_resident: hint,
            server_resident,
        },
        work: Work {
            macs,
            cells_processed: s.cells,
        },
        bounds: bounds(),
        arrangement: MatrixShape {
            rows: to_u32(s.cells, "model-linear rows")?,
            lanes: 1,
            width: s.width,
            space: s.space,
        },
    })
}

fn meta(id: &'static str, name: &'static str, kind: EntryKind, summary: &'static str) -> EntryMeta {
    EntryMeta {
        id,
        name,
        kind,
        maturity: Maturity::Experimental,
        cites: &[],
        summary,
        notes: "Plan-only: no Setup. Unit: one 4-byte element, LWE dimension 1 (relative costs of sim/cost.py).",
        crate_name: "keyword-pir-catalogue",
    }
}

fn index_build(_: &ParamMap) -> Result<keyword_pir_erased::DynAdapterAny> {
    Err(Error::unsupported("plan-only adapter `index`"))
}

/// Add the models.
///
/// # Errors
/// [`Error::InvalidParams`] on a duplicate id.
pub fn register(r: &mut Registry) -> Result<()> {
    r.register_pir(PirEntry {
        meta: meta(
            "model-sqrt",
            "SimplePIR family (plan only)",
            EntryKind::Pir,
            "unit-cost model: query, answer and hint grow with sqrt(N)",
        ),
        caps: Caps::NONE,
        serves: ShapeSupport::ALL,
        params: NOPARAMS,
        plan: plan_sqrt,
        build: None,
    })?;
    r.register_pir(PirEntry {
        meta: meta(
            "model-linear",
            "FrodoPIR family (plan only)",
            EntryKind::Pir,
            "unit-cost model: one record per row; the query grows with the rows",
        ),
        caps: Caps::NONE,
        serves: ShapeSupport::ALL,
        params: NOPARAMS,
        plan: plan_linear,
        build: None,
    })?;
    r.register_adapter(AdapterEntry {
        meta: meta(
            "index",
            "Index baseline (plan only)",
            EntryKind::Adapter,
            "keys are indices: one probe, expansion 1; the ideal baseline of the relative columns",
        ),
        shape: AdapterShape::Probe,
        caps: AdapterCaps::NONE,
        decode: DecodeKind::Pick,
        typical_e: ExpansionInfo {
            lo: 1.0,
            hi: 1.0,
            basis: "exact: m cells",
        },
        pp_r: PpRClass::Seeds,
        probes: ProbeRule::Fixed(1),
        tau: TauRule::NotWindowed,
        lane_twin: None,
        params: NOPARAMS,
        build: index_build,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use keyword_pir_core::{Error, ErrorKind};

    fn shape(cells: u64, width: u32) -> DbShape {
        DbShape {
            cells,
            width,
            space: keyword_pir_core::PlainSpace::pow2(8).unwrap(),
        }
    }

    #[test]
    fn sqrt_model_matches_the_unit_cost_formulas() {
        // N = 1_000_000 cells of 2 elements: rows = 1000, lanes = 1000.
        let p = plan_sqrt(&ParamMap::default(), &shape(1_000_000, 2)).unwrap();
        assert_eq!((p.arrangement.rows, p.arrangement.lanes), (1000, 1000));
        assert_eq!(p.sizes.query, 1000 * 4);
        assert_eq!(p.sizes.answer, 1000 * 2 * 4);
        assert_eq!(p.sizes.hint, p.sizes.answer);
        assert_eq!(p.sizes.server_resident, 1000 * 1000 * 2 * 4);
        assert_eq!(p.work.macs, 1000 * 1000 * 2);
        // A non-square count rounds the root up: 10 cells -> 4 rows, 3 lanes.
        let p = plan_sqrt(&ParamMap::default(), &shape(10, 1)).unwrap();
        assert_eq!((p.arrangement.rows, p.arrangement.lanes), (4, 3));
        assert_eq!(p.sizes.query, 16);
        assert_eq!(p.sizes.answer, 12);
        assert_eq!(p.work.cells_processed, 12);
    }

    #[test]
    fn linear_model_matches_the_unit_cost_formulas() {
        let p = plan_linear(&ParamMap::default(), &shape(1 << 20, 8)).unwrap();
        assert_eq!((p.arrangement.rows, p.arrangement.lanes), (1 << 20, 1));
        assert_eq!(p.sizes.query, (1 << 20) * 4);
        assert_eq!(p.sizes.answer, 8 * 4);
        assert_eq!(p.sizes.hint, 8 * 4);
        assert_eq!(p.sizes.server_resident, (1 << 20) * 8 * 4);
        assert_eq!(p.work.macs, (1 << 20) * 8);
        assert_eq!(p.work.cells_processed, 1 << 20);
    }

    #[test]
    fn empty_databases_are_refused() {
        for f in [plan_sqrt, plan_linear] {
            assert!(f(&ParamMap::default(), &shape(0, 1)).is_err());
            assert!(f(&ParamMap::default(), &shape(5, 0)).is_err());
        }
    }

    #[test]
    fn huge_shapes_are_errors_not_wraps() {
        let big = shape(u64::MAX / 2, 8);
        let e = plan_linear(&ParamMap::default(), &big).unwrap_err();
        assert_eq!(e.kind(), ErrorKind::TooLarge, "{e}");
        let e = plan_sqrt(&ParamMap::default(), &big).unwrap_err();
        assert!(matches!(e, Error::TooLarge { .. }), "{e}");
        // Just inside u64 for the byte counts but past u32 rows.
        let e = plan_linear(&ParamMap::default(), &shape(1 << 40, 1)).unwrap_err();
        assert_eq!(e.kind(), ErrorKind::TooLarge, "{e}");
    }
}

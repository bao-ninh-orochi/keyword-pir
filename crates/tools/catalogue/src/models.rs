//! Plan-only models (`06` section 6.7, D64): the two PIR families of `sim/cost.py` as catalogue entries with
//! `build = None`, and the plan-only adapter `index`. They have no `Setup`; `show` and the estimator read their
//! `plan`. Their unit is one 4-byte element, with the LWE dimension taken as 1, so the columns are comparable
//! relative costs and not byte counts of a real scheme.
//!
//! - `model-sqrt` (the SimplePIR family): a near-square matrix; query, answer and hint grow with `sqrt(N)`.
//! - `model-linear` (the FrodoPIR family): one record per row; the query grows with the rows, the answer with one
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
    while r > 0 && (r - 1) * (r - 1) >= n {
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
    let (query, answer, hint) = (
        rows * ELEMENT_BYTES,
        lanes * w * ELEMENT_BYTES,
        lanes * w * ELEMENT_BYTES,
    );
    Ok(Plan {
        sizes: Sizes {
            query,
            answer,
            partial: answer,
            hint,
            public: hint,
            client_resident: hint,
            server_resident: rows * lanes * w * ELEMENT_BYTES,
        },
        work: Work {
            macs: rows * lanes * w,
            cells_processed: rows * lanes,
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
    let (query, answer, hint) = (
        s.cells * ELEMENT_BYTES,
        w * ELEMENT_BYTES,
        w * ELEMENT_BYTES,
    );
    Ok(Plan {
        sizes: Sizes {
            query,
            answer,
            partial: answer,
            hint,
            public: hint,
            client_resident: hint,
            server_resident: s.cells * w * ELEMENT_BYTES,
        },
        work: Work {
            macs: s.cells * w,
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

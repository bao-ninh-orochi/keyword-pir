//! `ComponentInputs`: what [`compose_bounds`](crate::compose_bounds) and [`compose_costs`](crate::compose_costs)
//! read, built either from plans (before setup) or from a built `pp` (design `06` section 6.1). One function per
//! composition, two sources, so planned and built values differ only through the adapter's shape estimates.
use keyword_pir_core::*;

/// The adapter side: a probe adapter's plan or a linear adapter's plan.
#[derive(Clone, Debug, PartialEq)]
pub enum AdapterInputs {
    /// From `Adapter::plan`, or rebuilt from `pp_R` (parts from the built geometry).
    Probe(AdapterPlan),
    /// From `LinearAdapter::plan`, or rebuilt from `pp_R`.
    Linear(LinearPlan),
}

/// `delta_hom` of Sigma_hom: `plan_sum` before setup, `log2_correctness_sum` after.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SumInputs {
    /// The summed failure bound in the paper form.
    pub delta_hom: Log2Prob,
    /// The labelled second form, if the PIR has one.
    pub alt: Option<(&'static str, Log2Prob)>,
}

/// Everything the two composition functions need.
#[derive(Clone, Debug, PartialEq)]
pub struct ComponentInputs {
    /// Which theorem.
    pub kind: ConstructionKind,
    /// Planned or built.
    pub origin: CostOrigin,
    /// `m` and the value size.
    pub store: StoreShape,
    /// Bits per element.
    pub kappa: u32,
    /// Elements per record.
    pub w: u32,
    /// PIR id for the report.
    pub pir: String,
    /// Adapter expression for the report.
    pub adapter_name: String,
    /// The adapter's plan.
    pub adapter: AdapterInputs,
    /// One plan per PIR instance (Sigma_gen and Sigma_lane: one).
    pub instances: Vec<Plan>,
    /// Sigma_hom only.
    pub sum: Option<SumInputs>,
    /// Zero cells added for `requires_equal_parts`.
    pub padding_cells: u64,
}

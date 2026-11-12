//! The compatibility matrix of the catalogue (`07` section 1.4): the adapter expressions that name its rows, and
//! the evaluation of one cell. Evaluation never builds a scheme.
//!
//! A row is written as source text with defaults and `auto` left open. `auto` means something else for each PIR
//! flavor (D24), so a cell resolves the row for the flavor of its PIR column; that is how the cell of `frodo`
//! finds the zoo recipe `lanepir-f` and the cell of `simple` finds `lanepir-s` for one row.
use crate::convert::parse_resolved;
use keyword_pir_core::{ConstructionKind, Result};
use keyword_pir_recipe::Flavor;
use keyword_pir_registry::{AdapterExpr, Registry, Verdict};

/// The rows of the matrix: every adapter expression of the zoo, the excerpt of `07` section 1.4, and the
/// expressions that show a refusal (`E-TAU`, `E-UNSERVABLE`).
pub const ROWS: &[&str] = &[
    "bff{arity=3}",
    "bff{arity=4}",
    "scf{arity=2,bucket=4,sizing=pow2_load(0.96)}",
    "pla{eps=4}",
    "hashbins{mean_load=65}",
    "hashbins{mean_load=33}",
    "mphf{algo=phast}",
    "interleave(bff{arity=3})",
    "interleave(bff{arity=4})",
    "interleave(ribbon{beta=64})",
    "interleave(pla{eps=4})",
    "stack(bff{arity=3})",
    "onelane(bff{arity=3})",
    "onelane(bff{arity=3,f=32})",
    "onelane(ribbon{beta=128})",
    "wholerows{shape=kpir}(pla{eps=4})",
    "wholerows{shape=tight}(pla{eps=4})",
    "wholerows{shape=kpir}(bff{arity=3})",
    "anylane(ribbon{beta=128})",
    "hashlane{lanes=4}(ribbon{beta=128})",
    "hashlane{lanes=66}(ribbon{beta=128})",
    "anylane(bff{arity=3})",
];

/// The constructions of the columns, in the order of `07`.
pub const CONSTRUCTIONS: [ConstructionKind; 4] = [
    ConstructionKind::Generic,
    ConstructionKind::Partite,
    ConstructionKind::Homomorphic,
    ConstructionKind::Linear,
];

/// The PIR columns of the matrix, in the order of `07`.
pub const PIRS: [&str; 2] = ["frodo", "simple"];

/// The id of a construction as recipes and the CLI spell it.
#[must_use]
pub fn construction_id(k: ConstructionKind) -> &'static str {
    match k {
        ConstructionKind::Generic => "generic",
        ConstructionKind::Partite => "partite",
        ConstructionKind::Homomorphic => "homomorphic",
        ConstructionKind::Linear => "linear",
        _ => "construction",
    }
}

/// The construction with this id.
#[must_use]
pub fn construction_of(id: &str) -> Option<ConstructionKind> {
    CONSTRUCTIONS
        .into_iter()
        .find(|k| construction_id(*k) == id)
}

/// What `auto` means for the PIR with this catalogue id.
#[must_use]
pub fn flavor_of(pir: &str) -> Option<Flavor> {
    Flavor::from_pir_id(pir)
}

/// The expression of `row` as the PIR `pir` resolves it: canonical text and the registry form.
///
/// # Errors
/// [`keyword_pir_core::Error::InvalidParams`] for an unknown PIR or a row that does not parse.
pub fn resolve_row(row: &str, pir: &str) -> Result<(String, AdapterExpr)> {
    let flavor = flavor_of(pir)
        .ok_or_else(|| keyword_pir_core::Error::invalid(format!("unknown PIR `{pir}`")))?;
    let (_, reg) = parse_resolved(row, flavor)?;
    Ok((reg.to_string(), reg))
}

/// One cell: the row resolved for the PIR's flavor, evaluated at the reference store size `m`.
///
/// # Errors
/// As [`resolve_row`], and the registry's errors for an unknown id.
pub fn cell(
    reg: &Registry,
    row: &str,
    kind: ConstructionKind,
    pir: &str,
    m: u64,
) -> Result<(AdapterExpr, Verdict)> {
    let (_, expr) = resolve_row(row, pir)?;
    let v = reg.evaluate(kind, pir, &expr, m)?;
    Ok((expr, v))
}

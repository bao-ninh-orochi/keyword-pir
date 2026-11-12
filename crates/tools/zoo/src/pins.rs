//! The pinned facts of a built shape (D74, D81 (4)) and the one check of a pin table against them, shared by the
//! bench (`keyword-pir-bench pins`, `answer`) and the CLI (`keyword-pir run`), so the two cannot disagree on
//! what drift is: every key of [`PIN_KEYS`] is compared, integers exactly and floats to a relative `1e-9`.

use keyword_pir_core::CostReport;
use keyword_pir_recipe::{PinTable, PinValue};

use crate::arms::ShapeProbe;

/// Pin keys that can be computed, in the order they are written.
pub const PIN_KEYS: [&str; 5] = ["n_cells", "rho", "lanes", "map_bytes", "expansion"];

/// The relative tolerance of a float pin.
const FLOAT_TOL: f64 = 1e-9;

/// What the adapter fixed for one variant at one scale.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PinFacts {
    /// Cells `N` of the relaxed database.
    pub n_cells: u64,
    /// Rows of the adapter's matrix (linear adapters only).
    pub rho: Option<u32>,
    /// Lanes of the adapter's matrix (linear adapters only).
    pub lanes: Option<u32>,
    /// Bytes of `pp_R` that grow with the store.
    pub map_bytes: u64,
    /// Expansion `e = N / m`.
    pub expansion: f64,
}

impl PinFacts {
    /// From the built cost report of a set-up instance.
    #[must_use]
    pub fn from_cost(c: &CostReport) -> Self {
        Self {
            n_cells: c.n_cells,
            rho: c.rho,
            lanes: c.lanes,
            map_bytes: c.client_map_bytes,
            expansion: c.expansion,
        }
    }

    /// From the adapter alone.
    #[must_use]
    pub fn from_probe(p: &ShapeProbe) -> Self {
        Self {
            n_cells: p.n_cells,
            rho: p.rho,
            lanes: p.lanes,
            map_bytes: p.map_bytes,
            expansion: p.expansion,
        }
    }

    /// The pin table (`rho` and `lanes` only where they exist).
    #[must_use]
    pub fn to_table(&self) -> PinTable {
        let mut t = PinTable::new();
        let int = |x: u64| PinValue::Int(i64::try_from(x).unwrap_or(i64::MAX));
        t.insert("n_cells".into(), int(self.n_cells));
        if let Some(r) = self.rho {
            t.insert("rho".into(), int(u64::from(r)));
        }
        if let Some(l) = self.lanes {
            t.insert("lanes".into(), int(u64::from(l)));
        }
        t.insert("map_bytes".into(), int(self.map_bytes));
        t.insert("expansion".into(), PinValue::Float(self.expansion));
        t
    }

    /// One line per pin of `pinned` that differs from these facts. A pin that cannot be computed (a candidate
    /// key such as `b_max`) is ignored; a pin it can compute but the facts lack (`rho` of a non-linear adapter)
    /// is a difference.
    #[must_use]
    pub fn drift(&self, pinned: &PinTable) -> Vec<String> {
        let ours = self.to_table();
        let mut out = Vec::new();
        for (k, want) in pinned {
            if !PIN_KEYS.contains(&k.as_str()) {
                continue;
            }
            match (ours.get(k), want) {
                (Some(PinValue::Int(a)), PinValue::Int(b)) if a == b => {}
                (Some(PinValue::Float(a)), PinValue::Float(b))
                    if (a - b).abs() <= FLOAT_TOL * b.abs().max(1.0) => {}
                (Some(got), _) => out.push(format!("{k}: pinned {want}, built {got}")),
                (None, _) => out.push(format!("{k}: pinned {want}, not available here")),
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn facts() -> PinFacts {
        PinFacts {
            n_cells: 1_010_000,
            rho: Some(252_526),
            lanes: Some(4),
            map_bytes: 0,
            expansion: 1.010_104,
        }
    }

    #[test]
    fn facts_round_trip_through_a_table_without_drift() {
        let f = facts();
        assert!(f.drift(&f.to_table()).is_empty());
        let mut t = f.to_table();
        t.insert("rho".into(), PinValue::Int(1));
        let d = f.drift(&t);
        assert_eq!(d.len(), 1);
        assert!(d[0].starts_with("rho: pinned 1, built 252526"), "{d:?}");
    }

    #[test]
    fn candidate_keys_that_cannot_be_computed_are_ignored() {
        let mut t = facts().to_table();
        t.insert("b_max".into(), PinValue::Int(9));
        assert!(facts().drift(&t).is_empty());
    }

    #[test]
    fn a_pin_the_facts_lack_is_a_difference() {
        let mut f = facts();
        f.rho = None;
        let d = f.drift(&facts().to_table());
        assert!(d.iter().any(|l| l.starts_with("rho")), "{d:?}");
    }

    #[test]
    fn floats_compare_with_a_relative_tolerance() {
        let f = facts();
        let mut t = f.to_table();
        t.insert("expansion".into(), PinValue::Float(1.010_104 + 1e-12));
        assert!(f.drift(&t).is_empty());
        t.insert("expansion".into(), PinValue::Float(1.011));
        assert_eq!(f.drift(&t).len(), 1);
    }

    #[test]
    fn map_bytes_and_expansion_drift_alone() {
        let f = facts();
        let mut t = f.to_table();
        t.insert("map_bytes".into(), PinValue::Int(311_280));
        let d = f.drift(&t);
        assert_eq!(d.len(), 1);
        assert!(
            d[0].starts_with("map_bytes: pinned 311280, built 0"),
            "{d:?}"
        );
        let mut t = f.to_table();
        t.insert("expansion".into(), PinValue::Float(1.5));
        assert_eq!(f.drift(&t).len(), 1);
    }

    #[test]
    fn a_pin_of_the_wrong_type_is_a_difference() {
        let f = facts();
        let mut t = PinTable::new();
        t.insert("rho".into(), PinValue::Float(252_526.0));
        t.insert("n_cells".into(), PinValue::Str("1010000".into()));
        assert_eq!(f.drift(&t).len(), 2);
    }
}

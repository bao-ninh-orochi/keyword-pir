//! Regression pins (D74, D81 (4)): what the placement fits chose, recorded once and checked on every later run.
//!
//! The facts are those of the built cost report that an `answer` row carries (`cells_total`, `rho`, `lanes`,
//! `map_bytes`, `expansion`); `keyword-pir-bench pins` finds them without a PIR through `probe_shape`. At the
//! paper scale they live in the recipe's `[expect."<variant>"]` block, written by a text-preserving patch; at the
//! dev and tiny scales they live in `pins.dev.toml` of the results directory (keyed by variant and `m`), so
//! pipeline runs never dirty the working tree.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use keyword_pir_core::CostReport;
use keyword_pir_recipe::pins::write_pins;
use keyword_pir_recipe::{PinTable, PinValue, ResolvedRecipe};
use keyword_pir_zoo::ShapeProbe;

use crate::catalog::{Catalog, Variant};
use crate::error::BenchError;

/// Pin keys the bench can compute, in the order they are written.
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

    /// One line per pin of `pinned` that differs from these facts. A pin the bench cannot compute (a candidate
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

/// What `pins` did for one variant.
#[derive(Clone, Debug, PartialEq)]
pub enum PinStatus {
    /// The pins were missing and are now written.
    Written,
    /// The pins were present and equal.
    Ok,
    /// The pins are missing (verify-only mode).
    Unpinned,
    /// The pins differ.
    Drift(Vec<String>),
}

/// What `pins` does with pins that exist or do not.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PinMode {
    /// Write missing pins, verify present ones (the default).
    WriteMissing,
    /// Never write; missing pins are reported.
    VerifyOnly,
    /// Overwrite (a deliberate re-pin, D74).
    Rewrite,
}

/// Where pins live for one run.
#[derive(Debug)]
pub struct PinStore<'a> {
    catalog: &'a Catalog,
    results_dir: &'a Path,
}

impl<'a> PinStore<'a> {
    /// A store over the catalog (paper-scale pins) and the results directory (dev cache).
    #[must_use]
    pub fn new(catalog: &'a Catalog, results_dir: &'a Path) -> Self {
        Self {
            catalog,
            results_dir,
        }
    }

    fn cache_path(&self) -> PathBuf {
        self.results_dir.join("pins.dev.toml")
    }

    fn cache_key(v: &Variant, r: &ResolvedRecipe) -> String {
        format!(
            "{}#m={}#vb={}",
            v.id,
            r.store.m,
            r.store.value_bytes.unwrap_or(0)
        )
    }

    fn read_cache(&self) -> Result<toml::Table, BenchError> {
        match std::fs::read_to_string(self.cache_path()) {
            Ok(t) => t.parse::<toml::Table>().map_err(|e| BenchError::Recipe {
                message: format!("pins.dev.toml: {e}"),
            }),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(toml::Table::new()),
            Err(e) => Err(BenchError::io("read pins.dev.toml", &e)),
        }
    }

    /// The pins of a variant at the scale of `r`, if any.
    ///
    /// # Errors
    /// [`BenchError::Io`] or [`BenchError::Recipe`] for an unreadable cache.
    pub fn lookup(&self, v: &Variant, r: &ResolvedRecipe) -> Result<Option<PinTable>, BenchError> {
        if r.is_paper_scale() {
            let t = self.catalog.entries()[v.entry].recipe.pins(&v.id);
            return Ok(t.filter(|t| !t.is_empty()).cloned());
        }
        let cache = self.read_cache()?;
        let Some(toml::Value::Table(t)) = cache.get(&Self::cache_key(v, r)) else {
            return Ok(None);
        };
        let mut out = PinTable::new();
        for (k, val) in t {
            out.insert(
                k.clone(),
                match val {
                    toml::Value::Integer(i) => PinValue::Int(*i),
                    toml::Value::Float(x) => PinValue::Float(*x),
                    other => PinValue::Str(other.to_string()),
                },
            );
        }
        Ok((!out.is_empty()).then_some(out))
    }

    /// Write (overwrite) the pins of a variant at the scale of `r`: into the recipe file at paper scale, into
    /// the dev cache otherwise.
    ///
    /// # Errors
    /// [`BenchError::InvalidArgs`] when a paper-scale pin has no recipe file to go into;
    /// [`BenchError::Io`], [`BenchError::Recipe`].
    pub fn store(
        &self,
        v: &Variant,
        r: &ResolvedRecipe,
        facts: &PinFacts,
    ) -> Result<(), BenchError> {
        let table = facts.to_table();
        if r.is_paper_scale() {
            let entry = &self.catalog.entries()[v.entry];
            let path = entry.path.as_ref().ok_or_else(|| BenchError::InvalidArgs {
                what: "paper-scale pins are written into recipes/*.toml: pass --recipes-dir".into(),
            })?;
            // Re-read: another variant of this recipe may have been pinned a moment ago.
            let text = std::fs::read_to_string(path)
                .map_err(|e| BenchError::io(format!("read {}", path.display()), &e))?;
            let key = v.id.pin_key().ok_or_else(|| BenchError::InvalidArgs {
                what: format!("{} has no pin key", v.id),
            })?;
            let patched = write_pins(&text, &key, &table)?;
            return atomic_write(path, &patched);
        }
        let mut cache = self.read_cache()?;
        let mut t = toml::Table::new();
        for (k, val) in &table {
            t.insert(
                k.clone(),
                match val {
                    PinValue::Int(i) => toml::Value::Integer(*i),
                    PinValue::Float(x) => toml::Value::Float(*x),
                    PinValue::Str(s) => toml::Value::String(s.clone()),
                    PinValue::Bool(b) => toml::Value::Boolean(*b),
                },
            );
        }
        cache.insert(Self::cache_key(v, r), toml::Value::Table(t));
        let mut text =
            String::from("# Dev and tiny-scale pins (D81 (4)); a cache, never committed.\n");
        let _ = write!(text, "{cache}");
        std::fs::create_dir_all(self.results_dir)
            .map_err(|e| BenchError::io("create results directory", &e))?;
        atomic_write(&self.cache_path(), &text)
    }

    /// Apply `mode` to one variant given the facts the adapter fixed.
    ///
    /// # Errors
    /// As [`lookup`](Self::lookup) and [`store`](Self::store).
    pub fn apply(
        &self,
        v: &Variant,
        r: &ResolvedRecipe,
        facts: &PinFacts,
        mode: PinMode,
    ) -> Result<PinStatus, BenchError> {
        let existing = self.lookup(v, r)?;
        match (existing, mode) {
            (_, PinMode::Rewrite) => {
                self.store(v, r, facts)?;
                Ok(PinStatus::Written)
            }
            (Some(pinned), _) => {
                let d = facts.drift(&pinned);
                Ok(if d.is_empty() {
                    PinStatus::Ok
                } else {
                    PinStatus::Drift(d)
                })
            }
            (None, PinMode::WriteMissing) => {
                self.store(v, r, facts)?;
                Ok(PinStatus::Written)
            }
            (None, PinMode::VerifyOnly) => Ok(PinStatus::Unpinned),
        }
    }
}

fn atomic_write(path: &Path, text: &str) -> Result<(), BenchError> {
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, text)
        .map_err(|e| BenchError::io(format!("write {}", tmp.display()), &e))?;
    std::fs::rename(&tmp, path)
        .map_err(|e| BenchError::io(format!("rename to {}", path.display()), &e))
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
    fn candidate_keys_the_bench_cannot_compute_are_ignored() {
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
}

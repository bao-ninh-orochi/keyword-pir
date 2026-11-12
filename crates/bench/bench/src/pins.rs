//! Regression pins (D74, D81 (4)): what the placement fits chose, recorded once and checked on every later run.
//!
//! The facts are those of the built cost report that an `answer` row carries (`cells_total`, `rho`, `lanes`,
//! `map_bytes`, `expansion`); `keyword-pir-bench pins` finds them without a PIR through `probe_shape`. At the
//! paper scale they live in the recipe's `[expect."<variant>"]` block, written by a text-preserving patch; at the
//! dev and tiny scales they live in `pins.dev.toml` of the results directory (keyed by variant, `m`, value size
//! and seed), so pipeline runs never dirty the working tree.
//!
//! The recipe's block holds the facts of the recipe exactly as written. A run that changes anything the recipe
//! hash covers (`m`, the value size, the seed) is a rescaled run: it reads and writes the dev cache only, so it
//! can neither fail on the recipe's pins nor overwrite them (F-BENA-01, F-BENA-02).

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use keyword_pir_recipe::pins::write_pins;
use keyword_pir_recipe::{Construction, PinTable, PinValue, ResolvedRecipe};
pub use keyword_pir_zoo::{PIN_KEYS, PinFacts};

use crate::catalog::{Catalog, Variant};
use crate::error::BenchError;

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
            "{}#m={}#vb={}#seed={}",
            v.id,
            r.store.m,
            r.store.value_bytes.unwrap_or(0),
            r.seed_source
        )
    }

    /// True if the pins of `r` live in the recipe file: `r` is the variant exactly as the recipe resolves it
    /// (the recipe hash, which covers `m`, the value size and the seed, is unchanged) and it is at the paper
    /// scale. A rescaled run or a seed override is never pinned in the recipe.
    #[must_use]
    pub fn in_recipe(v: &Variant, r: &ResolvedRecipe) -> bool {
        r.is_paper_scale() && r.hash() == v.resolved.hash()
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

    /// The pins of a variant at the scale and seed of `r`, if any.
    ///
    /// # Errors
    /// [`BenchError::Io`] or [`BenchError::Recipe`] for an unreadable cache.
    pub fn lookup(&self, v: &Variant, r: &ResolvedRecipe) -> Result<Option<PinTable>, BenchError> {
        let linear = r.construction == Some(Construction::Linear);
        if Self::in_recipe(v, r) {
            let t = self.catalog.entries()[v.entry].recipe.pins(&v.id);
            return Ok(vet_pins(&v.id.to_string(), t.cloned(), linear));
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
        Ok(vet_pins(&v.id.to_string(), Some(out), linear))
    }

    /// Write (overwrite) the pins of a variant at the scale and seed of `r`: into the recipe file when `r` is
    /// the recipe as written at the paper scale ([`in_recipe`](Self::in_recipe)), into the dev cache otherwise.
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
        if Self::in_recipe(v, r) {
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

/// What a pin block holds, as far as it can be checked.
#[derive(Debug, PartialEq, Eq)]
enum BlockState {
    /// No key that `pins` computes (an empty block, or one with candidate keys such as `b_max` only): nothing
    /// about the fit would be verified.
    NoComputableKey,
    /// Some computable keys, but not all that the adapter fixes: the missing ones.
    Partial(Vec<&'static str>),
    /// Every key the adapter fixes.
    Complete,
}

/// Classify a pin block. `n_cells`, `map_bytes` and `expansion` are fixed by every adapter, `rho` and `lanes` by
/// the linear ones.
fn block_state(t: &PinTable, linear: bool) -> BlockState {
    if !PIN_KEYS.iter().any(|k| t.contains_key(*k)) {
        return BlockState::NoComputableKey;
    }
    let expected: &[&'static str] = if linear {
        &PIN_KEYS
    } else {
        &["n_cells", "map_bytes", "expansion"]
    };
    let missing: Vec<&'static str> = expected
        .iter()
        .copied()
        .filter(|k| !t.contains_key(*k))
        .collect();
    if missing.is_empty() {
        BlockState::Complete
    } else {
        BlockState::Partial(missing)
    }
}

/// The pin block of a variant if it verifies anything: a block without a computable key is no pin (the run is
/// `unpinned`), and a block that lacks some of the keys the adapter fixes is used but reported on stderr
/// (F-BENA-23).
fn vet_pins(variant: &str, t: Option<PinTable>, linear: bool) -> Option<PinTable> {
    let t = t?;
    match block_state(&t, linear) {
        BlockState::NoComputableKey => {
            if !t.is_empty() {
                eprintln!(
                    "pins: {variant}: the pin block has no key that can be checked ({}); treated as unpinned",
                    t.keys().cloned().collect::<Vec<_>>().join(", ")
                );
            }
            None
        }
        BlockState::Partial(missing) => {
            eprintln!(
                "pins: {variant}: the pin block lacks {}; those facts are not verified",
                missing.join(", ")
            );
            Some(t)
        }
        BlockState::Complete => Some(t),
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

    fn table(keys: &[&str]) -> PinTable {
        keys.iter()
            .map(|k| ((*k).to_string(), PinValue::Int(1)))
            .collect()
    }

    #[test]
    fn a_block_with_only_candidate_keys_is_no_pin() {
        assert_eq!(vet_pins("v", Some(table(&["b_max"])), false), None);
        assert_eq!(vet_pins("v", Some(table(&["map_bytes_x"])), true), None);
        assert_eq!(vet_pins("v", Some(PinTable::new()), false), None);
        assert_eq!(vet_pins("v", None, false), None);
    }

    #[test]
    fn a_partial_linear_block_is_reported_but_still_used() {
        let t = table(&["n_cells", "map_bytes", "expansion", "b_max"]);
        assert_eq!(
            block_state(&t, true),
            BlockState::Partial(vec!["rho", "lanes"])
        );
        assert_eq!(vet_pins("v", Some(t.clone()), true), Some(t.clone()));
        // The same block is complete for an adapter without rho and lanes.
        assert_eq!(block_state(&t, false), BlockState::Complete);
        assert_eq!(
            block_state(&table(&["rho"]), false),
            BlockState::Partial(vec!["n_cells", "map_bytes", "expansion"])
        );
    }

    #[test]
    fn every_shipped_pin_block_is_complete() {
        let c = Catalog::load(None).unwrap();
        let mut seen = 0;
        for e in c.entries() {
            for id in e.recipe.variants() {
                let Some(t) = e.recipe.pins(&id).filter(|t| !t.is_empty()) else {
                    continue;
                };
                let linear =
                    e.recipe.resolve(&id).unwrap().construction == Some(Construction::Linear);
                assert_eq!(block_state(t, linear), BlockState::Complete, "{id}");
                seen += 1;
            }
        }
        assert!(seen >= 20, "{seen}");
    }
}

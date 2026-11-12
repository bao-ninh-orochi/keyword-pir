//! The JSON sidecar `<results-dir>/run.json` (09 section 5, S4 section 3.6): the schema version, the provenance of
//! the run and the resolved form of every recipe variant that wrote a row. The CSVs stay the report's input; the
//! sidecar says what was run and how.
//!
//! It is written by read-merge-write with an atomic rename (benches run one after the other; the `expand --jobs`
//! workers never write it).

use std::collections::BTreeMap;
use std::path::Path;

use keyword_pir_recipe::ResolvedRecipe;
use keyword_pir_recipe::result::Provenance;
use serde::{Deserialize, Serialize};

use crate::env::RunMeta;
use crate::error::BenchError;

/// The `schema` string of `run.json`.
pub const RUN_SCHEMA: &str = "keyword-pir/run/v1";

/// What the sidecar records about one variant.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RecipeEntry {
    /// `sha256:<hex>` recipe hash.
    pub hash: String,
    /// The canonical resolved form that is hashed.
    pub resolved: String,
    /// `ok`, `written`, `unpinned`, or `none` (no pins apply).
    pub pins: String,
    /// The `table` column of its rows.
    pub table: String,
    /// True if every row of this variant met the measurement contract.
    pub contract: bool,
}

/// The document.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RunSidecar {
    /// `keyword-pir/run/v1`.
    pub schema: String,
    /// Run-level provenance.
    pub provenance: Provenance,
    /// By variant id.
    pub recipes: BTreeMap<String, RecipeEntry>,
}

impl RunSidecar {
    /// A document with the provenance of `meta` and no recipes.
    #[must_use]
    pub fn new(meta: &RunMeta) -> Self {
        Self {
            schema: RUN_SCHEMA.to_string(),
            provenance: Provenance {
                run_id: meta.run_id.clone(),
                framework_version: meta.framework_version.clone(),
                git_commit: meta.git_commit.clone(),
                catalogue_hash: meta.catalogue_hash.clone(),
                machine: meta.machine.clone(),
                cpu: meta.cpu.clone(),
                rustc: meta.rustc.clone(),
                rustflags: meta.rustflags.clone(),
                target_features: meta.target_features.clone(),
                os: meta.os.clone(),
                utc: meta.utc.clone(),
            },
            recipes: BTreeMap::new(),
        }
    }
}

/// Merge one variant into `<results_dir>/run.json` (creating it): the provenance of the first writer stays.
///
/// # Errors
/// [`BenchError::Io`] for a filesystem failure, [`BenchError::Recipe`] for an unparsable existing file.
pub fn record(
    results_dir: &Path,
    meta: &RunMeta,
    r: &ResolvedRecipe,
    pins: &str,
    table: &str,
    contract: bool,
) -> Result<(), BenchError> {
    std::fs::create_dir_all(results_dir)
        .map_err(|e| BenchError::io("create results directory", &e))?;
    let path = results_dir.join("run.json");
    let mut doc = match std::fs::read_to_string(&path) {
        Ok(text) => serde_json::from_str::<RunSidecar>(&text).map_err(|e| BenchError::Recipe {
            message: format!("{}: {e}", path.display()),
        })?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => RunSidecar::new(meta),
        Err(e) => return Err(BenchError::io(format!("read {}", path.display()), &e)),
    };
    let entry = doc
        .recipes
        .entry(r.variant.to_string())
        .or_insert_with(|| RecipeEntry {
            hash: r.hash().to_string(),
            resolved: r.canonical_text(),
            pins: pins.to_string(),
            table: table.to_string(),
            contract,
        });
    entry.hash = r.hash().to_string();
    entry.resolved = r.canonical_text();
    entry.pins = pins.to_string();
    entry.table = table.to_string();
    entry.contract &= contract;
    let text = serde_json::to_string_pretty(&doc).map_err(|e| BenchError::Recipe {
        message: e.to_string(),
    })?;
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, format!("{text}\n"))
        .map_err(|e| BenchError::io(format!("write {}", tmp.display()), &e))?;
    std::fs::rename(&tmp, &path)
        .map_err(|e| BenchError::io(format!("rename to {}", path.display()), &e))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::Catalog;

    #[test]
    fn records_merge_and_keep_the_first_provenance() {
        let dir = tempfile::tempdir().unwrap();
        let meta = RunMeta::from_lookup(|_| None, 0);
        let c = Catalog::load(None).unwrap();
        let a = c.find("lanepir-s@256").unwrap().resolved;
        let b = c.find("lanepir-f@256").unwrap().resolved;
        record(dir.path(), &meta, &a, "ok", "t2", true).unwrap();
        let mut later = meta.clone();
        later.run_id = "other".into();
        record(dir.path(), &later, &b, "unpinned", "t3", false).unwrap();
        record(dir.path(), &later, &a, "ok", "t2", false).unwrap();
        let doc: RunSidecar =
            serde_json::from_str(&std::fs::read_to_string(dir.path().join("run.json")).unwrap())
                .unwrap();
        assert_eq!(doc.schema, RUN_SCHEMA);
        assert_eq!(doc.provenance.run_id, meta.run_id);
        assert_eq!(doc.recipes.len(), 2);
        assert!(
            !doc.recipes["lanepir-s@256"].contract,
            "contract is the AND of the rows"
        );
        assert_eq!(doc.recipes["lanepir-f@256"].pins, "unpinned");
        assert!(doc.recipes["lanepir-s@256"].hash.starts_with("sha256:"));
    }
}

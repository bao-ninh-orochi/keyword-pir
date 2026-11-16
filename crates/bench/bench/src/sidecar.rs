//! The JSON sidecar `<results-dir>/run.json` (`docs/bench.md`, "CSV files"): the schema version, the provenance of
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

use crate::env::{BuildInfo, RunMeta};
use crate::error::BenchError;
use crate::guard::{MachineState, ThreadVerdict};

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

/// What the sidecar records about one bench run (one `answer` row, or the trials of one `setup` run). Unlike
/// [`RecipeEntry`], which keeps one entry per variant, every run has its own record: a dev and a paper-scale run
/// of one variant, or an `answer` and a `setup` run, all survive, each with its own provenance and with the facts
/// the CSV schema has no column for (F-BENA-25, and F-BENA-19, F-BENA-12, F-BENA-08, F-BENA-27).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct RunRecord {
    /// `answer` or `setup`.
    pub bench: String,
    /// The variant id.
    pub variant: String,
    /// The `table` column of its rows.
    pub table: String,
    /// `sha256:<hex>` recipe hash of the run's resolved recipe (it covers `m`, the value size and the seed).
    pub hash: String,
    /// Key count of the run.
    pub m: u64,
    /// Value size of the run, in bytes.
    pub value_bytes: u32,
    /// True for a rescaled run.
    pub dev: bool,
    /// True if every row of this run met the measurement contract.
    pub contract: bool,
    /// The reasons of the rows that did not (the `non_contract` column), de-duplicated.
    pub non_contract: Vec<String>,
    /// `run_id` of the process that wrote it (the top-level provenance is the first writer's).
    pub run_id: String,
    /// `git_commit` of that process.
    pub git_commit: String,
    /// UTC start time of that process.
    pub utc: String,
    /// What the CPU-time watch of the timed regions found: `single`, `violated` or `unchecked` (nothing could be
    /// compared: not Linux, or the watch was off).
    pub threads_check: String,
    /// `Cpus_allowed_list` at the start of the run (`unknown` where unreadable).
    pub cpu_affinity: String,
    /// The CPU frequency governor(s) at the start of the run (`unknown` where unreadable).
    pub governor: String,
    /// How the binary was built.
    pub build: Option<BuildInfo>,
    /// `answer` runs of an LWE PIR: the register-blocking factor of the Answer kernel's dispatch arm for the
    /// answer width `omega` (`keyword_pir_lwe::answer_rows_per_pass`). Absent for other PIRs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kernel_rows_per_pass: Option<u32>,
    /// The answer width `omega` the arm was taken for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kernel_omega: Option<u64>,
    /// `setup` runs: per trial, the seconds of the phases outside `fit`, `place`, `solve`, `peel` and the PIR's
    /// `lift`, `expand`, `hint` (the `other` of `phases.rs`, for example `interleave`), which `setup.csv` has no
    /// column for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub other_s: Option<Vec<f64>>,
}

impl RunRecord {
    /// A record of one run of `r` with the provenance of `meta`, the machine state of now and the build of this
    /// binary; the verdicts and the per-bench facts are filled by the caller.
    #[must_use]
    pub fn new(bench: &str, meta: &RunMeta, r: &ResolvedRecipe, table: &str, dev: bool) -> Self {
        let machine = MachineState::read();
        Self {
            bench: bench.to_string(),
            variant: r.variant.to_string(),
            table: table.to_string(),
            hash: r.hash().to_string(),
            m: r.store.m,
            value_bytes: r.store.value_bytes.unwrap_or(0),
            dev,
            contract: false,
            non_contract: Vec::new(),
            run_id: meta.run_id.clone(),
            git_commit: meta.git_commit.clone(),
            utc: meta.utc.clone(),
            threads_check: ThreadVerdict::Unchecked.as_str().to_string(),
            cpu_affinity: machine.cpu_affinity,
            governor: machine.governor,
            build: Some(BuildInfo::current()),
            kernel_rows_per_pass: None,
            kernel_omega: None,
            other_s: None,
        }
    }
}

/// The document.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RunSidecar {
    /// `keyword-pir/run/v1`.
    pub schema: String,
    /// Run-level provenance of the first writer.
    pub provenance: Provenance,
    /// By variant id.
    pub recipes: BTreeMap<String, RecipeEntry>,
    /// One record per run, in the order they were written; a record with the same `(bench, variant, table,
    /// hash, run_id)` as an earlier one replaces it. Absent in sidecars written before it existed.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub runs: Vec<RunRecord>,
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
            runs: Vec::new(),
        }
    }
}

/// Merge one variant and one run record into `<results_dir>/run.json` (creating it): the top-level provenance of
/// the first writer stays, and the run record carries the provenance and the facts of this run.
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
    run: &RunRecord,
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
    let same = |o: &RunRecord| {
        (&o.bench, &o.variant, &o.table, &o.hash, &o.run_id)
            == (&run.bench, &run.variant, &run.table, &run.hash, &run.run_id)
    };
    match doc.runs.iter_mut().find(|o| same(o)) {
        Some(old) => *old = run.clone(),
        None => doc.runs.push(run.clone()),
    }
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
    use keyword_pir_recipe::ResolvedRecipe;

    #[test]
    fn records_merge_and_keep_the_first_provenance() {
        let dir = tempfile::tempdir().unwrap();
        let meta = RunMeta::from_lookup(|_| None, 0);
        let c = Catalog::load(None).unwrap();
        let a = c.find("lanepir-s@256").unwrap().resolved;
        let b = c.find("lanepir-f@256").unwrap().resolved;
        let rec = |m: &RunMeta, r: &ResolvedRecipe, table: &str, dev: bool| {
            RunRecord::new("answer", m, r, table, dev)
        };
        record(
            dir.path(),
            &meta,
            &a,
            "ok",
            "t2",
            true,
            &rec(&meta, &a, "t2", false),
        )
        .unwrap();
        let mut later = meta.clone();
        later.run_id = "other".into();
        record(
            dir.path(),
            &later,
            &b,
            "unpinned",
            "t3",
            false,
            &rec(&later, &b, "t3", false),
        )
        .unwrap();
        record(
            dir.path(),
            &later,
            &a,
            "ok",
            "t2",
            false,
            &rec(&later, &a, "t2", false),
        )
        .unwrap();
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

    /// F-BENA-25: a dev and a paper-scale record of one variant both survive, each with the provenance of its
    /// own run; the same run recorded twice is one record; the entry per variant keeps its old meaning.
    #[test]
    fn runs_of_one_variant_at_two_scales_both_survive_with_their_own_provenance() {
        let dir = tempfile::tempdir().unwrap();
        let meta = RunMeta::from_lookup(|_| None, 0);
        let c = Catalog::load(None).unwrap();
        let paper = c.find("lanepir-s@256").unwrap().resolved;
        let dev = paper.with_store_m(4096).unwrap();
        let mut first = RunRecord::new("answer", &meta, &paper, "t2", false);
        first.contract = true;
        record(dir.path(), &meta, &paper, "ok", "t2", true, &first).unwrap();
        let mut later = meta.clone();
        later.run_id = "later-run".into();
        later.git_commit = "abcdef012345".into();
        let mut second = RunRecord::new("answer", &later, &dev, "dev", true);
        second.non_contract = vec!["dev".into()];
        record(dir.path(), &later, &dev, "written", "dev", false, &second).unwrap();
        // The same run again replaces its record.
        record(dir.path(), &later, &dev, "written", "dev", false, &second).unwrap();
        let text = std::fs::read_to_string(dir.path().join("run.json")).unwrap();
        let doc: RunSidecar = serde_json::from_str(&text).unwrap();
        assert_eq!(doc.runs.len(), 2);
        assert_eq!(
            (doc.runs[0].m, doc.runs[0].dev, doc.runs[0].contract),
            (1_000_000, false, true)
        );
        assert_eq!((doc.runs[1].m, doc.runs[1].dev), (4096, true));
        assert_eq!(doc.runs[1].run_id, "later-run");
        assert_eq!(doc.runs[1].git_commit, "abcdef012345");
        assert_ne!(doc.runs[0].hash, doc.runs[1].hash);
        assert_eq!(
            doc.provenance.run_id, meta.run_id,
            "the top level is the first writer's"
        );
        assert!(doc.runs[0].build.is_some() && !doc.runs[0].cpu_affinity.is_empty());
        // The keys are all there; the optional ones are absent when unset.
        assert!(text.contains("\"threads_check\"") && !text.contains("kernel_rows_per_pass"));
    }

    /// A sidecar written before `runs` existed still reads, and the archived layout of its keys is unchanged.
    #[test]
    fn an_older_sidecar_without_runs_reads() {
        let old = r#"{"schema":"keyword-pir/run/v1","provenance":{"run_id":"r","framework_version":"0.1.0",
            "git_commit":"c","catalogue_hash":"none","machine":"m","cpu":"unknown","rustc":"x","rustflags":"none",
            "target_features":"sse2","os":"linux","utc":"u"},"recipes":{}}"#;
        let doc: RunSidecar = serde_json::from_str(old).unwrap();
        assert!(doc.runs.is_empty());
    }
}

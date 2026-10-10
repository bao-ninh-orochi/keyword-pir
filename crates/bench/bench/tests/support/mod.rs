//! Helpers of the integration tests: a `Common` for a temporary results directory and a fixed fake environment.
#![allow(dead_code)]

use std::path::{Path, PathBuf};

use keyword_pir_bench::cli::Common;
use keyword_pir_bench::env::RunMeta;

/// Flags for a tiny-scale run into `dir`; the recipes come from the embedded copies.
pub fn common(dir: &Path, m: u64) -> Common {
    Common {
        results_dir: Some(dir.to_path_buf()),
        recipes_dir: PathBuf::from("no-such-recipes-dir"),
        dev: true,
        m: Some(m),
        value_bytes: None,
        max_mem_gb: Some(8.0),
        allow_debug: true,
        allow_unpinned: false,
        bench: false,
    }
}

/// The fixed fake environment of the golden tests (never the machine's).
pub fn fake_meta() -> RunMeta {
    RunMeta {
        run_id: "20261010T000000Z-fake".into(),
        git_commit: "0123456789ab".into(),
        machine: "fakehost | Fake CPU 3000".into(),
        cpu: "Fake CPU 3000".into(),
        rustc: "rustc 1.85.0 (fake 2025-01-01)".into(),
        rustflags: "none".into(),
        target_features: "sse2".into(),
        os: "fakeos".into(),
        utc: "2026-10-10T00:00:00Z".into(),
        framework_version: "0.1.0".into(),
        catalogue_hash: "none".into(),
        table: String::new(),
    }
}

/// The data rows of a CSV file as vectors of fields, with the header.
pub fn read_csv(path: &Path) -> (Vec<String>, Vec<Vec<String>>) {
    let text = std::fs::read_to_string(path).expect("csv exists");
    let mut lines = text.lines();
    let header: Vec<String> = lines
        .next()
        .expect("header")
        .split(',')
        .map(String::from)
        .collect();
    let rows = lines
        .map(|l| l.split(',').map(String::from).collect())
        .collect();
    (header, rows)
}

/// The value of column `name` in `row`.
pub fn col<'a>(header: &[String], row: &'a [String], name: &str) -> &'a str {
    let i = header
        .iter()
        .position(|h| h == name)
        .unwrap_or_else(|| panic!("no column {name}"));
    &row[i]
}

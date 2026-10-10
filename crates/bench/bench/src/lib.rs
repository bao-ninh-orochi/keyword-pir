//! Measurement contract and benchmarks. Bench targets `answer`, `setup` and `kernel_parity` (`harness = false`) drive
//! the typed arms of `keyword-pir-zoo`; feature `mock` adds the MockPir recipes (INSECURE, never in a paper table).
//!
//! The binary `keyword-pir-bench` has the subcommands `list`, `params`, `pins`, `expand`, `appb`, `setup`, `report` and `drift`;
//! `report` and `drift` read the CSVs back (module `report`).
//!
//! Server work is described as "Answer runs k times, each on a database of N cells".

pub mod analytic;
pub mod appb;
pub mod catalog;
pub mod cli;
pub mod csv;
pub mod env;
pub mod error;
pub mod expand;
pub mod fmt;
pub mod guard;
pub mod instance;
pub mod list;
pub mod measure;
pub mod parity;
pub mod phases;
pub mod pins;
pub mod report;
pub mod rows;
pub mod run;
pub mod sidecar;
pub mod workload;

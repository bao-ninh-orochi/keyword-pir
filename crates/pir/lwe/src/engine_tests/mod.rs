//! The LanePIR engine tests that need crate-private internals (D82 (6)): they were integration
//! tests in `lanepir-lwe` (the LanePIR repository) and now live in the crate.

mod golden;
mod lemma_1;
mod parallel_equivalence;
mod parallel_threads;
mod rejection;
mod validation;

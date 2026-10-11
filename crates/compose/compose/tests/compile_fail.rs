//! Compile-fail tests (design `08` section 7, trybuild =1.0.119, D41): the combinations the compatibility matrix
//! rejects must not compile, and the error must name the fix. One test binary; every case has a passing control
//! in `compile_pass/` (D43a): the same code with the one offending line fixed, which also runs and must exit 0.
//!
//! The `.stderr` snapshots are tied to rustc 1.85.0 and are re-blessed (`TRYBUILD=overwrite`) only in a
//! toolchain-bump PR. Cases: CF1 `partite_with_bff`, CF2 `hom_with_ribbon`, CF3 `hom_with_opaque_pir`, CF4
//! `lane_with_bff`, CF5 `lane_with_index_only_pir`, CF6 `interleave_cuckoo`, CF7 `onelane_pick`, CF8
//! `wholerows_bff`, CF9 `state_reuse`, CF9b `recover_sum_state_reuse`, CF10 `add_finalised_answers`, CF12
//! `stack_of_onelane`. CF11 (`declare_overclaim`) lives in the registry crate
//! (`crates/tools/registry/tests/compile_fail/`), which owns `declare_adapter!`.

#[test]
fn compile_fail() {
    let t = trybuild::TestCases::new();
    t.compile_fail("tests/compile_fail/*.rs");
    t.pass("tests/compile_pass/*.rs");
}

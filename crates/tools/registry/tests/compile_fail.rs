//! Compile-fail test CF11 `declare_overclaim` (design `08` section 7, trybuild =1.0.119, D41): a
//! `declare_adapter!` that claims a capability its type lacks must not compile. The other compile-fail cases
//! (CF1 to CF10, CF12, CF9b) live in `keyword-pir-compose`, which cannot reach `declare_adapter!`. The passing
//! control in `compile_pass/` is the same declaration without `Mergeable`. The `.stderr` snapshot is tied to
//! rustc 1.85.0 and is re-blessed (`TRYBUILD=overwrite`) only in a toolchain-bump PR.
//!
//! One more reason to re-bless: rustc's E0277 help lists the types that implement `Mergeable` in the crates this
//! test links (the registry's dev-dependencies: the testkit and the erased crate). Adding or renaming a
//! `Mergeable` implementor in one of them changes the snapshot. The list cannot be hidden: the "and N others"
//! form of rustc (more than eight candidates) still prints N, and the macro's bound names a core trait, so a
//! local trait cannot stand in for it. Stable rustdoc does not check `compile_fail,E....` codes (D108), so a
//! doctest would not enforce the case.

#[test]
fn compile_fail() {
    let t = trybuild::TestCases::new();
    t.compile_fail("tests/compile_fail/*.rs");
    t.pass("tests/compile_pass/*.rs");
}

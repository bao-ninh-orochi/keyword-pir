//! `BuildCtx`: phase log order, children, absorb, threads.

use keyword_pir_core::{BuildCtx, Limits, Seed};

#[test]
fn phase_logs_in_call_order_and_returns_the_value() {
    let mut ctx = BuildCtx::new(Seed::from_u64(3));
    assert_eq!(ctx.phase("a", || 1), 1);
    assert_eq!(ctx.phase("b", || 2), 2);
    let names: Vec<_> = ctx.phases().iter().map(|r| r.name).collect();
    assert_eq!(names, ["a", "b"]);
    assert!(ctx.phases().iter().all(|r| r.index.is_none()));
}

#[test]
fn phase_with_logs_the_outer_record_first() {
    let mut ctx = BuildCtx::new(Seed::from_u64(3));
    ctx.phase_with("outer", |c| {
        c.phase("inner1", || ());
        c.phase_with("inner2", |c| c.phase("leaf", || ()));
    });
    let names: Vec<_> = ctx.phases().iter().map(|r| r.name).collect();
    assert_eq!(names, ["outer", "inner1", "inner2", "leaf"]);
}

#[test]
fn children_derive_seeds_and_inherit_settings() {
    let lim = Limits {
        max_buffer_words: 99,
    };
    let ctx = BuildCtx::new(Seed::from_u64(3))
        .with_limits(lim)
        .with_threads(4);
    let c = ctx.child("x");
    assert_eq!(c.seed(), &ctx.seed().derive("x"));
    assert_eq!((c.limits(), c.threads()), (&lim, 4));
    assert!(c.phases().is_empty());
    let c2 = ctx.child_indexed("part", 2);
    assert_eq!(c2.seed(), &ctx.seed().derive_indexed("part", 2));
    assert_ne!(c2.seed(), ctx.child_indexed("part", 3).seed());
}

#[test]
fn absorb_indexes_unindexed_records_only() {
    let mut ctx = BuildCtx::new(Seed::from_u64(3));
    let mut child = ctx.child_indexed("part", 1);
    child.phase("solve", || ());
    let mut grand = child.child("g");
    grand.phase("peel", || ());
    child.absorb(grand, Some(7));
    ctx.absorb(child, Some(1));
    let got: Vec<_> = ctx.phases().iter().map(|r| (r.name, r.index)).collect();
    assert_eq!(got, [("solve", Some(1)), ("peel", Some(7))]);
    assert_eq!(ctx.take_phases().len(), 2);
    assert!(ctx.phases().is_empty());
}

#[test]
fn zero_threads_are_raised_to_one() {
    assert_eq!(
        BuildCtx::new(Seed::from_u64(0)).with_threads(0).threads(),
        1
    );
}

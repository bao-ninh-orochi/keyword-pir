//! The paper point m = 10^6 at `pow2_load(0.96)`: the (2, 4) configuration of the paper run (D110, the
//! `risepir-s` and `risepir-f` recipes) and the (4, 1) configuration of D45 (the superseded RisePIR one,
//! kept because its sizes are the ones the design documents derive).
mod common;
use common::*;
use keyword_pir_core::*;
use keyword_pir_scf::{Scf, SegmentRule};

fn scf(rule: SegmentRule) -> Scf {
    Scf::new(4, 1, 64, rule).unwrap()
}

#[test]
fn plan_gives_the_d45_sizes() {
    let shape = StoreShape {
        m: 1_000_000,
        value_bytes: 256,
    };
    let c = PayloadCodec::new(64, 256, PlainSpace::pow2(9).unwrap()).unwrap();
    let p = scf(SegmentRule::Pow2AtMostLoad(0.96)).plan(shape, &c);
    assert_eq!(p.d, 4);
    assert_eq!(p.parts, vec![262_144; 4]);
    assert_eq!(p.cell_width, 235);
    assert!((p.expansion - 1.048576).abs() < 1e-12);
    assert_eq!(format!("{:.4}", p.expansion), "1.0486");
    assert_eq!(
        (p.seed_bytes, p.map_bytes, p.aux_bytes, p.basis),
        (64, 0, 0, PlanBasis::Model)
    );
    // the (4, 1) configuration answers 4 w elements of 4 bytes: 3 760 B at 256 B, kappa 9 (payload bytes)
    assert_eq!(4 * u64::from(p.cell_width) * 4, 3760);
    // 1 kB at kappa 9: w = 918, answer 14 688 B
    let c1k = PayloadCodec::new(64, 1024, PlainSpace::pow2(9).unwrap()).unwrap();
    let p1k = scf(SegmentRule::Pow2AtMostLoad(0.96)).plan(
        StoreShape {
            m: 1_000_000,
            value_bytes: 1024,
        },
        &c1k,
    );
    assert_eq!(4 * u64::from(p1k.cell_width) * 4, 14_688);
    // from_num_items would silently double the table
    let q = scf(SegmentRule::FromNumItems).plan(shape, &c);
    assert_eq!(q.parts, vec![524_288; 4]);
    assert!((q.expansion - 2.097152).abs() < 1e-9);
    // bucket 2: the same slot count, half the buckets
    let b2 = Scf::new(4, 2, 64, SegmentRule::Pow2AtMostLoad(0.96))
        .unwrap()
        .plan(shape, &c);
    assert_eq!(b2.parts, vec![131_072; 4]);
    assert_eq!(b2.cell_width, 470);
    assert!((b2.expansion - 1.048576).abs() < 1e-12);
}

/// The plan of the paper run's configuration (D110): arity 2, bucket 4, `pow2_load(0.96)`.
#[test]
fn plan_of_the_paper_run_configuration() {
    let shape = StoreShape {
        m: 1_000_000,
        value_bytes: 256,
    };
    let c = PayloadCodec::new(64, 256, PlainSpace::pow2(9).unwrap()).unwrap();
    let a = Scf::new(2, 4, 64, SegmentRule::Pow2AtMostLoad(0.96)).unwrap();
    assert_eq!(
        a.name(),
        "scf{arity=2,bucket=4,sizing=pow2_load(0.96),f=64}"
    );
    let p = a.plan(shape, &c);
    // 2 instances of 2^17 buckets, a cell is a bucket of 4 slots of w = 235 elements
    assert_eq!(p.d, 2);
    assert_eq!(p.parts, vec![131_072; 2]);
    assert_eq!(p.cell_width, 4 * 235);
    assert!((p.expansion - 1.048576).abs() < 1e-12);
    assert_eq!(
        (p.seed_bytes, p.map_bytes, p.aux_bytes, p.basis),
        (64, 0, 0, PlanBasis::Model)
    );
    // each of the 2 instances answers one cell of 4 w elements of 4 bytes: 2 * 3 760 B in payload bytes
    assert_eq!(2 * u64::from(p.cell_width) * 4, 7520);
    // 1 kB at kappa 9: w = 918
    let c1k = PayloadCodec::new(64, 1024, PlainSpace::pow2(9).unwrap()).unwrap();
    let p1k = a.plan(
        StoreShape {
            m: 1_000_000,
            value_bytes: 1024,
        },
        &c1k,
    );
    assert_eq!(p1k.cell_width, 4 * 918);
    assert_eq!(p1k.parts, vec![131_072; 2]);
}

#[test]
fn bounds_at_f64() {
    let a = scf(SegmentRule::Pow2AtMostLoad(0.96));
    let c = PayloadCodec::new(64, 8, PlainSpace::pow2(9).unwrap()).unwrap();
    let p = a.plan(
        StoreShape {
            m: 1000,
            value_bytes: 8,
        },
        &c,
    );
    // xi <= 4 / 2^64, delta <= 3 / 2^64 (up to the 1 + 2^-63 factor)
    assert!((p.bounds.log2_xi.log2() + 62.0).abs() < 1e-9);
    assert!((p.bounds.log2_delta.log2() - (3f64.log2() - 64.0)).abs() < 1e-9);
    assert_eq!(p.bounds.basis, Basis::Derived);
    // bucket 1, arity 2: a single other slot, so delta is a sum over one term
    let two = Scf::new(2, 1, 64, SegmentRule::FromNumItems).unwrap().plan(
        StoreShape {
            m: 10,
            value_bytes: 8,
        },
        &c,
    );
    assert!((two.bounds.log2_delta.log2() + 64.0).abs() < 1e-9);
}

/// The build at the paper scale with 4-byte values (a smaller payload than the evaluation's, the
/// same table): 4 * 2^18 slots, e = 1.0486, built at the first attempt in about a second.
#[test]
fn build_at_the_paper_point() {
    let a = scf(SegmentRule::Pow2AtMostLoad(0.96));
    let c = PayloadCodec::new(64, 4, PlainSpace::pow2(9).unwrap()).unwrap();
    let kv = store(1_000_000, 4);
    let enc = a
        .encode(&kv, &c, &mut BuildCtx::new(Seed::from_u64(1)))
        .unwrap();
    assert_eq!(enc.public.segment(), 1 << 18);
    println!(
        "attempts {} metrics {:?}",
        enc.report.attempts, enc.report.metrics
    );
    for i in (0..1_000_000).step_by(997) {
        let key = format!("key-{i}").into_bytes();
        assert_eq!(
            lookup(&a, &enc.public, &enc.db, &key),
            Some(value_of(&kv, i))
        );
    }
}

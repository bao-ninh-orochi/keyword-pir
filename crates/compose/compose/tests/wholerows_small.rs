//! `WholeRows` on a store smaller than the window (N < d): plan and build must agree (review R3).
use keyword_pir_compose::*;
use keyword_pir_core::*;
use keyword_pir_testkit::toys::*;

fn adapter() -> WholeRows<ToyUnitPick> {
    WholeRows::new(ToyUnitPick::new(4, 32), RowShape::Kpir, 1).unwrap()
}

fn kv(m: usize) -> VecKv {
    let pairs = (0..m)
        .map(|i| {
            let v = u8::try_from(i % 251).unwrap();
            (format!("key-{i}").into_bytes(), vec![v; 4])
        })
        .collect();
    VecKv::new(4, pairs).unwrap()
}

fn shape(m: u64) -> StoreShape {
    StoreShape { m, value_bytes: 4 }
}

fn codec(a: &WholeRows<ToyUnitPick>) -> PayloadCodec {
    PayloadCodec::new(a.fingerprint_bits(), 4, PlainSpace::pow2(8).unwrap()).unwrap()
}

#[test]
fn n_below_d_plans_an_empty_shape_and_fails_to_build() {
    let a = adapter();
    let c = codec(&a);
    // the toy's window has 11 cells, so a store of fewer pairs has N < d
    for m in [1u64, 5, 10] {
        let lp = a.plan(shape(m), &c);
        assert_eq!(
            (lp.rows, lp.lanes),
            (0, 0),
            "m = {m}: plan must not look buildable"
        );
        let r = a.encode(
            &kv(usize::try_from(m).unwrap()),
            &c,
            &mut BuildCtx::new(Seed::from_u64(1)),
        );
        assert!(r.is_err(), "m = {m}: encode must fail too");
    }
}

#[test]
fn n_at_least_d_is_unchanged() {
    let a = adapter();
    let c = codec(&a);
    for m in [11u64, 12, 200] {
        let lp = a.plan(shape(m), &c);
        assert!(lp.rows >= 1 && lp.lanes >= 1, "m = {m}");
        assert!(lp.expansion >= 1.0);
        let r = a.encode(
            &kv(usize::try_from(m).unwrap()),
            &c,
            &mut BuildCtx::new(Seed::from_u64(1)),
        );
        assert!(r.is_ok(), "m = {m}");
    }
}

/// #122: the matrix check counts the source cells (still held) and the matrix in `u32` words, two `u16` elements per
/// word. A ceiling of exactly that builds; one word less is refused as `whole rows matrix`.
#[test]
fn the_matrix_limit_is_exact_in_words() {
    let a = adapter();
    let c = codec(&a);
    let kv = kv(200);
    let inner_cells = ToyUnitPick::new(4, 32)
        .encode(&kv, &c, &mut BuildCtx::new(Seed::from_u64(1)))
        .unwrap()
        .db
        .into_parts()[0]
        .len();
    let build = |max: u64| {
        a.encode(
            &kv,
            &c,
            &mut BuildCtx::new(Seed::from_u64(1)).with_limits(Limits {
                max_buffer_words: max,
            }),
        )
    };
    let e = build(u64::MAX).unwrap();
    let w = u64::from(c.width());
    let matrix = u64::from(e.db.rows()) * u64::from(e.db.lanes()) * w;
    let need = (matrix + inner_cells * w).div_ceil(2);
    assert!(build(need).is_ok());
    let err = build(need - 1).err().expect("one word less is refused");
    assert!(
        matches!(
            err,
            Error::TooLarge {
                what: "whole rows matrix",
                ..
            }
        ),
        "{err:?}"
    );
}

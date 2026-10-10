//! `app:layouts` (appendix B, whole rows): the repetition of `WholeRows` and its slack (D46), on `Pla`.
//! The other half of the claim (BFF on the SimplePIR shape, `L^-2`) needs the BFF adapter, which is not a
//! dev-dependency of this crate; it is covered where `keyword-pir-bff` is available.
use keyword_pir_compose::{RowShape, WholeRows};
use keyword_pir_core::*;
use keyword_pir_pla::Pla;

fn codec(f: u32, vb: u32, kappa: u32) -> PayloadCodec {
    PayloadCodec::new(f, vb, PlainSpace::pow2(kappa).unwrap()).unwrap()
}

fn wr(eps: u32, shape: RowShape, slack: u32) -> WholeRows<Pla> {
    WholeRows::new(Pla::new(eps, 32).unwrap(), shape, slack).unwrap()
}

fn key(i: usize) -> Vec<u8> {
    format!("layout-{i}").into_bytes()
}

fn store(m: usize) -> VecKv {
    VecKv::new(
        4,
        (0..m)
            .map(|i| (key(i), (i as u32).to_le_bytes().to_vec()))
            .collect(),
    )
    .unwrap()
}

/// Lanes = stride + d - 1 + slack, with d = 2 eps + 3; each row holds cells [r * stride, r * stride + L).
#[test]
fn lanes_are_stride_plus_window_plus_slack() {
    let c = codec(32, 4, 9);
    let kv = store(2000);
    for (eps, slack) in [(1, 0), (4, 0), (4, 1), (4, 2), (8, 1)] {
        let a = wr(eps, RowShape::Kpir, slack);
        let d = 2 * eps + 3;
        let enc = a
            .encode(&kv, &c, &mut BuildCtx::new(Seed::from_u64(1)))
            .unwrap();
        let g = a.geometry(&enc.public);
        let (rows, stride) = a.layout(2000, d, c.width()).unwrap();
        assert_eq!((g.rows, g.lanes), (rows, stride + d - 1 + slack));
        assert!(stride >= d, "stride = max(ceil(N / rows), d)");
        assert_eq!((enc.db.rows(), enc.db.lanes()), (g.rows, g.lanes));
        // the plan agrees (A8) and the expansion is rows * L / m
        let p = a.plan(
            StoreShape {
                m: 2000,
                value_bytes: 4,
            },
            &c,
        );
        assert_eq!((p.rows, p.lanes), (g.rows, g.lanes));
        assert!((p.expansion - f64::from(g.rows) * f64::from(g.lanes) / 2000.0).abs() < 1e-12);
    }
}

/// Slack 1 is the baseline's repetition of eps + 1 cells above and eps + 2 below (2 eps + 3 per column).
/// A window needs only 2 eps + 2 repeats, so the last lane is dead: decode never reads it.
#[test]
fn the_slack_lane_is_never_read() {
    let c = codec(32, 4, 9);
    let kv = store(3000);
    let a = wr(4, RowShape::Kpir, 1);
    let enc = a
        .encode(&kv, &c, &mut BuildCtx::new(Seed::from_u64(2)))
        .unwrap();
    let w = c.width() as usize;
    let last = (enc.db.lanes() - 1) as usize;
    for i in 0..3000 {
        let k = key(i);
        let QueryVector::Unit(r) = a.locate(&enc.public, &k) else {
            panic!("WholeRows queries a unit vector");
        };
        let row = enc.db.row(r).unwrap();
        let want = Some((i as u32).to_le_bytes().to_vec());
        assert_eq!(a.decode(&enc.public, &k, row), want, "key {i}");
        let mut dead = row.to_vec();
        dead[last * w..(last + 1) * w].fill(0);
        assert_eq!(
            a.decode(&enc.public, &k, &dead),
            want,
            "key {i}: slack lane read"
        );
    }
}

/// `shape=tight` (slack 0, only the rows that are needed) is a few percent smaller than `shape=kpir`
/// at the KPIR-index operating point and has `L` one lane shorter.
#[test]
fn tight_is_a_few_percent_smaller_than_kpir() {
    let c = codec(64, 256, 9);
    let shape = StoreShape {
        m: 1_000_000,
        value_bytes: 256,
    };
    let k = wr(4, RowShape::Kpir, 1);
    let t = wr(4, RowShape::Tight, 0);
    let (pk, pt) = (k.plan(shape, &c), t.plan(shape, &c));
    assert_eq!(pk.lanes, pt.lanes + 1);
    assert!(pt.rows <= pk.rows);
    let saving = 1.0 - pt.expansion / pk.expansion;
    assert!((0.005..0.03).contains(&saving), "saving {saving}");
}

/// Every window lies in one row: a key's whole window of the inner adapter fits the lanes of the row
/// that the unit query selects.
#[test]
fn every_window_fits_its_row() {
    let c = codec(32, 4, 9);
    let kv = store(1500);
    for slack in [0, 1] {
        let a = wr(2, RowShape::Kpir, slack);
        let enc = a
            .encode(&kv, &c, &mut BuildCtx::new(Seed::from_u64(3)))
            .unwrap();
        let hit = (0..1500)
            .filter(|&i| {
                let k = key(i);
                let QueryVector::Unit(r) = a.locate(&enc.public, &k) else {
                    return false;
                };
                a.decode(&enc.public, &k, enc.db.row(r).unwrap()).is_some()
            })
            .count();
        assert_eq!(hit, 1500, "slack {slack}");
    }
}

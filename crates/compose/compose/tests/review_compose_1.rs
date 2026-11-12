//! Review round compose-1: consistency checks on a `Public` (#106, #113, #114), empty plan shapes for builds that
//! cannot happen (#107), pre-sized parts (#111) and overflow-free limit arithmetic (#265).
#![allow(clippy::err_expect)]
mod support;
use keyword_pir_compose::*;
use keyword_pir_core::lane::{LaneStructure, RhoPolicy};
use keyword_pir_core::*;
use keyword_pir_testkit::toys::*;
use keyword_pir_testkit::*;
use support::*;

fn codec8(a: &impl LinearAdapter) -> PayloadCodec {
    PayloadCodec::new(a.fingerprint_bits(), 16, PlainSpace::pow2(8).unwrap()).unwrap()
}

// ---- #106 -----------------------------------------------------------------------------------------------------

#[test]
fn onelane_checks_part_lens_against_the_inner_geometry() {
    let a = OneLane::new(Interleave::new(ToyBff::default()));
    let c = codec8(&a);
    let kv = store(120, "106");
    let e = a
        .encode(&kv, &c, &mut BuildCtx::new(Seed::from_u64(1)))
        .unwrap();
    let g = a.geometry(&e.public);
    let honest = a.locate(&e.public, &SyntheticKv::key(3));
    assert!(matches!(&honest, QueryVector::Sparse(v) if v.iter().all(|&(r, _)| r < g.rows)));
    let mut bad = e.public.clone();
    bad.part_lens[0] += 1;
    for i in 0..120 {
        let key = SyntheticKv::key(i);
        assert_eq!(a.locate(&bad, &key), QueryVector::Unit(u32::MAX), "key {i}");
        assert_eq!(
            a.decode(&bad, &key, &vec![0u16; g.cell_width as usize]),
            None
        );
    }
    // The PIR refuses the out-of-range row.
    let x = a.locate(&bad, &SyntheticKv::key(0));
    assert!(x.validate(g.rows, PlainSpace::pow2(8).unwrap()).is_err());
}

// ---- #113 -----------------------------------------------------------------------------------------------------

#[test]
fn client_init_rejects_a_pir_public_that_does_not_fit_the_adapter() {
    // Partite: instance 0 of a smaller store has fewer cells than the partition needs.
    let red = PartiteReduction::new(MockPir::new(8), Interleave::new(ToyBff::default()));
    let (_, s) = setup(&red, 300, 1);
    let (_, small) = setup(&red, 40, 1);
    assert!(red.client_init(&s.public).is_ok(), "control");
    let mut bad = s.public.clone();
    bad.pirs[0] = small.public.pirs[0].clone();
    assert_eq!(
        red.client_init(&bad).err().unwrap().kind(),
        ErrorKind::Mismatch
    );
    let mut bad = s.public.clone();
    bad.pirs.pop();
    assert!(red.client_init(&bad).is_err(), "d instances are required");

    // Homomorphic: the same.
    let red =
        HomomorphicReduction::new(MockPir::new(8), Interleave::new(ToyBff::default())).unwrap();
    let (_, s) = setup(&red, 300, 2);
    let (_, small) = setup(&red, 40, 2);
    assert!(red.client_init(&s.public).is_ok(), "control");
    let mut bad = s.public.clone();
    bad.pirs[1] = small.public.pirs[1].clone();
    assert!(red.client_init(&bad).is_err());

    // Generic: a PIR with fewer cells than the adapter array.
    let red = GenericReduction::new(MockPir::new(8), ToyBff::default());
    let (_, s) = setup(&red, 300, 3);
    let (_, small) = setup(&red, 40, 3);
    assert!(red.client_init(&s.public).is_ok(), "control");
    let mut bad = s.public.clone();
    bad.pir = small.public.pir.clone();
    assert!(red.client_init(&bad).is_err());

    // Linear: another matrix shape.
    let red = LinearReduction::new(MockPir::new(8), OneLane::new(ToyBff::default())).unwrap();
    let (_, s) = setup(&red, 300, 4);
    let (_, small) = setup(&red, 40, 4);
    assert!(red.client_init(&s.public).is_ok(), "control");
    let mut bad = s.public.clone();
    bad.pir = small.public.pir.clone();
    assert!(red.client_init(&bad).is_err());
}

#[test]
fn a_tampered_public_never_gives_a_keyword_dependent_query_failure() {
    // The acceptance of #113: either client_init refuses, or every key queries alike.
    let red = PartiteReduction::new(MockPir::new(8), Interleave::new(ToyBff::default()));
    let (_, mut s) = setup(&red, 300, 5);
    let (_, small) = setup(&red, 40, 5);
    s.public.pirs[0] = small.public.pirs[0].clone();
    let c = red.client_init(&s.public);
    if let Ok(mut c) = c {
        let oks = (0..200)
            .filter(|&i| {
                red.query(&s.public, &mut c, &SyntheticKv::key(i), &mut rng(9))
                    .is_ok()
            })
            .count();
        assert!(oks == 0 || oks == 200, "a mix of {oks} / 200");
    }
}

// ---- #114 and #265 ----------------------------------------------------------------------------------------------

#[test]
fn wholerows_layout_does_not_overflow_on_a_huge_cell_count() {
    for shape in [RowShape::Kpir, RowShape::Tight] {
        let a = WholeRows::new(ToyRibbon::default(), shape, 1).unwrap();
        // Rows or stride past u32: an error, not a panic.
        for n in [u64::MAX - 2, u64::MAX] {
            assert!(a.layout(n, 11, 1).is_err(), "{shape:?} {n}");
        }
        // 2^62 cells still fit (2^31 rows of stride 2^31) and the rows cover every window.
        let (rows, stride) = a.layout(1 << 62, 11, 1).unwrap();
        assert!(
            u64::from(rows) * u64::from(stride) + 1 > (1 << 62) - 11,
            "{shape:?}"
        );
    }
    // The decode path: a Public whose inner array claims 2^64 - 3 cells.
    let a = WholeRows::new(ToyRibbon::default(), RowShape::Kpir, 1).unwrap();
    let c = codec8(&a);
    let kv = store(200, "114");
    let e = a
        .encode(&kv, &c, &mut BuildCtx::new(Seed::from_u64(1)))
        .unwrap();
    let mut bytes = e.public.to_bytes();
    // `WholeRowsPublic`: stride, rows, slack (12 bytes), then the inner `RibbonPublic`: the codec (20 bytes: f, value
    // bytes, kappa and the width), the seed (32) and `rho` (8): overwrite rho.
    let at = bytes.len() - 8;
    bytes[at..].copy_from_slice(&(u64::MAX - 2).to_le_bytes());
    let bad = WholeRowsPublic::<<ToyRibbon as Adapter>::Public>::from_bytes(&bytes).unwrap();
    let g = a.geometry(&bad);
    let y = vec![0u16; (g.lanes * g.cell_width) as usize];
    assert_eq!(a.decode(&bad, &SyntheticKv::key(1), &y), None);
}

#[test]
fn wholerows_explicit_rows_beyond_the_limit_are_too_large_not_a_panic() {
    let a = WholeRows::new(
        ToyRibbon::default(),
        RowShape::Explicit {
            rows: u32::MAX,
            stride: u32::MAX - 100,
        },
        0,
    )
    .unwrap();
    let c = codec8(&a);
    let kv = store(200, "265");
    let e = a
        .encode(&kv, &c, &mut BuildCtx::new(Seed::from_u64(1)))
        .err()
        .unwrap();
    assert_eq!(e.kind(), ErrorKind::TooLarge, "{e:?}");
}

// ---- #107 -----------------------------------------------------------------------------------------------------

/// A windowed adapter whose plan has no usable window: the `S < d` case (`interleave(pla)` at a tiny `m`).
#[derive(Clone, Debug)]
struct NoWindow(ToyRibbon);

impl Adapter for NoWindow {
    type Public = <ToyRibbon as Adapter>::Public;
    type Private = <ToyRibbon as Adapter>::Private;
    fn name(&self) -> String {
        "no-window".into()
    }
    fn probes(&self) -> usize {
        self.0.probes()
    }
    fn fingerprint_bits(&self) -> u32 {
        self.0.fingerprint_bits()
    }
    fn cell_width(&self, codec: &PayloadCodec) -> u32 {
        self.0.cell_width(codec)
    }
    fn encode(
        &self,
        kv: &dyn KvSource,
        codec: &PayloadCodec,
        ctx: &mut BuildCtx,
    ) -> Result<Encoded<Self>> {
        let e = self.0.encode(kv, codec, ctx)?;
        Ok(Encoded {
            db: e.db,
            public: e.public,
            private: e.private,
            report: e.report,
        })
    }
    fn codec(&self, pp: &Self::Public) -> PayloadCodec {
        self.0.codec(pp)
    }
    fn geometry(&self, pp: &Self::Public) -> Geometry {
        self.0.geometry(pp)
    }
    fn locate(&self, pp: &Self::Public, key: &[u8], out: &mut Vec<Probe>) {
        self.0.locate(pp, key, out)
    }
    fn decode(&self, pp: &Self::Public, key: &[u8], cells: &[&[u16]]) -> Option<Vec<u8>> {
        self.0.decode(pp, key, cells)
    }
    fn bounds(&self, pp: &Self::Public) -> AdapterBounds {
        self.0.bounds(pp)
    }
    fn plan(&self, shape: StoreShape, codec: &PayloadCodec) -> AdapterPlan {
        let mut p = self.0.plan(shape, codec);
        p.window = None;
        p
    }
}

impl Windowed for NoWindow {
    fn window(&self, pp: &Self::Public) -> Window {
        self.0.window(pp)
    }
}

#[test]
fn unbuildable_configurations_plan_an_empty_shape() {
    let codec = PayloadCodec::new(64, 16, PlainSpace::pow2(8).unwrap()).unwrap();
    // Interleave over a plan without a window: d empty parts, which every PIR refuses.
    let a = Interleave::new(NoWindow(ToyRibbon::default()));
    let p = a.plan(
        StoreShape {
            m: 100,
            value_bytes: 16,
        },
        &codec,
    );
    assert!(
        p.d > 1 && p.parts.len() == p.d as usize && p.parts.iter().all(|&l| l == 0),
        "{p:?}"
    );
    let red = PartiteReduction::new(MockPir::new(8), a);
    assert!(
        red.plan(&StoreShape {
            m: 100,
            value_bytes: 16
        })
        .is_err()
    );
    // OneLane with N >= 2^32: the inner plan at a huge m.
    let one = OneLane::new(ToyBff::default());
    let p = one.plan(
        StoreShape {
            m: 1 << 34,
            value_bytes: 16,
        },
        &codec,
    );
    assert_eq!((p.rows, p.lanes), (0, 0), "N >= 2^32 is not buildable");
    let p = one.plan(
        StoreShape {
            m: 1000,
            value_bytes: 16,
        },
        &codec,
    );
    assert!(p.rows > 0 && p.lanes == 1);
}

#[test]
fn lane_placement_rejects_parameters_the_fit_would_reject() {
    let s = ToyRibbonLane::new;
    let any = |rho| LanePlacement::any_lane(s(), 2, 0, rho);
    for fill in [0.0, -1.0, 1.5, f64::NAN] {
        assert_eq!(
            any(RhoPolicy::FitSquare { fill }).err().map(|e| e.kind()),
            Some(ErrorKind::InvalidParams),
            "fill {fill}"
        );
    }
    let t = |load, step| RhoPolicy::TargetLoadNoBump {
        load,
        step,
        max_retries: 3,
    };
    for (load, step) in [
        (0.0, 0.1),
        (1.5, 0.1),
        (0.9, 0.0),
        (0.9, f64::INFINITY),
        (0.9, f64::NAN),
    ] {
        assert!(
            LanePlacement::any_lane(s(), 2, 1, t(load, step)).is_err(),
            "{load} {step}"
        );
    }
    assert!(any(RhoPolicy::Explicit(0)).is_err());
    assert!(any(RhoPolicy::Explicit(s().min_rows() - 1)).is_err());
    assert!(any(RhoPolicy::Explicit(s().min_rows())).is_ok());
    assert!(any(RhoPolicy::FitSquare { fill: 1.0 }).is_ok());
}

#[test]
fn lane_plan_uses_the_configured_fill() {
    let shape = StoreShape {
        m: 100_000,
        value_bytes: 16,
    };
    let plan = |fill| {
        let a = LanePlacement::any_lane(
            ToyRibbonLane::new().with_beta(32),
            4,
            0,
            RhoPolicy::FitSquare { fill },
        )
        .unwrap();
        let c = PayloadCodec::new(64, 16, PlainSpace::pow2(8).unwrap()).unwrap();
        a.plan(shape, &c)
    };
    let (hi, lo) = (plan(0.99), plan(0.8));
    // A lower fill needs more lanes, per the fit's own target.
    assert!(lo.lanes * lo.rows > hi.lanes * hi.rows, "{lo:?} {hi:?}");
    let c = PayloadCodec::new(64, 16, PlainSpace::pow2(8).unwrap()).unwrap();
    let l_star = |fill: f64| ((100_000f64 / (fill * f64::from(c.width()))).sqrt().round()) as u32;
    assert!(
        lo.lanes >= l_star(0.8) - 1,
        "{} vs L* {}",
        lo.lanes,
        l_star(0.8)
    );
}

// ---- #111 -----------------------------------------------------------------------------------------------------

#[test]
fn scatter_presizes_every_part() {
    let m = InterleaveMap::new(11, 3, 4).unwrap();
    let w = 5u32;
    let data: Vec<u16> = (0..(m.cells() * u64::from(w)))
        .map(|i| (i % 200) as u16)
        .collect();
    let src = CellArray::new(PlainSpace::pow2(8).unwrap(), w, data.clone()).unwrap();
    let parts = m.scatter(src).unwrap();
    for (j, p) in parts.into_iter().enumerate() {
        assert_eq!(p.len(), m.part_len(j as u32));
        let v = p.into_data();
        assert_eq!(
            v.capacity(),
            v.len(),
            "part {j} was not reallocated while it grew"
        );
    }
    // The contents are the segments `b mod d`.
    let src = CellArray::new(PlainSpace::pow2(8).unwrap(), w, data.clone()).unwrap();
    let parts = m.scatter(src).unwrap();
    let seg = 3 * w as usize;
    let want0: Vec<u16> = data.chunks(seg).step_by(4).flatten().copied().collect();
    assert_eq!(parts[0].as_slice(), &want0[..]);
}

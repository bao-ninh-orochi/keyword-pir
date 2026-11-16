//! Stub adapters, lane structure and keyword PIR: every adapter-family trait is implementable from outside the
//! crate, and the placer and fit utilities run against a toy structure.
#![allow(clippy::unit_arg)] // `Private = ()`: the stubs pass the unit value on purpose
use keyword_pir_core::lane::*;
use keyword_pir_core::rand_core::{CryptoRng, SeedableRng};
use keyword_pir_core::*;
use rand_chacha::ChaCha20Rng;
use std::any::Any;

fn sp(k: u32) -> PlainSpace {
    PlainSpace::pow2(k).unwrap()
}

// ---------------- an adapter that implements every capability trait ----------------

struct Direct;

#[derive(Clone, Debug, PartialEq)]
struct DirectPublic {
    codec: PayloadCodec,
    m: u64,
}
wire_struct!(DirectPublic { codec, m });

fn index_of(key: &[u8]) -> u64 {
    key.try_into().map(u64::from_le_bytes).unwrap_or(u64::MAX)
}

impl Adapter for Direct {
    type Public = DirectPublic;
    type Private = ();
    fn name(&self) -> String {
        "direct".into()
    }
    fn probes(&self) -> usize {
        1
    }
    fn fingerprint_bits(&self) -> u32 {
        16
    }
    fn cell_width(&self, codec: &PayloadCodec) -> u32 {
        codec.width()
    }
    fn encode(
        &self,
        kv: &dyn KvSource,
        codec: &PayloadCodec,
        ctx: &mut BuildCtx,
    ) -> Result<Encoded<Self>> {
        let m = kv.len() as u64;
        let w = codec.width() as usize;
        let mut data = vec![0u16; kv.len() * w];
        ctx.phase("place", || -> Result<()> {
            let (mut key, mut val) = (Vec::new(), vec![0u8; kv.value_len()]);
            for i in 0..kv.len() {
                kv.key_into(i, &mut key)?;
                kv.value_into(i, &mut val)?;
                let pos = usize::try_from(index_of(&key)).map_err(|_| Error::invalid("key"))?;
                let cell = data
                    .get_mut(pos * w..(pos + 1) * w)
                    .ok_or(Error::invalid("key out of range"))?;
                codec.encode(index_of(&key), &val, cell)?;
            }
            Ok(())
        })?;
        let db = RelaxedDb::single(CellArray::new(codec.space(), codec.width(), data)?);
        Ok(Encoded {
            db,
            public: DirectPublic { codec: *codec, m },
            private: (),
            report: EncodeReport::default(),
        })
    }
    fn codec(&self, pp: &DirectPublic) -> PayloadCodec {
        pp.codec
    }
    fn geometry(&self, pp: &DirectPublic) -> Geometry {
        Geometry {
            part_lens: vec![pp.m],
            cell_width: pp.codec.width(),
        }
    }
    fn locate(&self, _pp: &DirectPublic, key: &[u8], out: &mut Vec<Probe>) {
        out.clear();
        out.push(Probe {
            part: 0,
            pos: index_of(key),
        });
    }
    fn decode(&self, pp: &DirectPublic, key: &[u8], cells: &[&[u16]]) -> Option<Vec<u8>> {
        sum_decode(self, pp, key, cells)
    }
    fn bounds(&self, _pp: &DirectPublic) -> AdapterBounds {
        AdapterBounds {
            log2_delta: Log2Prob::ZERO,
            log2_xi: Log2Prob::new(-16.0).unwrap(),
            basis: Basis::Derived,
        }
    }
    fn plan(&self, shape: StoreShape, codec: &PayloadCodec) -> AdapterPlan {
        AdapterPlan {
            d: 1,
            parts: vec![shape.m],
            cell_width: codec.width(),
            expansion: 1.0,
            bounds: AdapterBounds {
                log2_delta: Log2Prob::ZERO,
                log2_xi: Log2Prob::new(-16.0).unwrap(),
                basis: Basis::Derived,
            },
            seed_bytes: 24,
            map_bytes: 0,
            aux_bytes: 0,
            basis: PlanBasis::Model,
            window: None,
        }
    }
}
impl Partite for Direct {}
impl Windowed for Direct {
    fn window(&self, pp: &DirectPublic) -> Window {
        Window {
            segments: pp.m,
            tau: 1,
            d: 1,
        }
    }
}
impl UnitWindowed for Direct {}
impl PickDecode for Direct {
    fn candidate_slots(&self, _pp: &DirectPublic) -> usize {
        1
    }
}
impl SumDecode for Direct {
    fn coefficients(&self, _pp: &DirectPublic, _key: &[u8], out: &mut [u16]) {
        out.fill(1);
    }
    fn check(&self, pp: &DirectPublic, key: &[u8], merged: &[u16]) -> Option<Vec<u8>> {
        let fp = pp.codec.fingerprint(merged);
        (fp == index_of(key) & 0xFFFF).then(|| {
            let mut v = vec![0u8; pp.codec.value_bytes() as usize];
            pp.codec.value_into(merged, &mut v);
            v
        })
    }
}
impl Mergeable for Direct {}

fn needs_all<
    A: Adapter + Partite + Windowed + UnitWindowed + PickDecode + SumDecode + Mergeable,
>() {
}

#[test]
fn adapter_stub_encodes_locates_and_decodes() {
    needs_all::<Direct>();
    let kv = VecKv::new(
        4,
        (0..6u64)
            .rev()
            .map(|i| (i.to_le_bytes().to_vec(), vec![i as u8; 4]))
            .collect(),
    )
    .unwrap();
    let codec = PayloadCodec::new(Direct.fingerprint_bits(), 4, sp(9)).unwrap();
    let mut ctx = BuildCtx::new(Seed::from_u64(0));
    let enc = Direct.encode(&kv, &codec, &mut ctx).unwrap();
    assert_eq!(ctx.phases()[0].name, "place");
    let geo = Direct.geometry(&enc.public);
    assert_eq!(
        (
            geo.total_cells(),
            Direct.part_len(&enc.public, 0),
            Direct.part_len(&enc.public, 3)
        ),
        (6, 6, 0)
    );
    assert_eq!(
        DirectPublic::from_bytes(&enc.public.to_bytes()).unwrap(),
        enc.public
    );
    assert_eq!(enc.public.payload_len(), 16 + 8);
    let mut probes = Vec::new();
    for i in 0..6u64 {
        let key = i.to_le_bytes();
        Direct.locate(&enc.public, &key, &mut probes);
        assert_eq!(probes.len(), Direct.probes());
        assert_eq!(geo.flat_index(&probes[0]), Some(i));
        let cell = enc.db.cell(&probes[0]).unwrap();
        assert_eq!(
            Direct.decode(&enc.public, &key, &[cell]),
            Some(vec![i as u8; 4])
        );
        let mut merged = vec![0u16; cell.len()];
        Direct.merge(&enc.public, &[cell], &mut merged);
        assert_eq!(merged, cell);
    }
    assert_eq!(
        Direct.decode(
            &enc.public,
            &9u64.to_le_bytes(),
            &[enc.db.parts()[0].cell(0).unwrap()]
        ),
        None
    );
    assert!(!Direct.slot_aligned());
    // Public and Private are 'static + Send + Sync (boxing control, generic over the associated types)
    fn boxed<A: Adapter>(p: A::Public, q: A::Private) -> Vec<Box<dyn Any + Send + Sync>> {
        vec![Box::new(p), Box::new(q)]
    }
    assert_eq!(boxed::<Direct>(enc.public, enc.private).len(), 2);
}

/// `sum_decode` and the default `merge` check lengths instead of using a partial sum.
#[test]
fn sum_decode_and_merge_check_lengths() {
    let kv = VecKv::new(4, vec![(0u64.to_le_bytes().to_vec(), vec![7; 4])]).unwrap();
    let codec = PayloadCodec::new(Direct.fingerprint_bits(), 4, sp(9)).unwrap();
    let mut ctx = BuildCtx::new(Seed::from_u64(0));
    let enc = Direct.encode(&kv, &codec, &mut ctx).unwrap();
    let key = 0u64.to_le_bytes();
    let cell = enc.db.cell(&Probe { part: 0, pos: 0 }).unwrap();
    // control: one cell for one probe decodes
    assert_eq!(
        sum_decode(&Direct, &enc.public, &key, &[cell]),
        Some(vec![7; 4])
    );
    // no cells and too many cells (probes() == 1) are bottom
    assert_eq!(sum_decode(&Direct, &enc.public, &key, &[]), None);
    assert_eq!(sum_decode(&Direct, &enc.public, &key, &[cell, cell]), None);
    // the default merge: several cells whose sum wraps mod p = 512
    let (a, b, c) = ([300u16, 500, 0], [300u16, 100, 511], [0u16, 0, 1]);
    let mut out = [9u16; 3];
    Direct.merge(&enc.public, &[&a, &b, &c], &mut out);
    assert_eq!(out, [(300 + 300) % 512, (500 + 100) % 512, 0]);
    // a cell of the wrong length zeroes the output instead of leaving a partial sum
    let mut out = [9u16; 3];
    Direct.merge(&enc.public, &[&a, &b[..2]], &mut out);
    assert_eq!(out, [0, 0, 0]);
    Direct.merge(&enc.public, &[], &mut out);
    assert_eq!(out, [0, 0, 0]);
}

// ---------------- a linear adapter ----------------

struct DirectLinear {
    lanes: u32,
}

impl LinearAdapter for DirectLinear {
    type Public = (PayloadCodec, (u32, u32));
    type Private = Vec<u32>;
    fn name(&self) -> String {
        "direct-linear".into()
    }
    fn fingerprint_bits(&self) -> u32 {
        16
    }
    fn cell_width(&self, codec: &PayloadCodec) -> u32 {
        codec.width()
    }
    fn encode(
        &self,
        kv: &dyn KvSource,
        codec: &PayloadCodec,
        ctx: &mut BuildCtx,
    ) -> Result<LinearEncoded<Self>> {
        let enc = Direct.encode(kv, codec, ctx)?;
        let rows = u32::try_from(enc.db.total_cells().div_ceil(u64::from(self.lanes))).unwrap();
        let m = enc.db.flatten()?.into_matrix(self.lanes)?;
        Ok(LinearEncoded {
            db: m,
            public: (*codec, (rows, self.lanes)),
            private: vec![],
            report: EncodeReport::default(),
        })
    }
    fn codec(&self, pp: &Self::Public) -> PayloadCodec {
        pp.0
    }
    fn geometry(&self, pp: &Self::Public) -> LinearGeometry {
        LinearGeometry {
            rows: pp.1.0,
            lanes: pp.1.1,
            cell_width: pp.0.width(),
        }
    }
    fn locate(&self, pp: &Self::Public, key: &[u8]) -> QueryVector {
        QueryVector::Unit(u32::try_from(index_of(key) / u64::from(pp.1.1)).unwrap_or(u32::MAX))
    }
    fn decode(&self, pp: &Self::Public, key: &[u8], y: &[u16]) -> Option<Vec<u8>> {
        let (w, lane) = (
            pp.0.width() as usize,
            (index_of(key) % u64::from(pp.1.1)) as usize,
        );
        let cell = y.get(lane * w..(lane + 1) * w)?;
        (pp.0.fingerprint(cell) == index_of(key) & 0xFFFF).then(|| {
            let mut v = vec![0u8; pp.0.value_bytes() as usize];
            pp.0.value_into(cell, &mut v);
            v
        })
    }
    fn bounds(&self, _pp: &Self::Public) -> AdapterBounds {
        AdapterBounds {
            log2_delta: Log2Prob::ZERO,
            log2_xi: Log2Prob::ZERO,
            basis: Basis::Empirical,
        }
    }
    fn plan(&self, shape: StoreShape, codec: &PayloadCodec) -> LinearPlan {
        LinearPlan {
            rows: u32::try_from(shape.m.div_ceil(u64::from(self.lanes))).unwrap_or(u32::MAX),
            lanes: self.lanes,
            cell_width: codec.width(),
            expansion: 1.0,
            bounds: self.bounds(&(*codec, (0, 0))),
            seed_bytes: 0,
            map_bytes: 0,
            aux_bytes: 0,
            basis: PlanBasis::Model,
        }
    }
}

#[test]
fn linear_adapter_stub_matches_the_core_layout_convention() {
    let kv = VecKv::new(
        2,
        (0..7u64)
            .map(|i| (i.to_le_bytes().to_vec(), vec![i as u8; 2]))
            .collect(),
    )
    .unwrap();
    let codec = PayloadCodec::new(16, 2, sp(8)).unwrap();
    let a = DirectLinear { lanes: 3 };
    let enc = a
        .encode(&kv, &codec, &mut BuildCtx::new(Seed::from_u64(0)))
        .unwrap();
    let g = a.geometry(&enc.public);
    assert_eq!((g.rows, g.lanes), (3, 3));
    for i in 0..7u64 {
        let key = i.to_le_bytes();
        let QueryVector::Unit(r) = a.locate(&enc.public, &key) else {
            panic!("unit expected")
        };
        let row = enc.db.row(r).unwrap();
        assert_eq!(a.decode(&enc.public, &key, row), Some(vec![i as u8; 2]));
    }
    assert!(
        a.plan(
            StoreShape {
                m: 7,
                value_bytes: 2
            },
            &codec
        )
        .rows
            == 3
    );
}

// ---------------- a toy lane structure, the placer and the fit utilities ----------------

struct Toy;

struct ToyLane {
    used: Vec<bool>,
    n: u32,
}

impl LaneStructure for Toy {
    type Public = ();
    type Item = u32; // the row a key needs
    type Lane = ToyLane;
    fn name(&self) -> String {
        "toy".into()
    }
    fn derive_public(&self, _seed: &Seed) {}
    fn min_rows(&self) -> u32 {
        2
    }
    fn item(&self, _pp: &(), rho: u32, key: &[u8]) -> u32 {
        u32::try_from(index_of(key) % u64::from(rho)).unwrap()
    }
    fn query_of(&self, item: &u32) -> QueryVector {
        QueryVector::Unit(*item)
    }
    fn lane_hash(&self, _pp: &(), key: &[u8], lanes: u32) -> u32 {
        u32::try_from(index_of(key) % u64::from(lanes)).unwrap()
    }
    fn new_lane(&self, rho: u32) -> Result<ToyLane> {
        Ok(ToyLane {
            used: vec![false; rho as usize],
            n: 0,
        })
    }
    fn try_insert(&self, lane: &mut ToyLane, item: &u32, _id: u32) -> Insertion {
        if lane.used[*item as usize] {
            return Insertion::Rejected { steps: 1 };
        }
        lane.used[*item as usize] = true;
        lane.n += 1;
        Insertion::Accepted { steps: 1 }
    }
    fn is_full(&self, lane: &ToyLane) -> bool {
        lane.n as usize == lane.used.len()
    }
    fn solve(
        &self,
        _pp: &(),
        rho: u32,
        _items: &[u32],
        recs: &dyn LaneRecords,
        _seed: &Seed,
    ) -> Result<Vec<u16>> {
        Ok(vec![0; rho as usize * recs.record_cells() as usize])
    }
}

#[test]
fn placer_any_lane_hash_lane_and_single() {
    let rho = 4u32;
    let items: Vec<u32> = (0..10u32).map(|i| i % rho).collect();
    // AnyLane: every item is placed, lanes hold at most rho items, ids are unique
    let mut p = Placer::new(&Toy, PlacementPolicy::AnyLane { eta: 2, l0: 1 }, rho, 64).unwrap();
    for (id, it) in items.iter().enumerate() {
        assert!(matches!(
            p.offer(&Toy, it, id as u32, 0).unwrap(),
            Offer::Placed { .. }
        ));
    }
    assert_eq!(p.stats().placed, 10);
    let n_lanes = p.lane_count();
    let pl = p.finish();
    assert_eq!(pl.lanes.len() as u32, n_lanes);
    assert!(pl.lanes.iter().all(|l| l.len() <= rho as usize));
    let mut all: Vec<u32> = pl.lanes.iter().flatten().copied().collect();
    all.sort_unstable();
    assert_eq!(all, (0..10).collect::<Vec<_>>());
    // Single: the second item with the same row is unplaced; the lane is unchanged
    let mut s = Placer::new(&Toy, PlacementPolicy::Single, rho, 1).unwrap();
    assert!(matches!(
        s.offer(&Toy, &1, 0, 0).unwrap(),
        Offer::Placed { lane: 0, .. }
    ));
    assert!(matches!(
        s.offer(&Toy, &1, 1, 0).unwrap(),
        Offer::Unplaced { .. }
    ));
    assert_eq!((s.stats().placed, s.stats().unplaced), (1, 1));
    // HashLane: one attempt at the public lane (a value >= lanes is an error)
    let mut h = Placer::new(&Toy, PlacementPolicy::HashLane { lanes: 2 }, rho, 8).unwrap();
    assert!(matches!(
        h.offer(&Toy, &0, 0, 1).unwrap(),
        Offer::Placed { lane: 1, .. }
    ));
    assert!(matches!(
        h.offer(&Toy, &0, 1, 1).unwrap(),
        Offer::Unplaced { walks: 1, .. }
    ));
    // errors: rho below beta, more lanes than allowed
    assert!(Placer::new(&Toy, PlacementPolicy::Single, 1, 8).is_err());
    assert!(Placer::new(&Toy, PlacementPolicy::HashLane { lanes: 9 }, rho, 8).is_err());
    assert!(h.offer(&Toy, &0, 2, 2).is_err());
}

#[test]
fn fit_utilities() {
    // lanes_used(rho) = ceil(m / rho); m = 10_000 -> L* = 100 -> smallest rho is 100
    let m = 10_000u64;
    let r = fit_square::<Error>(m, 1, 1.0, 3, |rho| {
        Ok(u32::try_from(m.div_ceil(u64::from(rho))).unwrap())
    })
    .unwrap();
    assert_eq!(
        (r.target_lanes, r.chosen.rho, r.chosen.lanes_used),
        (100, 100, 100)
    );
    assert!(r.candidates.len() > 2);
    // starting from beta already feasible
    let r = fit_square::<Error>(4, 1, 1.0, 2, |_| Ok(1)).unwrap();
    assert_eq!(r.chosen.rho, 2);
    // never feasible
    let e = fit_square::<Error>(100, 1, 1.0, 2, |_| Ok(1000)).unwrap_err();
    assert!(matches!(e, FitError::NoFeasibleRho { .. }));
    assert_eq!(Error::from(e).kind(), ErrorKind::Build);
    assert!(matches!(
        fit_square::<Error>(0, 1, 1.0, 2, |_| Ok(1)),
        Err(FitError::InvalidInput { .. })
    ));
    // oracle errors propagate
    let e = fit_square(10, 1, 1.0, 2, |_| {
        Err::<u32, _>(Error::unsupported("oracle"))
    })
    .unwrap_err();
    assert_eq!(Error::from(e).kind(), ErrorKind::Unsupported);

    let r = target_load_no_bump::<Error>(1000, 10, 0.9, 0.05, 20, 2, |rho| {
        Ok((1000.0 / (f64::from(rho) * 0.8)).ceil() as u32)
    })
    .unwrap();
    assert!(r.chosen.lanes_used <= 10 && r.candidates.len() > 1);
    assert_eq!(r.target_lanes, 10);
    let e = target_load_no_bump::<Error>(1000, 1, 0.9, 0.01, 2, 2, |_| Ok(5)).unwrap_err();
    assert!(matches!(e, FitError::NoFeasibleRho { .. }));
}

// ---------------- a plaintext KeywordPir ----------------

struct PlainKeyword;

impl KeywordPir for PlainKeyword {
    type Public = ();
    type ClientPriv = ();
    type ServerDb = VecKv;
    type Query = Vec<u8>;
    type QueryState = ();
    type Answer = Vec<u8>; // flag byte, then the value

    fn name(&self) -> String {
        "plain-keyword".into()
    }
    fn kind(&self) -> ConstructionKind {
        ConstructionKind::Generic
    }
    fn plan(&self, _store: &StoreShape) -> Result<KeywordPlan> {
        Err(Error::unsupported("plan"))
    }
    fn setup<R: CryptoRng + ?Sized>(
        &self,
        kv: &dyn KvSource,
        ctx: &mut BuildCtx,
        _rng: &mut R,
    ) -> Result<KeywordSetup<Self>> {
        let (mut k, mut v) = (Vec::new(), vec![0u8; kv.value_len()]);
        let mut pairs = Vec::new();
        for i in 0..kv.len() {
            kv.key_into(i, &mut k)?;
            kv.value_into(i, &mut v)?;
            pairs.push((k.clone(), v.clone()));
        }
        let server = VecKv::new(kv.value_len(), pairs)?;
        let report = SetupReport::new(ctx.take_phases(), EncodeReport::default());
        Ok(KeywordSetup {
            public: (),
            client: (),
            server,
            report,
        })
    }
    fn query<R: CryptoRng + ?Sized>(
        &self,
        _pp: &(),
        _c: &mut (),
        key: &[u8],
        _rng: &mut R,
    ) -> Result<(Vec<u8>, ())> {
        Ok((key.to_vec(), ()))
    }
    fn answer(&self, _pp: &(), db: &VecKv, q: &Vec<u8>) -> Result<Vec<u8>> {
        Ok(db
            .get(q)
            .map_or_else(|| vec![0], |v| [&[1][..], v].concat()))
    }
    fn recover(&self, _pp: &(), _c: &mut (), _st: (), a: &Vec<u8>) -> Result<Option<Vec<u8>>> {
        Ok(match a.split_first() {
            Some((1, v)) => Some(v.to_vec()),
            _ => None,
        })
    }
    fn bounds(&self, _pp: &()) -> Result<Bounds> {
        Err(Error::unsupported("bounds"))
    }
    fn cost(&self, _pp: &()) -> Result<CostReport> {
        Err(Error::unsupported("cost"))
    }
}

#[test]
fn keyword_pir_is_implementable() {
    let kv = VecKv::new(2, vec![(b"a".to_vec(), vec![1, 2])]).unwrap();
    let k = PlainKeyword;
    let mut rng = ChaCha20Rng::seed_from_u64(0);
    let KeywordSetup {
        public,
        mut client,
        server,
        report,
    } = k
        .setup(&kv, &mut BuildCtx::new(Seed::from_u64(0)), &mut rng)
        .unwrap();
    assert!(report.phases.is_empty());
    for (key, want) in [(&b"a"[..], Some(vec![1, 2])), (&b"zz"[..], None)] {
        let (q, st) = k.query(&public, &mut client, key, &mut rng).unwrap();
        let a = k.answer(&public, &server, &q).unwrap();
        assert_eq!(k.recover(&public, &mut client, st, &a).unwrap(), want);
    }
    assert_eq!(k.kind(), ConstructionKind::Generic);
    assert_eq!(
        k.plan(&StoreShape {
            m: 1,
            value_bytes: 2
        })
        .unwrap_err()
        .kind(),
        ErrorKind::Unsupported
    );
}

//! Spike (a), D63: can `LinearAdapter` and `LaneStructure` be erased?
//!
//! OUTCOME: YES, both. `DynLinearAdapter` and `DynLaneStructure` implement the typed traits again and behave
//! exactly like the typed originals: same encoded matrix, same public bytes, same query vectors, same decode, and
//! (for the lane structure) the same `Placer` run and the same `solve` output. What was needed:
//! `Item: Clone` -> `DynItem` with `clone_box` (and `solve` clones the items into a typed `Vec`, because a
//! contiguous `&[S::Item]` cannot be rebuilt from boxes); `Lane` -> `Box<dyn Any + Send>` reborrowed with
//! `&mut **b`; the `QueryVector` return is owned, so it crosses unchanged; neither trait has an RNG argument, so no
//! `&mut dyn CryptoRng` is involved.
mod common;
use common::*;
use keyword_pir_core::lane::*;
use keyword_pir_core::*;
use keyword_pir_erased::{DynAdapterAny, DynLaneStructure, DynLinearAdapter};

#[test]
fn erased_linear_adapter_equals_typed() {
    let kv = kv(7);
    let codec = PayloadCodec::new(16, 2, sp(8)).unwrap();
    let typed = DirectLinear { lanes: 3 };
    let erased = DynLinearAdapter::new(DirectLinear { lanes: 3 });

    let t = typed
        .encode(&kv, &codec, &mut BuildCtx::new(Seed::from_u64(0)))
        .unwrap();
    let e = erased
        .encode(&kv, &codec, &mut BuildCtx::new(Seed::from_u64(0)))
        .unwrap();
    assert_eq!(t.db, e.db);
    assert_eq!(e.public.inner_bytes(), t.public.to_bytes());
    assert_eq!(
        Wire::payload_len(&e.public),
        Wire::payload_len(&t.public),
        "same paper payload"
    );
    assert_eq!(e.public.encoded_len(), t.public.encoded_len() + 16);

    assert_eq!(typed.name(), erased.name());
    assert_eq!(typed.cell_width(&codec), erased.cell_width(&codec));
    let (gt, ge) = (typed.geometry(&t.public), erased.geometry(&e.public));
    assert_eq!(
        (gt.rows, gt.lanes, gt.cell_width),
        (ge.rows, ge.lanes, ge.cell_width)
    );
    assert_eq!(typed.codec(&t.public), erased.codec(&e.public));
    for i in 0..7u64 {
        let key = i.to_le_bytes();
        let (qt, qe) = (
            typed.locate(&t.public, &key),
            erased.locate(&e.public, &key),
        );
        assert_eq!(qt, qe);
        let QueryVector::Unit(r) = qe else {
            panic!("unit")
        };
        let y = e.db.row(r).unwrap();
        assert_eq!(
            typed.decode(&t.public, &key, y),
            erased.decode(&e.public, &key, y)
        );
        assert_eq!(
            erased.decode(&e.public, &key, y),
            Some(vec![u8::try_from(i % 31).unwrap(); 2])
        );
    }
    let shape = StoreShape {
        m: 7,
        value_bytes: 2,
    };
    assert_eq!(typed.plan(shape, &codec), erased.plan(shape, &codec));
    assert_eq!(typed.bounds(&t.public), erased.bounds(&e.public));

    // bind a transported public once; a corrupt or empty one is rejected, nothing panics
    let bound = erased.bind_public(&e.public.inner_bytes()).unwrap();
    assert_eq!(erased.geometry(&bound).rows, 3);
    assert!(erased.bind_public(&[]).is_err());
    let raw = DynPublic::decode(&mut e.public.to_bytes().as_slice()).unwrap();
    assert!(!raw.is_bound());
    // degraded, not a panic: an unbound public gives an empty vector that the PIR rejects (law N4)
    assert_eq!(
        erased.locate(&raw, &0u64.to_le_bytes()),
        QueryVector::Dense(vec![])
    );
    assert_eq!(erased.decode(&raw, &0u64.to_le_bytes(), &[0; 6]), None);
}

use keyword_pir_erased::DynPublic;

#[test]
fn erased_lane_structure_equals_typed_through_the_placer() {
    let rho = 4u32;
    let typed = Toy;
    let erased = DynLaneStructure::new(Toy);
    let seed = Seed::from_u64(3);
    let (pt, pe) = (typed.derive_public(&seed), erased.derive_public(&seed));
    assert_eq!(pe.inner_bytes(), pt.to_bytes());
    assert_eq!(typed.min_rows(), erased.min_rows());
    assert_eq!(typed.name(), erased.name());

    let keys: Vec<[u8; 8]> = (0..10u64).map(|i| i.to_le_bytes()).collect();
    for k in &keys {
        assert_eq!(typed.lane_hash(&pt, k, 3), erased.lane_hash(&pe, k, 3));
    }
    let items_t: Vec<u32> = keys.iter().map(|k| typed.item(&pt, rho, k)).collect();
    let items_e: Vec<DynItem> = keys.iter().map(|k| erased.item(&pe, rho, k)).collect();
    for (a, b) in items_t.iter().zip(&items_e) {
        assert_eq!(typed.query_of(a), erased.query_of(b));
        assert!(!b.is_invalid());
    }
    // Item: Clone survives erasure
    assert_eq!(
        erased.query_of(&items_e[3].clone()),
        typed.query_of(&items_t[3])
    );

    for policy in [
        PlacementPolicy::AnyLane { eta: 2, l0: 1 },
        PlacementPolicy::HashLane { lanes: 3 },
        PlacementPolicy::FirstFit { cap: None },
    ] {
        let mut a = Placer::new(&typed, policy, rho, 64).unwrap();
        let mut b = Placer::new(&erased, policy, rho, 64).unwrap();
        for (id, k) in keys.iter().enumerate() {
            let id = u32::try_from(id).unwrap();
            let hash = typed.lane_hash(&pt, k, 3);
            let ra = a.offer(&typed, &items_t[id as usize], id, hash).unwrap();
            let rb = b.offer(&erased, &items_e[id as usize], id, hash).unwrap();
            assert_eq!(ra, rb, "{policy:?} key {id}");
        }
        let (pa, pb) = (a.finish(), b.finish());
        assert_eq!(pa.lanes, pb.lanes, "{policy:?}");
        assert_eq!(pa.stats, pb.stats);
    }

    // solve: items are cloned into a typed Vec on the erased side
    let recs = ToyRecords { n: 4, w: 2 };
    let st = typed.solve(&pt, rho, &items_t[..4], &recs, &seed).unwrap();
    let se = erased.solve(&pe, rho, &items_e[..4], &recs, &seed).unwrap();
    assert_eq!(st, se);
    assert!(st.iter().any(|&x| x != 0));
}

#[test]
fn degraded_calls_never_panic() {
    let erased = DynLaneStructure::new(Toy);
    let seed = Seed::from_u64(1);
    let good = erased.derive_public(&seed);
    let raw = DynPublic::decode(&mut good.to_bytes().as_slice()).unwrap();
    // unbound public: an invalid item, which a lane rejects
    let bad = erased.item(&raw, 4, &1u64.to_le_bytes());
    assert!(bad.is_invalid());
    let mut lane = erased.new_lane(4).unwrap();
    assert_eq!(
        erased.try_insert(&mut lane, &bad, 0),
        Insertion::Rejected { steps: 0 }
    );
    assert_eq!(erased.query_of(&bad), QueryVector::Dense(vec![]));
    assert_eq!(erased.lane_hash(&raw, b"k", 3), 0);
    // a lane of another structure is "full", an item of another structure is rejected
    let mut alien: keyword_pir_erased::LaneBox = Box::new(5u8);
    assert!(erased.is_full(&alien));
    let ok_item = erased.item(&good, 4, &1u64.to_le_bytes());
    assert_eq!(
        erased.try_insert(&mut alien, &ok_item, 0),
        Insertion::Rejected { steps: 0 }
    );
    assert!(
        erased
            .solve(&raw, 4, &[ok_item], &ToyRecords { n: 1, w: 1 }, &seed)
            .is_err()
    );
    // bind_public of a structure public
    assert!(erased.bind_public(&good.inner_bytes()).is_ok());
    assert!(erased.bind_public(&[1, 2, 3]).is_err());
}

use keyword_pir_erased::DynItem;

#[test]
fn adapter_any_names_its_shape() {
    let a = DynAdapterAny::Linear(DynLinearAdapter::new(DirectLinear { lanes: 2 }));
    assert_eq!(a.name(), "direct-linear");
    assert_eq!(
        DynAdapterAny::Lane(DynLaneStructure::new(Toy)).name(),
        "toy"
    );
}

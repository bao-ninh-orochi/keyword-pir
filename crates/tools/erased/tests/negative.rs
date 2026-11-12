//! Failure paths of the erased layer: a value of another type where a typed one is expected is `Mismatch`, never
//! a panic (D33a). Covers foreign states, partials, messages, items and bound publics at the PIR, adapter,
//! linear-adapter, lane and keyword level, a lying `additive_available`, and the checks of `bind`.
#![allow(clippy::unit_arg)]
mod common;
use common::*;
use keyword_pir_core::lane::LaneStructure;
use keyword_pir_core::rand_core::SeedableRng;
use keyword_pir_core::*;
use keyword_pir_erased::{
    ClientBox, DynLaneStructure, DynLinearAdapter, DynPir, DynPublic, Erase, ErasedKeywordPir,
    LaneBox, Msg, PartialBox, StateBox, erase, erase_adapter,
};
use keyword_pir_testkit::mock::{Flaw, MockPir};
use keyword_pir_testkit::toys::ToyRibbonLane;
use rand_chacha::ChaCha20Rng;

fn rng(s: u64) -> ChaCha20Rng {
    ChaCha20Rng::seed_from_u64(s)
}

fn dynpir() -> DynPir {
    erase(pir(2)).additive().linear().finish()
}

fn mismatch<T: std::fmt::Debug>(r: Result<T>, what: &str) {
    match r {
        Err(e) => assert_eq!(e.kind(), ErrorKind::Mismatch, "{what}: {e}"),
        Ok(v) => panic!("{what}: expected Mismatch, got {v:?}"),
    }
}

/// A bound public that belongs to no adapter and no ToyPir.
fn foreign_public() -> DynPublic {
    let other = erase(MockPir::new(8)).finish();
    let db = CellArray::new(PlainSpace::pow2(8).unwrap(), 1, vec![1, 2, 3, 4]).unwrap();
    other
        .setup(db, &mut BuildCtx::new(Seed::from_u64(1)), &mut rng(1))
        .unwrap()
        .public
}

#[test]
fn foreign_states_partials_and_messages_are_mismatches_at_the_pir_level() {
    let e = dynpir();
    let mut ctx = BuildCtx::new(Seed::from_u64(7));
    let mut s = e.setup(db(8, 2, 1), &mut ctx, &mut rng(1)).unwrap();
    let (q, st) = e.query(&s.public, &mut s.client, 3, &mut rng(2)).unwrap();
    let a = e.answer(&s.public, &s.server, &q).unwrap();
    let alien_state = || -> StateBox { Box::new(5u8) };
    let alien_msg = || Msg::typed(vec![1u8, 2, 3]);

    // recover: a state of another PIR, an answer of another type
    mismatch(
        e.recover(&s.public, &mut s.client, alien_state(), &a),
        "recover: state",
    );
    mismatch(
        e.recover(&s.public, &mut s.client, st, &alien_msg()),
        "recover: answer",
    );
    // answer: a typed query of another type (only raw garbage was covered)
    mismatch(e.answer(&s.public, &s.server, &alien_msg()), "answer");

    // the additive path: partials and answers
    let (_, st) = e.query(&s.public, &mut s.client, 3, &mut rng(2)).unwrap();
    let alien_partial = || -> PartialBox { Box::new(5u8) };
    mismatch(e.finalize(&s.public, alien_partial()), "finalize: partial");
    mismatch(
        e.aggregate(&[&s.public], vec![alien_partial()]),
        "aggregate: partial",
    );
    mismatch(
        e.answer_partial(&s.public, &s.server, &alien_msg()),
        "answer_partial: query",
    );
    let mut cps: [&mut ClientBox; 1] = [&mut s.client];
    mismatch(
        e.recover_sum(&[&s.public], &mut cps, vec![alien_state()], &a, 0),
        "recover_sum: state",
    );
    let mut alien_client: ClientBox = Box::new(5u8);
    let mut cps: [&mut ClientBox; 1] = [&mut alien_client];
    mismatch(
        e.recover_sum(&[&s.public], &mut cps, vec![st], &a, 0),
        "recover_sum: client",
    );

    // the linear path
    let m = db(8, 2, 1).into_matrix(2).unwrap();
    let mut sm = e
        .setup_matrix(m, &mut BuildCtx::new(Seed::from_u64(7)), &mut rng(5))
        .unwrap();
    let x = QueryVector::Unit(1);
    let (qv, stv) = e
        .query_vector(&sm.public, &mut sm.client, &x, &mut rng(6))
        .unwrap();
    let av = e.answer(&sm.public, &sm.server, &qv).unwrap();
    mismatch(
        e.recover_vector(&sm.public, &mut sm.client, alien_state(), &av),
        "recover_vector: state",
    );
    mismatch(
        e.recover_vector(&sm.public, &mut sm.client, stv, &alien_msg()),
        "recover_vector: answer",
    );
}

#[test]
fn foreign_states_and_messages_are_mismatches_at_the_keyword_level() {
    let k = Erase(ToyKeyword { pir: pir(1) });
    let mut s = k
        .setup(&kv(5), &mut BuildCtx::new(Seed::from_u64(2)), &mut rng(1))
        .unwrap();
    let key = 2u64.to_le_bytes();
    let (q, st) = k
        .query(&s.public, &mut s.client, &key, &mut rng(2))
        .unwrap();
    let a = k.answer(&s.public, &*s.server, &q).unwrap();
    let alien_msg = || Msg::typed(vec![1u8, 2, 3]);
    mismatch(
        k.recover(&s.public, &mut s.client, Box::new(5u8), &a),
        "keyword recover: state",
    );
    mismatch(
        k.recover(&s.public, &mut s.client, st, &alien_msg()),
        "keyword recover: answer",
    );
    mismatch(
        k.answer(&s.public, &*s.server, &alien_msg()),
        "keyword answer",
    );
    mismatch(
        k.bounds(&foreign_public()),
        "keyword bounds: foreign public",
    );
    mismatch(
        k.client_init(&foreign_public()).map(drop),
        "keyword client_init: foreign public",
    );
}

#[test]
fn a_bound_public_of_another_type_is_a_mismatch_at_every_adapter_level() {
    let foreign = foreign_public();
    assert!(foreign.is_bound());

    // probe adapter
    let a = erase_adapter(Direct).partite().finish();
    mismatch(a.erased().geometry(&foreign), "adapter geometry");
    mismatch(a.erased().bounds(&foreign), "adapter bounds");
    mismatch(a.bind(&foreign), "adapter bind");
    // the typed face degrades instead of failing: no probes, empty geometry
    assert_eq!(keyword_pir_core::Adapter::geometry(&a, &foreign).parts(), 0);

    // linear adapter
    let l = DynLinearAdapter::new(DirectLinear { lanes: 2 });
    mismatch(l.erased().geometry(&foreign), "linear geometry");
    mismatch(l.erased().locate(&foreign, b"k"), "linear locate");
    mismatch(l.bind(&foreign), "linear bind");
    assert_eq!(LinearAdapter::geometry(&l, &foreign).rows, 0);

    // a public of one adapter shape is foreign to the other
    let codec = PayloadCodec::new(16, 2, sp(8)).unwrap();
    let direct = a
        .encode(&kv(4), &codec, &mut BuildCtx::new(Seed::from_u64(0)))
        .unwrap();
    mismatch(l.bind(&direct.public), "linear bind of a probe public");
    let lin = l
        .encode(&kv(4), &codec, &mut BuildCtx::new(Seed::from_u64(0)))
        .unwrap();
    mismatch(a.bind(&lin.public), "adapter bind of a linear public");

    // lane structure
    let s = DynLaneStructure::new(Toy);
    mismatch(s.erased().lane_hash(&foreign, b"k", 3), "lane_hash");
    mismatch(s.erased().item(&foreign, 4, b"k"), "lane item");
    mismatch(s.bind(&foreign), "lane bind");
}

#[test]
fn an_item_or_a_lane_of_another_structure_is_a_mismatch() {
    let toy = DynLaneStructure::new(Toy);
    let ribbon = DynLaneStructure::new(ToyRibbonLane::new());
    let seed = Seed::from_u64(3);
    let (pt, pr) = (toy.derive_public(&seed), ribbon.derive_public(&seed));
    let item_t = toy.erased().item(&pt, 4, &1u64.to_le_bytes()).unwrap();
    let item_r = ribbon.erased().item(&pr, 4, &1u64.to_le_bytes()).unwrap();
    let mut lane_t: LaneBox = toy.new_lane(4).unwrap();

    mismatch(ribbon.erased().query_of(&item_t), "query_of");
    mismatch(
        toy.erased().try_insert(&mut lane_t, &item_r, 0),
        "try_insert: item",
    );
    mismatch(
        ribbon.erased().try_insert(&mut lane_t, &item_t, 0),
        "try_insert: lane",
    );
    mismatch(ribbon.erased().is_full(&lane_t), "is_full: lane");
    mismatch(
        toy.erased()
            .solve(&pt, 4, &[item_r], &ToyRecords { n: 1, w: 1 }, &seed),
        "solve: item",
    );
    // the typed face: a foreign item is rejected, a foreign lane is full
    assert_eq!(
        toy.try_insert(&mut lane_t, &ribbon.item(&pr, 4, b"k"), 0),
        keyword_pir_core::lane::Insertion::Rejected { steps: 0 }
    );
    assert!(ribbon.is_full(&lane_t));
}

/// `additive_available` is forwarded to the wrapped PIR: a PIR that declares the capability but reports it
/// unavailable at run time is unavailable through `DynPir` too (as through the typed path).
#[test]
fn additive_available_is_forwarded_to_the_wrapped_pir() {
    let honest = erase(MockPir::new(8)).additive().finish();
    assert!(honest.additive_available().is_ok());
    let lying = erase(MockPir::new(8).with_flaw(Flaw::LyingAvailable))
        .additive()
        .finish();
    assert_eq!(
        lying.additive_available().unwrap_err().kind(),
        ErrorKind::Unsupported
    );
    // not declared on the builder: unsupported, as before
    let plain = erase(MockPir::new(8)).finish();
    assert_eq!(
        plain.additive_available().unwrap_err().kind(),
        ErrorKind::Unsupported
    );
}

/// `DynPublic::Bound` cannot be built outside the crate, and `bind` checks what a transport declares.
#[test]
fn bind_checks_the_declared_payload_of_adapters() {
    let a = erase_adapter(Direct).partite().finish();
    let codec = PayloadCodec::new(16, 2, sp(8)).unwrap();
    let enc = a
        .encode(&kv(4), &codec, &mut BuildCtx::new(Seed::from_u64(0)))
        .unwrap();
    let inner = enc.public.inner_bytes();
    let honest = Wire::payload_len(&enc.public) as u64;
    let lying = DynPublic::Raw {
        payload: honest + 1,
        bytes: inner.clone(),
    };
    assert_eq!(a.bind(&lying).unwrap_err().kind(), ErrorKind::Wire);
    let truthful = DynPublic::Raw {
        payload: honest,
        bytes: inner,
    };
    assert!(a.bind(&truthful).unwrap().is_bound());

    let l = DynLinearAdapter::new(DirectLinear { lanes: 2 });
    let le = l
        .encode(&kv(4), &codec, &mut BuildCtx::new(Seed::from_u64(0)))
        .unwrap();
    let lying = DynPublic::Raw {
        payload: Wire::payload_len(&le.public) as u64 + 1,
        bytes: le.public.inner_bytes(),
    };
    assert_eq!(l.bind(&lying).unwrap_err().kind(), ErrorKind::Wire);

    let s = DynLaneStructure::new(Toy);
    let sp_ = s.derive_public(&Seed::from_u64(3));
    let lying = DynPublic::Raw {
        payload: Wire::payload_len(&sp_) as u64 + 1,
        bytes: sp_.inner_bytes(),
    };
    assert_eq!(s.bind(&lying).unwrap_err().kind(), ErrorKind::Wire);
    assert!(s.bind(&sp_).unwrap().is_bound());
}

/// The linear check refuses a public with no rows or no lanes, not only zero rows.
#[test]
fn a_linear_public_with_an_empty_matrix_does_not_bind() {
    let l = DynLinearAdapter::new(DirectLinear { lanes: 2 });
    let codec = PayloadCodec::new(16, 2, sp(8)).unwrap();
    let ok = l
        .encode(&kv(4), &codec, &mut BuildCtx::new(Seed::from_u64(0)))
        .unwrap();
    assert!(l.bind_public(&ok.public.inner_bytes()).is_ok());
    type Pp = (PayloadCodec, (u32, u32));
    let good = Pp::from_bytes(&ok.public.inner_bytes()).unwrap();
    for (what, bad) in [
        ("rows", (good.0, (0, good.1.1))),
        ("lanes", (good.0, (good.1.0, 0))),
    ] {
        let e = l.bind_public(&bad.to_bytes()).unwrap_err();
        assert_eq!(e.kind(), ErrorKind::Mismatch, "{what}: {e}");
    }
}

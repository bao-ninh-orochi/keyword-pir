//! `DynPir` against the typed path: identical bytes for all three PIR traits, the `Msg` wire form, `bind_public`.
//! Uses the local plaintext PIR (`common::ToyPir`), so the erased layer is tested without the real PIRs; the real
//! `LwePir`, the adapters and the compilers go through it in the catalogue's `assemble` tests, and the failure
//! paths (foreign values, a lying `additive_available`) are in `negative.rs`, partly on the testkit's `MockPir`.
#![allow(clippy::unit_arg)] // ToyPir has a unit ClientPriv
mod common;
use common::*;
use keyword_pir_core::rand_core::{CryptoRng, SeedableRng};
use keyword_pir_core::*;
use keyword_pir_erased::{DynPir, DynPublic, FRAMING_BYTES, Msg, erase};
use rand_chacha::ChaCha20Rng;

fn dynpir(lanes: u32) -> DynPir {
    erase(pir(lanes)).additive().linear().finish()
}

fn rng(s: u64) -> ChaCha20Rng {
    ChaCha20Rng::seed_from_u64(s)
}

#[test]
fn index_pir_path_has_identical_bytes() {
    let (t, e) = (pir(4), dynpir(4));
    let src = db(10, 3, 1);
    let (mut ct, mut ce) = (
        BuildCtx::new(Seed::from_u64(7)),
        BuildCtx::new(Seed::from_u64(7)),
    );
    let mut st = t.setup(src.clone(), &mut ct, &mut rng(1)).unwrap();
    let mut se = e.setup(src.clone(), &mut ce, &mut rng(1)).unwrap();
    assert_eq!(se.public.inner_bytes(), st.public.to_bytes());
    assert_eq!(Wire::payload_len(&se.public), Wire::payload_len(&st.public));
    assert_eq!(
        e.plan_for(&se.public).unwrap(),
        t.plan_for(&st.public).unwrap()
    );
    assert_eq!(e.sizes(&se.public).unwrap(), t.sizes(&st.public).unwrap());
    assert_eq!(e.plain_space(), t.plain_space());
    let shape = DbShape {
        cells: 10,
        width: 3,
        space: t.plain_space(),
    };
    assert_eq!(e.plan(&shape).unwrap(), t.plan(&shape).unwrap());
    assert_eq!(
        e.log2_correctness(&se.public).unwrap(),
        t.log2_correctness(&st.public).unwrap()
    );
    assert_eq!(e.requires_equal_parts(), t.requires_equal_parts());

    let (mut rt, mut re) = (rng(2), rng(2));
    for i in 0..10u64 {
        let (qt, stt) = t.query(&st.public, &mut st.client, i, &mut rt).unwrap();
        let (qe, ste) = e.query(&se.public, &mut se.client, i, &mut re).unwrap();
        assert_eq!(qe.inner_bytes(), qt.to_bytes(), "query {i}");
        assert_eq!(Wire::payload_len(&qe), Wire::payload_len(&qt));
        let at = t.answer(&st.public, &st.server, &qt).unwrap();
        let ae = e.answer(&se.public, &se.server, &qe).unwrap();
        assert_eq!(ae.inner_bytes(), at.to_bytes(), "answer {i}");
        let want = t.recover(&st.public, &mut st.client, stt, &at).unwrap();
        assert_eq!(
            e.recover(&se.public, &mut se.client, ste, &ae).unwrap(),
            want
        );
        assert_eq!(want, src.cell(i).unwrap());
        // transport form: raw bytes in, same answer
        let (qraw, _) = (qe.to_raw(), ());
        let ar = e.answer(&se.public, &se.server, &qraw).unwrap();
        assert_eq!(ar.inner_bytes(), at.to_bytes());
    }
    // errors are the typed errors
    assert_eq!(
        e.query(&se.public, &mut se.client, 99, &mut re)
            .unwrap_err()
            .kind(),
        t.query(&st.public, &mut st.client, 99, &mut rt)
            .unwrap_err()
            .kind()
    );
    assert_eq!(
        e.client_init(&se.public).unwrap_err().kind(),
        ErrorKind::Unsupported
    );
}

#[test]
fn additive_path_has_identical_bytes() {
    let (t, e) = (pir(4), dynpir(4));
    assert!(e.additive_available().is_ok() && e.has_additive());
    assert_eq!(e.alignment_hint(), t.alignment_hint());
    let (mut ct, mut ce) = (
        BuildCtx::new(Seed::from_u64(9)),
        BuildCtx::new(Seed::from_u64(9)),
    );
    let sizes = [10u64, 7, 13];
    let srcs: Vec<CellArray> = sizes
        .iter()
        .enumerate()
        .map(|(j, &n)| db(n, 2, j as u16))
        .collect();
    let (mut rt, mut re) = (rng(3), rng(3));
    // Parallel vectors, not a Vec<PirSetup<P>>: one setup cannot lend `&pp` and `&mut cpriv` of a Vec element.
    let (mut pt, mut ctt, mut sv_t) = (vec![], vec![], vec![]);
    let (mut pe, mut cte, mut sv_e) = (vec![], vec![], vec![]);
    for s in &srcs {
        let x = t.setup(s.clone(), &mut ct, &mut rt).unwrap();
        pt.push(x.public);
        ctt.push(x.client);
        sv_t.push(x.server);
        let y = e.setup(s.clone(), &mut ce, &mut re).unwrap();
        pe.push(y.public);
        cte.push(y.client);
        sv_e.push(y.server);
    }
    let pps_t: Vec<&ToyPublic> = pt.iter().collect();
    let pps_e: Vec<&DynPublic> = pe.iter().collect();
    assert_eq!(
        e.alignment(pps_e[0]).unwrap(),
        t.alignment(pps_t[0]).unwrap()
    );
    let idx = [5u64, 1, 9];
    for (j, &i) in idx.iter().enumerate() {
        assert_eq!(
            e.merge_slot(pps_e[j], i).unwrap(),
            t.merge_slot(pps_t[j], i).unwrap()
        );
    }
    assert_eq!(
        e.log2_correctness_sum(&pps_e).unwrap(),
        t.log2_correctness_sum(&pps_t).unwrap()
    );
    assert_eq!(
        e.log2_correctness_sum_alt(&pps_e).unwrap(),
        t.log2_correctness_sum_alt(&pps_t).unwrap()
    );
    let shapes: Vec<DbShape> = sizes
        .iter()
        .map(|&n| DbShape {
            cells: n,
            width: 2,
            space: sp(5),
        })
        .collect();
    assert_eq!(e.plan_sum(&shapes).unwrap(), t.plan_sum(&shapes).unwrap());

    let (mut parts_t, mut parts_e, mut states_t, mut states_e) = (vec![], vec![], vec![], vec![]);
    for j in 0..3 {
        let (qt, s1) = t.query(pps_t[j], &mut ctt[j], idx[j], &mut rt).unwrap();
        let (qe, s2) = e.query(pps_e[j], &mut cte[j], idx[j], &mut re).unwrap();
        parts_t.push(t.answer_partial(pps_t[j], &sv_t[j], &qt).unwrap());
        parts_e.push(e.answer_partial(pps_e[j], &sv_e[j], &qe).unwrap());
        states_t.push(s1);
        states_e.push(s2);
    }
    // finalize of one partial has the size of a plain answer
    let (q0, _) = e.query(pps_e[0], &mut cte[0], 5, &mut re).unwrap();
    let one = e.answer_partial(pps_e[0], &sv_e[0], &q0).unwrap();
    let fin = e.finalize(pps_e[0], one).unwrap();
    assert_eq!(
        Wire::payload_len(&fin) as u64,
        t.plan_for(pps_t[0]).unwrap().sizes.answer
    );
    let agg_t = t.aggregate(&pps_t, parts_t).unwrap();
    let agg_e = e.aggregate(&pps_e, parts_e).unwrap();
    assert_eq!(agg_e.inner_bytes(), agg_t.to_bytes());
    let mut cps_t: Vec<&mut ()> = ctt.iter_mut().collect();
    let mut cps_e: Vec<&mut keyword_pir_erased::ClientBox> = cte.iter_mut().collect();
    let rt_out = t
        .recover_sum(&pps_t, &mut cps_t, states_t, &agg_t, 1)
        .unwrap();
    let re_out = e
        .recover_sum(&pps_e, &mut cps_e, states_e, &agg_e, 1)
        .unwrap();
    assert_eq!(re_out, rt_out);
    // a slot disagreement is the typed error
    let (q, s) = e.query(pps_e[0], &mut cte[0], 5, &mut re).unwrap();
    let a = e.answer(pps_e[0], &sv_e[0], &q).unwrap();
    let mut one_cp = [&mut cte[0]];
    assert_eq!(
        e.recover_sum(&pps_e[..1], &mut one_cp, vec![s], &a, 2)
            .unwrap_err()
            .kind(),
        ErrorKind::Misaligned
    );
}

#[test]
fn linear_path_has_identical_bytes() {
    let (t, e) = (pir(3), dynpir(3));
    assert!(e.linear_available().is_ok() && e.has_linear());
    let src = db(9, 2, 4);
    let (mut ct, mut ce) = (
        BuildCtx::new(Seed::from_u64(1)),
        BuildCtx::new(Seed::from_u64(1)),
    );
    let m = src.clone().into_matrix(3).unwrap();
    let mut st = t.setup_matrix(m.clone(), &mut ct, &mut rng(5)).unwrap();
    let mut se = e.setup_matrix(m, &mut ce, &mut rng(5)).unwrap();
    assert_eq!(se.public.inner_bytes(), st.public.to_bytes());
    assert_eq!(
        e.matrix_shape(&se.public).unwrap(),
        t.matrix_shape(&st.public).unwrap()
    );
    assert_eq!(
        e.matrix_shape(&se.public).unwrap(),
        e.plan_for(&se.public).unwrap().arrangement
    );
    let shape = MatrixShape {
        rows: 3,
        lanes: 3,
        width: 2,
        space: sp(5),
    };
    assert_eq!(
        e.plan_matrix(&shape).unwrap(),
        t.plan_matrix(&shape).unwrap()
    );
    assert_eq!(
        e.log2_correctness_vector(&se.public).unwrap(),
        t.log2_correctness_vector(&st.public).unwrap()
    );
    let x = QueryVector::Sparse(vec![(0, 1), (2, 3)]);
    let (qt, stt) = t
        .query_vector(&st.public, &mut st.client, &x, &mut rng(6))
        .unwrap();
    let (qe, ste) = e
        .query_vector(&se.public, &mut se.client, &x, &mut rng(6))
        .unwrap();
    assert_eq!(qe.inner_bytes(), qt.to_bytes());
    let at = t.answer(&st.public, &st.server, &qt).unwrap();
    let ae = e.answer(&se.public, &se.server, &qe).unwrap();
    let yt = t
        .recover_vector(&st.public, &mut st.client, stt, &at)
        .unwrap();
    let ye = e
        .recover_vector(&se.public, &mut se.client, ste, &ae)
        .unwrap();
    assert_eq!(yt, ye);
    assert_eq!(ye.len() as u64, e.matrix_shape(&se.public).unwrap().omega());
    // N4 error kinds survive erasure
    let bad = e.query_vector(
        &se.public,
        &mut se.client,
        &QueryVector::Dense(vec![0; 2]),
        &mut rng(7),
    );
    assert_eq!(bad.unwrap_err().kind(), ErrorKind::ShapeMismatch);
}

/// #217: every `Caps` constant other than the two the builder declares survives `DynPir::info()`,
/// whatever the builder says about those two.
#[test]
fn every_other_capability_of_the_wrapped_pir_survives_info() {
    let others = [
        Caps::SAME_SLOT_MERGE,
        Caps::HINTLESS,
        Caps::STATEFUL_CLIENT,
        Caps::MULTI_SERVER,
    ];
    let inner = pir(2).info().caps;
    for c in others {
        assert!(inner.contains(c), "the toy PIR must report every flag");
    }
    for d in [
        erase(pir(2)).finish(),
        erase(pir(2)).additive().finish(),
        erase(pir(2)).linear().finish(),
        dynpir(2),
    ] {
        let caps = d.info().caps;
        for c in others {
            assert!(caps.contains(c), "{c:?} was dropped by DynPir::info");
        }
        // Only the two declared flags follow the builder.
        assert_eq!(caps.contains(Caps::ADDITIVE), d.has_additive());
        assert_eq!(caps.contains(Caps::LINEAR_ANSWER), d.has_linear());
        assert_eq!(
            caps.difference(Caps::ADDITIVE.union(Caps::LINEAR_ANSWER)),
            inner.difference(Caps::ADDITIVE.union(Caps::LINEAR_ANSWER))
        );
    }
}

#[test]
fn capabilities_are_what_the_builder_declared() {
    let plain = erase(pir(2)).finish();
    assert!(!plain.has_additive() && !plain.has_linear());
    assert_eq!(
        plain.additive_available().unwrap_err().kind(),
        ErrorKind::Unsupported
    );
    assert_eq!(
        plain.linear_available().unwrap_err().kind(),
        ErrorKind::Unsupported
    );
    assert!(
        !plain.info().caps.contains(Caps::ADDITIVE)
            && !plain.info().caps.contains(Caps::LINEAR_ANSWER)
    );
    // the other flags of the wrapped PIR survive
    assert!(plain.info().caps.contains(Caps::SAME_SLOT_MERGE));
    assert_eq!(plain.alignment_hint(), AlignmentHint::MayPack);
    let mut ctx = BuildCtx::new(Seed::from_u64(0));
    let s = plain.setup(db(4, 1, 0), &mut ctx, &mut rng(1)).unwrap();
    assert_eq!(
        plain.alignment(&s.public).unwrap_err().kind(),
        ErrorKind::Unsupported
    );
    assert_eq!(
        plain
            .plan_matrix(&MatrixShape {
                rows: 1,
                lanes: 1,
                width: 1,
                space: sp(5)
            })
            .unwrap_err()
            .kind(),
        ErrorKind::Unsupported
    );
    let only_add = erase(pir(2)).additive().finish();
    assert!(
        only_add.info().caps.contains(Caps::ADDITIVE)
            && !only_add.info().caps.contains(Caps::LINEAR_ANSWER)
    );
    let full = dynpir(2);
    assert!(
        full.info()
            .caps
            .contains(Caps::ADDITIVE | Caps::LINEAR_ANSWER)
    );
    assert!(format!("{full:?}").contains("additive: true"));
}

#[test]
fn msg_round_trip_in_a_vec() {
    let e = dynpir(4);
    let mut ctx = BuildCtx::new(Seed::from_u64(7));
    let mut s = e.setup(db(10, 3, 1), &mut ctx, &mut rng(1)).unwrap();
    let mut qs = Vec::new();
    for i in [0u64, 3, 9] {
        qs.push(e.query(&s.public, &mut s.client, i, &mut rng(i)).unwrap().0);
    }
    let typed_bytes: Vec<Vec<u8>> = qs.iter().map(Msg::inner_bytes).collect();
    let typed_payload: Vec<usize> = qs.iter().map(Wire::payload_len).collect();
    // each erased message carries exactly 16 more framing bytes than its inner encoding; payload is unchanged
    for q in &qs {
        assert_eq!(Wire::encoded_len(q), q.inner_bytes().len() + FRAMING_BYTES);
    }
    let wire = qs.to_bytes();
    assert_eq!(wire.len(), qs.encoded_len());
    assert_eq!(qs.payload_len(), typed_payload.iter().sum::<usize>());
    let back = Vec::<Msg>::from_bytes(&wire).unwrap();
    assert_eq!(back.len(), 3);
    for (i, m) in back.iter().enumerate() {
        assert!(matches!(m, Msg::Raw { .. }));
        assert_eq!(Wire::payload_len(m), typed_payload[i]);
        assert_eq!(m.inner_bytes(), typed_bytes[i]);
        // a decoded (raw) message is accepted by the typed side, lazily
        assert!(e.answer(&s.public, &s.server, m).is_ok());
    }
    // hostile frames: a lying byte length, a lying payload header, truncation; none panics or over-allocates
    let mut lie = Vec::new();
    lie.extend_from_slice(&6u64.to_le_bytes());
    lie.extend_from_slice(&u64::MAX.to_le_bytes());
    assert_eq!(Msg::from_bytes(&lie).unwrap_err().kind(), ErrorKind::Wire);
    assert!(Msg::from_bytes(&wire[..10]).is_err());
    let wrong_payload = Msg::Raw {
        payload: 1,
        bytes: typed_bytes[0].clone(),
    };
    assert_eq!(
        e.answer(&s.public, &s.server, &wrong_payload)
            .unwrap_err()
            .kind(),
        ErrorKind::Wire
    );
    let garbage = Msg::Raw {
        payload: 0,
        bytes: vec![1, 2, 3],
    };
    assert!(e.answer(&s.public, &s.server, &garbage).is_err());
}

#[test]
fn bind_public_rejects_foreign_and_corrupt_publics() {
    let e = dynpir(4);
    let mut ctx = BuildCtx::new(Seed::from_u64(7));
    let mut s = e.setup(db(10, 3, 1), &mut ctx, &mut rng(1)).unwrap();
    let inner = s.public.inner_bytes();
    // the good path: transport -> Raw -> bind once -> works
    let raw = DynPublic::from_bytes(&s.public.to_bytes()).unwrap();
    assert!(!raw.is_bound());
    assert_eq!(
        e.plan_for(&raw).unwrap_err().kind(),
        ErrorKind::Mismatch,
        "a raw public is never re-parsed"
    );
    assert_eq!(
        e.query(&raw, &mut s.client, 0, &mut rng(1))
            .unwrap_err()
            .kind(),
        ErrorKind::Mismatch
    );
    let bound = e.bind(&raw).unwrap();
    assert!(bound.is_bound());
    assert_eq!(e.plan_for(&bound).unwrap(), e.plan_for(&s.public).unwrap());
    assert_eq!(e.bind_public(&inner).unwrap().inner_bytes(), inner);
    assert!(e.query(&bound, &mut s.client, 1, &mut rng(1)).is_ok());

    // truncated, trailing, foreign and empty encodings: Wire or Mismatch, no panic
    for bad in [
        &inner[..inner.len() - 1],
        &[inner.clone(), vec![0]].concat()[..],
        &[][..],
        &[0xff; 64][..],
    ] {
        let k = e.bind_public(bad).unwrap_err().kind();
        assert!(matches!(k, ErrorKind::Wire | ErrorKind::Mismatch), "{k:?}");
    }
    // every single-bit flip: an error, or a public whose plan is computable; never a panic
    for bit in 0..inner.len() * 8 {
        let mut b = inner.clone();
        b[bit / 8] ^= 1 << (bit % 8);
        match e.bind_public(&b) {
            Ok(p) => {
                let _ = e.plan_for(&p);
            }
            Err(err) => assert!(matches!(
                err.kind(),
                ErrorKind::Wire | ErrorKind::Mismatch | ErrorKind::InvalidParams
            )),
        }
    }
    // a bound public of another PIR type is a Mismatch, not a panic, also through `bind`
    let other = erase(Other).finish();
    let mut ctx2 = BuildCtx::new(Seed::from_u64(1));
    let s2 = other.setup(db(2, 1, 0), &mut ctx2, &mut rng(1)).unwrap();
    assert!(s2.public.is_bound());
    assert_eq!(
        e.plan_for(&s2.public).unwrap_err().kind(),
        ErrorKind::Mismatch
    );
    assert_eq!(
        e.bind(&s2.public).unwrap_err().kind(),
        ErrorKind::Mismatch,
        "bind must not return a bound public of another type as is"
    );
    assert!(
        e.bind(&bound).is_ok(),
        "a bound public of this PIR is returned as is"
    );
}

/// The declared `payload_len` of a raw public is checked against the bound value (the same check `Msg` makes).
#[test]
fn bind_rejects_a_lying_payload_len() {
    let e = dynpir(4);
    let mut ctx = BuildCtx::new(Seed::from_u64(7));
    let s = e.setup(db(10, 3, 1), &mut ctx, &mut rng(1)).unwrap();
    let inner = s.public.inner_bytes();
    let honest = Wire::payload_len(&s.public) as u64;
    let lying = DynPublic::Raw {
        payload: honest + 1,
        bytes: inner.clone(),
    };
    assert_eq!(e.bind(&lying).unwrap_err().kind(), ErrorKind::Wire);
    let truthful = DynPublic::Raw {
        payload: honest,
        bytes: inner,
    };
    let bound = e.bind(&truthful).unwrap();
    assert_eq!(Wire::payload_len(&bound) as u64, honest);
}

#[test]
fn downcast_of_foreign_state_is_a_mismatch() {
    let e = dynpir(4);
    let mut ctx = BuildCtx::new(Seed::from_u64(7));
    let s = e.setup(db(10, 3, 1), &mut ctx, &mut rng(1)).unwrap();
    let mut alien_client: keyword_pir_erased::ClientBox = Box::new(5u8);
    assert_eq!(
        e.query(&s.public, &mut alien_client, 0, &mut rng(1))
            .unwrap_err()
            .kind(),
        ErrorKind::Mismatch
    );
    let alien_server: keyword_pir_erased::ServerBox = Box::new(5u8);
    let (q, _) = {
        let mut c = s.client;
        e.query(&s.public, &mut c, 0, &mut rng(1)).unwrap()
    };
    assert_eq!(
        e.answer(&s.public, &alien_server, &q).unwrap_err().kind(),
        ErrorKind::Mismatch
    );
    let rng_dyn: &mut dyn CryptoRng = &mut rng(1);
    // the dyn RNG (R = dyn CryptoRng, ?Sized) goes through the RngRef shim
    let mut c2 = e.setup(db(4, 1, 0), &mut ctx, rng_dyn).unwrap();
    assert!(e.query(&c2.public, &mut c2.client, 1, rng_dyn).is_ok());
}

/// A second, unrelated PIR (Public is another type) to check cross-PIR rejection.
struct Other;
impl IndexPir for Other {
    type Public = Vec<u8>;
    type ClientPriv = ();
    type ServerDb = ();
    type Query = Vec<u8>;
    type QueryState = ();
    type Answer = Vec<u8>;
    fn info(&self) -> PirInfo {
        PirInfo {
            id: "other",
            citation: "none",
            caps: Caps::NONE,
            servers: 1,
            profile: Profile::Reference,
            security: None,
        }
    }
    fn plain_space(&self) -> PlainSpace {
        sp(5)
    }
    fn plan(&self, _: &DbShape) -> Result<Plan> {
        Err(Error::unsupported("plan"))
    }
    fn plan_for(&self, _: &Vec<u8>) -> Result<Plan> {
        Err(Error::unsupported("plan"))
    }
    fn setup<R: CryptoRng + ?Sized>(
        &self,
        _: CellArray,
        _: &mut BuildCtx,
        _: &mut R,
    ) -> Result<PirSetup<Self>> {
        Ok(PirSetup {
            public: vec![1],
            client: (),
            server: (),
        })
    }
    fn query<R: CryptoRng + ?Sized>(
        &self,
        _: &Vec<u8>,
        _: &mut (),
        _: u64,
        _: &mut R,
    ) -> Result<(Vec<u8>, ())> {
        Ok((vec![], ()))
    }
    fn answer(&self, _: &Vec<u8>, _: &(), _: &Vec<u8>) -> Result<Vec<u8>> {
        Ok(vec![])
    }
    fn recover(&self, _: &Vec<u8>, _: &mut (), _: (), _: &Vec<u8>) -> Result<Vec<u16>> {
        Ok(vec![])
    }
}
